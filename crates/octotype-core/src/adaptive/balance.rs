//! Free Practice uses recorded exposures plus the untyped part of the buffer.
//! Planning never updates learner statistics. Abandoned words cost nothing.
use super::*;
use crate::{alphabet, code};
use std::collections::HashMap;
const NUMBERS: &str = include_str!("../../../../assets/corpus/source/digits.txt");

#[derive(Serialize, Deserialize, Default, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Digits {
    #[default]
    Off,
    Mixed,
    Only,
}

struct Counts<'a> {
    model: &'a Model,
    keys: [u64; 256],
    pending: HashMap<u32, u32>,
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
            pending: HashMap::new(),
        };
        for word in queued.split(|ch| ch.is_whitespace()) {
            counts.add(&word.iter().copied().map(code).collect::<Vec<_>>());
        }
        counts
    }
    fn add(&mut self, ids: &[u8]) {
        for g in grams(ids) {
            if g < 256 {
                self.keys[g as usize] += 1;
            } else {
                *self.pending.entry(g).or_default() += 1;
            }
        }
    }
    fn score(&self, ids: &[u8], floor: u64) -> f64 {
        // Prefer words with several underrepresented letters. Penalize repeated
        // letters within the same candidate and oversampled bigrams/trigrams.
        let mut cost = 0.;
        let mut seen = [0u8; 256];
        for &id in ids {
            let i = id as usize;
            let gap = self.keys[i].saturating_sub(floor) + u64::from(seen[i]);
            cost += (gap as f64).ln_1p();
            seen[i] += 1;
        }
        for g in grams(ids).skip(ids.len()) {
            let count = self.model.skills().get(&g).map_or(0, |s| s.n) as u64
                + u64::from(self.pending.get(&g).copied().unwrap_or(0));
            cost -= 0.5 / (1. + count as f64);
        }
        cost / ids.len() as f64
    }
    fn number(&mut self, seed: usize) -> String {
        let digits = NUMBERS.trim().as_bytes();
        let mut word = String::new();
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
        word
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
        let mut words = Vec::with_capacity(n);
        for pos in 0..n {
            if digits == Digits::Only || digits == Digits::Mixed && (pos % 4 == 2 || n == 1) {
                words.push(counts.number(self.random()));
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
            words.push(w.text.to_owned());
            if self.recent.len() == 24 {
                self.recent.pop_front();
            }
            self.recent.push_back((id, w.mask));
        }
        words.join(" ")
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
        (0..n)
            .map(|i| {
                if digits == Digits::Only || i % 4 == 2 || n == 1 {
                    counts.number(self.random())
                } else {
                    text.next().unwrap_or_default().to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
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
        let counts = Counts::new(&m, &queued);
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
        let counts = Counts::new(&m, &[]);
        assert!(counts.score(b"act", 0) < counts.score(b"cat", 0));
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
