mod balance;
use crate::{Mode, corpus::Corpus, grams, learner::Model};
pub use balance::Digits;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Weights(pub [f32; 8]);
impl Default for Weights {
    fn default() -> Self {
        Self([0.28, 0.17, 0.14, 0.11, 0.10, 0.10, 0.10, 0.12])
    }
}
// A block borrows one immutable model at a fixed time. Reuse the expensive
// per-gram terms across candidates, but always recompute novelty and overlap.
// A collision replaces one entry. No scores survive an update or a profile swap.
#[derive(Clone, Copy, Default)]
struct Rating {
    gram: u32,
    deficit: f32,
    review: f32,
    explore: f32,
    risk: f32,
    jitter: f32,
}
struct Ratings<'a> {
    model: &'a Model,
    now: i64,
    slots: Vec<Rating>,
}
impl<'a> Ratings<'a> {
    const BITS: u32 = 11;
    fn new(model: &'a Model, now: i64) -> Self {
        Self {
            model,
            now,
            slots: Vec::new(),
        }
    }
    fn get(&mut self, gram: u32) -> Rating {
        let index = (gram.wrapping_mul(0x9e3779b9) >> (32 - Self::BITS)) as usize;
        let slot = &mut self.slots[index];
        if slot.gram != gram || gram == 0 {
            let skill = self.model.skills().get(&gram).copied().unwrap_or_default();
            *slot = Rating {
                gram,
                deficit: skill.deficit(),
                review: 1. - skill.retention(self.now),
                explore: 1. - skill.confidence(),
                risk: skill.risk(),
                jitter: skill.var.sqrt(),
            };
        }
        *slot
    }
}
pub struct Selector {
    pub corpus: Corpus,
    pub weights: Weights,
    pub seed: u64,
    pub allowed: u64,
    pub limit: usize,
    pub mode: Mode,
    pub ease: bool,
    recent: VecDeque<(usize, u64)>,
    candidates: Vec<usize>,
}
impl Selector {
    pub fn new(corpus: Corpus, seed: u64) -> Self {
        Self {
            corpus,
            seed,
            weights: Weights::default(),
            allowed: u64::MAX,
            limit: usize::MAX,
            mode: Mode::Adaptive,
            ease: false,
            recent: VecDeque::with_capacity(24),
            candidates: Vec::new(),
        }
    }
    fn random(&mut self) -> usize {
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.seed >> 32) as usize
    }
    fn focus(&self, model: &Model) -> Option<u32> {
        if matches!(self.mode, Mode::Exam | Mode::Race | Mode::Rhythm) {
            return None;
        }
        if self.mode == Mode::Drill {
            model.weakest(3, 4).or_else(|| model.weakest(2, 1))
        } else {
            model.weakest(0, 4)
        }
    }

    pub fn pick(&mut self, model: &Model, now: i64) -> Option<&str> {
        self.pick_focused(&mut Ratings::new(model, now), self.focus(model))
    }

    fn pick_focused(&mut self, ratings: &mut Ratings<'_>, focus: Option<u32>) -> Option<&str> {
        let size = self.corpus.size().min(self.limit).max(1);
        if matches!(self.mode, Mode::Exam | Mode::Rhythm | Mode::Race)
            || (self.mode == Mode::Weak && focus.is_none())
        {
            let mut i = self.random() % size;
            for _ in 0..6 {
                if !self.recent.iter().any(|&(j, _)| j == i) {
                    break;
                }
                i = self.random() % size;
            }
            if self.recent.len() == 24 {
                self.recent.pop_front();
            }
            self.recent.push_back((i, 0));
            return Some(self.corpus.word(i)?.text);
        }
        let cold = ratings.model.skills().is_empty();
        if !cold && ratings.slots.is_empty() {
            ratings.slots.resize(1 << Ratings::BITS, Rating::default());
        }
        let start = self.random() % size;
        let mut top = [(f32::NEG_INFINITY, 0, 0); 4];
        let pool = &mut self.candidates;
        pool.clear();
        if let Some(g) = focus {
            pool.extend(self.corpus.matching(g).take(48).take_while(|i| *i < size))
        }
        // Include the starter vocabulary for early keyboard lessons even when
        // the random window is far down the frequency list.
        if self.allowed != u64::MAX {
            pool.extend(0..size.min(160));
        }
        pool.extend((0..size.min(80)).map(|x| (x + start) % size));
        pool.sort_unstable();
        pool.dedup();
        for &i in pool.iter() {
            let Some(w) = self.corpus.word(i) else {
                continue;
            };
            if w.mask & !self.allowed != 0 {
                continue;
            }
            let (mut deficit, mut review, mut explore, mut risk, mut n, mut hit, mut jitter) =
                (0., 0., 0., 0., 0., false, 0.);
            if cold {
                // All grams have the same default prior. Keep the sum (rather
                // than cancelling n) to preserve f32 scoring and tie breaks.
                let len = w.ids.len();
                n = (len + len.saturating_sub(1) + len.saturating_sub(2)) as f32;
                let prior = crate::learner::Skill::default();
                deficit = prior.deficit() * n;
                risk = prior.risk() * n;
                explore = n;
            } else {
                for g in grams(w.ids) {
                    let r = ratings.get(g);
                    deficit += r.deficit;
                    review += r.review;
                    explore += r.explore;
                    risk += r.risk;
                    jitter += r.jitter;
                    n += 1.;
                    hit |= Some(g) == focus;
                }
            }
            let distance = self.recent.iter().rev().position(|&(j, _)| i == j);
            let novelty = 1. - distance.map_or(0., |d| 1. / (d + 1) as f32);
            let similarity = self.recent.back().map_or(0., |&(_, m)| {
                (m & w.mask).count_ones() as f32 / (m | w.mask).count_ones().max(1) as f32
            });
            let overload = (risk / n - 0.03_f32).max(0.);
            let [a, b, c, d, e, f, g, h] = self.weights.0;
            let mut score = a * deficit / n
                + b * w.transfer
                + c * review / n
                + d * explore / n
                + e * w.frequency
                + f * (1. - (w.difficulty - 0.32).abs())
                + g * novelty
                - h * overload * overload
                - 0.08 * similarity;
            if self.ease || matches!(self.mode, Mode::Accuracy | Mode::Speed) {
                score -= 3. * overload + 0.25 * w.difficulty
            }
            if self.mode == Mode::Review {
                score += review / n * 3.
            }
            if self.mode == Mode::Smooth {
                score += jitter / n / 120.
            }
            if hit {
                score += if matches!(self.mode, Mode::Drill | Mode::Weak) {
                    1.
                } else {
                    0.09
                }
            }
            if let Some(p) = distance {
                score -= 2. - p as f32 / 20.
            }
            if score > top[3].0 {
                top[3] = (score, i, w.mask);
                top.sort_unstable_by(|x, y| y.0.total_cmp(&x.0))
            }
        }
        let count = top
            .iter()
            .take_while(|x| x.0 >= top[0].0 - 0.055 && x.0.is_finite())
            .count();
        if count == 0 {
            return None;
        }
        let (_, i, mask) = top[self.random() % count];
        if self.recent.len() == 24 {
            self.recent.pop_front();
        }
        self.recent.push_back((i, mask));
        Some(self.corpus.word(i)?.text)
    }
    pub fn block(&mut self, m: &Model, now: i64, n: usize) -> String {
        if n == 0 {
            return String::new();
        }
        // The model cannot change during a block. Only seed and recent words advance.
        let mut ratings = Ratings::new(m, now);
        let focus = if self.mode == Mode::Weak {
            None
        } else {
            self.focus(m)
        };
        let mut weak = Vec::new();
        if self.mode == Mode::Weak {
            for (&gram, &skill) in m.skills() {
                if !(33..crate::learner::CONTEXT).contains(&gram) || skill.n < 4 {
                    continue;
                }
                let score = skill.deficit() * skill.confidence();
                let index = weak.partition_point(|&(_, v)| v > score);
                if index < 6 {
                    weak.insert(index, (gram, score));
                    weak.truncate(6);
                }
            }
        }
        let mut s = String::with_capacity(n.min(300) * 10);
        let mut rotation = weak_rotation(&weak);
        for _ in 0..n {
            let focus = if self.mode == Mode::Weak {
                rotation.next().flatten()
            } else {
                focus
            };
            if let Some(w) = self.pick_focused(&mut ratings, focus) {
                if !s.is_empty() {
                    s.push(' ')
                }
                s.push_str(w)
            }
        }
        s
    }
}

// An ordinary word must not consume a target, even for exactly four targets.
fn weak_rotation(weak: &[(u32, f32)]) -> impl Iterator<Item = Option<u32>> {
    let mut targets = weak.iter().cycle();
    (0usize..).map(move |i| {
        if i % 4 == 3 {
            None
        } else {
            targets.next().map(|&(gram, _)| gram)
        }
    })
}

#[test]
fn ordinary_words_do_not_skip_weak_targets() {
    let weak = [(1, 1.), (2, 0.9), (3, 0.8), (4, 0.7)];
    assert_eq!(
        weak_rotation(&weak).take(6).collect::<Vec<_>>(),
        [Some(1), Some(2), Some(3), None, Some(4), Some(1)]
    );
    assert!(weak_rotation(&[]).take(6).all(|g| g.is_none()));
}

#[test]
fn cached_terms_recompute_on_collision_and_new_block() {
    let mut m = Model::default();
    for gram in 1..=10_000 {
        m.observe(gram, gram % 5 != 0, gram as f32 / 10., 100);
    }
    for now in [100, 1_000_000] {
        let mut cache = Ratings::new(&m, now);
        cache.slots.resize(1 << Ratings::BITS, Rating::default());
        for gram in (0..=10_000).chain((0..=10_000).rev()) {
            let r = cache.get(gram);
            let s = m.skills().get(&gram).copied().unwrap_or_default();
            assert_eq!(r.deficit, s.deficit());
            assert_eq!(r.review, 1. - s.retention(now));
            assert_eq!(r.explore, 1. - s.confidence());
            assert_eq!(r.risk, s.risk());
            assert_eq!(r.jitter, s.var.sqrt());
        }
    }
}

#[test]
fn cold_prior_preserves_the_original_scores_and_order() {
    // An unused context key forces the per-gram path without changing any score.
    let mut warm = Model::default();
    warm.observe(crate::learner::CONTEXT, false, 0., 1);
    for ru in [true, false] {
        let mut a = Selector::new(Corpus::builtin(ru), 44);
        let mut b = Selector::new(Corpus::builtin(ru), 44);
        assert_eq!(
            a.block(&Model::default(), 100, 100),
            b.block(&warm, 100, 100)
        );
        assert_eq!(a.seed, b.seed);
    }
}
