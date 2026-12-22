//! Free Practice uses recorded exposures plus the untyped part of the buffer.
//! Planning never updates learner statistics. Abandoned words cost nothing.
use super::*;
use crate::{alphabet, code};
use std::{collections::HashMap, sync::LazyLock};
const NUMBERS: &str = include_str!("../../../../assets/corpus/source/digits.txt");

#[derive(Serialize, Deserialize, Default, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Digits {
    #[default]
    Off,
    Mixed,
    Only,
}

// The common small exposure gaps recur thousands of times in one block.
// Use exactly the same f64 calculation, including for large gaps.
fn penalty(gap: u64) -> f64 {
    static TABLE: LazyLock<[f64; 256]> =
        LazyLock::new(|| std::array::from_fn(|i| (i as f64).ln_1p()));
    TABLE
        .get(gap as usize)
        .copied()
        .unwrap_or_else(|| (gap as f64).ln_1p())
}

const CACHE_BITS: u32 = 11;
fn slot(gram: u32) -> usize {
    (gram.wrapping_mul(0x9e3779b9) >> (32 - CACHE_BITS)) as usize
}

struct Counts<'a> {
    model: &'a Model,
    keys: [u64; 256],
    pending: HashMap<u32, u32>,
    // Only scores for this block. A colliding gram is recomputed on demand.
    bonuses: Vec<(u32, f64)>,
}
impl<'a> Counts<'a> {
    fn new(model: &'a Model, queued: &[char]) -> Self {
        let mut counts = Self {
            model,
            keys: std::array::from_fn(|i| {
                model
                    .skills()
                    .get(&(i as u32))
                    .map_or(0, |s| u64::from(s.n))
            }),
            pending: HashMap::with_capacity(queued.len().saturating_mul(2)),
            bonuses: Vec::new(),
        };
        let mut ids = Vec::new();
        for word in queued.split(|ch| ch.is_whitespace()) {
            ids.clear();
            ids.extend(word.iter().copied().map(code));
            counts.add(&ids);
        }
        counts
    }
    fn add(&mut self, ids: &[u8]) {
        for g in grams(ids) {
            if g < 256 {
                self.keys[g as usize] += 1;
            } else {
                *self.pending.entry(g).or_default() += 1;
                if let Some(entry) = self.bonuses.get_mut(slot(g)) {
                    entry.0 = 0;
                }
            }
        }
    }
    fn score(&mut self, ids: &[u8], floor: u64) -> f64 {
        // Prefer words with several underrepresented letters. Penalize repeated
        // letters within the same candidate and oversampled bigrams/trigrams.
        let mut cost = 0.;
        let mut seen = [0u8; 256];
        for &id in ids {
            let i = id as usize;
            let gap = self.keys[i].saturating_sub(floor) + u64::from(seen[i]);
            cost += penalty(gap);
            seen[i] += 1;
        }
        if self.bonuses.is_empty() {
            self.bonuses.resize(1 << CACHE_BITS, (0, 0.));
        }
        let pairs = ids
            .windows(2)
            .map(|p| u16::from_be_bytes([p[0], p[1]]) as u32);
        let triples = ids
            .windows(3)
            .map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]]));
        for g in pairs.chain(triples) {
            let entry = &mut self.bonuses[slot(g)];
            if entry.0 != g || g == 0 {
                let count = self.model.skills().get(&g).map_or(0, |s| s.n) as u64
                    + u64::from(self.pending.get(&g).copied().unwrap_or(0));
                *entry = (g, 0.5 / (1. + count as f64));
            }
            cost -= entry.1;
        }
        cost / ids.len() as f64
    }
    fn number(&mut self, seed: usize, word: &mut String) {
        let digits = NUMBERS.trim().as_bytes();

        for n in 0..1 + seed % 4 {
            let start = (seed / 4 + n * 3) % digits.len();
            let id = *digits[start..]
                .iter()
                .chain(&digits[..start])
                .min_by_key(|&&id| self.keys[id as usize])
                .unwrap();
            self.keys[id as usize] += 1;
            word.push(char::from(id));
        }
    }
}
impl Selector {
    pub fn practice(
        &mut self,
        m: &Model,
        queued: &[char],
        ru: bool,
        n: usize,
        digits: Digits,
    ) -> String {
        let mut counts = Counts::new(m, queued);
        let mut words = String::with_capacity(
            n.min(300)
                * if digits == Digits::Only {
                    5
                } else if ru {
                    18
                } else {
                    10
                },
        );
        if digits == Digits::Only {
            for pos in 0..n {
                if pos != 0 {
                    words.push(' ');
                }
                counts.number(self.random(), &mut words);
            }
            return words;
        }
        let letters: Vec<_> = alphabet(ru)
            .chars()
            .map(code)
            .filter(|&id| {
                self.corpus
                    .window(id.into(), self.limit, 0)
                    .next()
                    .is_some()
            })
            .collect();

        for pos in 0..n {
            if digits == Digits::Mixed && (pos % 4 == 2 || n == 1) {
                if pos != 0 {
                    words.push(' ');
                }
                counts.number(self.random(), &mut words);
                continue;
            }
            if letters.is_empty() {
                break;
            }
            let start = self.random() % letters.len();
            let focus = *letters[start..]
                .iter()
                .chain(&letters[..start])
                .min_by_key(|&&id| counts.keys[id as usize])
                .unwrap();
            let floor = counts.keys[focus as usize];
            let offset = self.random();
            let mut best = None;
            let mut lowest = f64::INFINITY;
            for i in self
                .corpus
                .window(focus.into(), self.limit, offset)
                .take(64)
            {
                let Some(w) = self.corpus.word(i) else {
                    continue;
                };
                let mut cost = counts.score(w.ids, floor);
                if let Some(d) = self.recent.iter().rev().position(|&(j, _)| i == j) {
                    cost += 4. - d as f64 / 8.;
                }
                if cost < lowest {
                    best = Some((i, w));
                    lowest = cost;
                }
            }
            let Some((id, w)) = best else { break };
            counts.add(w.ids);
            if pos != 0 {
                words.push(' ');
            }
            words.push_str(w.text);
            if self.recent.len() == 24 {
                self.recent.pop_front();
            }
            self.recent.push_back((id, w.mask));
        }
        words
    }
    pub fn with_digits(&mut self, m: &Model, now: i64, n: usize, digits: Digits) -> String {
        if digits == Digits::Off {
            return self.block(m, now, n);
        }
        let mut counts = Counts::new(m, &[]);
        let words = if digits == Digits::Only {
            String::new()
        } else {
            self.block(m, now, n)
        };
        let mut text = words.split_whitespace();
        let mut output = String::with_capacity(words.len().max(n.min(300) * 5));
        for i in 0..n {
            if i != 0 {
                output.push(' ');
            }
            if digits == Digits::Only || i % 4 == 2 || n == 1 {
                counts.number(self.random(), &mut output);
            } else {
                output.push_str(text.next().unwrap_or_default());
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learner::Skill;
    #[test]
    fn least_exposed_letter_is_targeted_and_future_words_are_reserved() {
        let mut s = Selector::new(crate::corpus::Corpus::builtin(false), 222);
        let mut m = Model::default();
        for ch in alphabet(false).chars().filter(|&ch| ch != 'a') {
            m.restore_skill(
                code(ch).into(),
                Skill {
                    n: 100,
                    ..Default::default()
                },
            );
        }
        let block = s.practice(&m, &[], false, 12, Digits::Off);
        assert!(block.split_whitespace().all(|w| w.contains('a')));
        let queued = vec!['a'; 200];
        let mut counts = Counts::new(&m, &queued);
        assert_eq!(counts.keys[b'a' as usize], 200);
        assert!(counts.score(b"bcd", 100) < counts.score(b"bad", 100));
        assert!(m.skills().get(&u32::from(b'a')).is_none());
    }
    #[test]
    fn bigrams_and_trigrams_break_letter_ties() {
        let mut m = Model::default();
        for gram in grams(b"cat").skip(3) {
            m.restore_skill(
                gram,
                Skill {
                    n: 65,
                    ..Default::default()
                },
            );
        }
        let mut counts = Counts::new(&m, &[]);
        assert!(counts.score(b"act", 0) < counts.score(b"cat", 0));
    }
    #[test]
    fn cached_scores_follow_reservations_and_collisions() {
        let m = Model::default();
        let mut counts = Counts::new(&m, &[]);
        let mut queued = Vec::new();
        for w in ["cat", "car", "cat", "star", "cat"] {
            counts.score(b"cat", 0);
            counts.add(w.as_bytes());
            queued.extend(w.chars());
            queued.push(' ');
            let mut reference = Counts::new(&m, &queued);
            assert_eq!(counts.score(b"cat", 0), reference.score(b"cat", 0));
            let g = u32::from_be_bytes([0, b'c', b'a', b't']);
            counts.bonuses[slot(g)] = (g + 1, 123.);
            assert_eq!(counts.score(b"cat", 0), reference.score(b"cat", 0));
        }
        for gap in [0, 1, 7, 255, 256, u32::MAX as u64] {
            assert_eq!(penalty(gap), (gap as f64).ln_1p());
        }
    }

    #[test]
    fn digits_are_balanced_even_with_small_dictionaries() {
        let mut s = Selector::new(crate::corpus::Corpus::builtin(true), 423);
        s.limit = 3;
        let m = Model::default();
        let numbers = s.practice(&m, &[], true, 60, Digits::Only);
        assert_eq!(numbers.split_whitespace().count(), 60);
        let bins: Vec<_> = NUMBERS
            .trim()
            .chars()
            .map(|ch| numbers.matches(ch).count())
            .collect();
        assert!(bins.iter().min().unwrap() > &0);
        assert!(bins.iter().max().unwrap() - bins.iter().min().unwrap() <= 1);
        let mixed = s.practice(&m, &[], true, 30, Digits::Mixed);
        assert_eq!(mixed.split_whitespace().count(), 30);
        assert!(
            mixed.chars().any(|c| c.is_ascii_digit()) && mixed.chars().any(char::is_alphabetic)
        );
    }
}
