use super::*;
use std::collections::{HashMap, VecDeque};

#[derive(Default, Serialize, Deserialize, Clone)]
pub(super) struct History {
    due: BTreeMap<String, (i32, usize)>,
    seen: BTreeMap<String, u64>,
    last_difficult: Option<String>,
    clock: u64,
    window: VecDeque<Position>,
}
type Unit = (Option<char>, char);
#[derive(Default)]
struct Sample {
    observations: usize,
    misses: usize,
    clean: Vec<u64>,
}
fn median(values: &mut [u64]) -> f64 {
    values.sort_unstable();
    let n = values.len();
    if n == 0 {
        0.
    } else {
        (values[n / 2] + values[(n - 1) / 2]) as f64 / 2.
    }
}
impl History {
    pub fn record(&mut self, c: &Course, e: &Exercise, line: &Line) {
        self.window.extend(&line.positions);
        let limit = c.training.review.adaptive.window_target_positions;
        self.window.drain(..self.window.len().saturating_sub(limit));
        if e.role.training() {
            self.clock += 1;
            self.seen.insert(e.id.clone(), self.clock);
            if line.score.errors > 0 {
                self.last_difficult = Some(e.id.clone());
            }
        }
    }
    pub fn schedule(&mut self, l: &Lesson, days: &[i32], today: i32, advance: bool) {
        let index = if advance {
            self.due.get(&l.id).map_or(0, |x| x.1 + 1)
        } else {
            0
        };
        if let Some(delta) = days.get(index) {
            self.due.insert(l.id.clone(), (today + delta, index));
        } else {
            self.due.remove(&l.id);
        }
    }
    pub fn due(&self, c: &Course, today: i32) -> Option<Task> {
        let (_, loc) = c
            .lessons()
            .filter_map(|(loc, l)| {
                let day = self.due.get(&l.id)?.0;
                (day <= today).then_some((day, loc))
            })
            .min()?;
        let mut t = self.pick(c, Some(loc))?;
        t.purpose = Purpose::Review;
        Some(t)
    }
    fn weights(&self, min: usize) -> HashMap<Unit, f64> {
        let mut samples = HashMap::<Unit, Sample>::new();
        let mut clean = vec![];
        for p in &self.window {
            if let Some(dt) = p.interval {
                clean.push(dt)
            }
            for unit in std::iter::once((None, p.ch)).chain(p.previous.map(|a| (Some(a), p.ch))) {
                let s = samples.entry(unit).or_default();
                s.observations += 1;
                s.misses += usize::from(p.missed);
                if let Some(dt) = p.interval {
                    s.clean.push(dt);
                }
            }
        }
        let base = median(&mut clean);
        samples
            .into_iter()
            .filter(|(_, s)| s.observations >= min)
            .map(|(key, mut s)| {
                let latency = if s.clean.len() >= min && base > 0. {
                    (median(&mut s.clean) / base - 1.).clamp(0., 1.)
                } else {
                    0.
                };
                (
                    key,
                    0.7 * s.misses as f64 / s.observations as f64 + 0.3 * latency,
                )
            })
            .collect()
    }
    pub fn pick(&self, c: &Course, only: Option<Location>) -> Option<Task> {
        let weights = self.weights(c.training.review.adaptive.min_observations);
        let mut candidates = vec![];
        for (loc, l) in c
            .lessons()
            .filter(|(loc, _)| only.is_none_or(|x| *loc == x))
        {
            for (index, e) in l
                .exercises
                .iter()
                .enumerate()
                .filter(|(_, e)| e.role.training())
            {
                let Some(&last) = self.seen.get(&e.id) else {
                    continue;
                };
                let mut counts = HashMap::<Unit, u32>::new();
                let mut prev = None;
                let mut score = 0.;
                for ch in e.text.chars() {
                    for u in std::iter::once((None, ch)).chain(prev.map(|p| (Some(p), ch))) {
                        let count = counts.entry(u).or_default();
                        *count += 1;
                        if *count <= 3 {
                            score += weights.get(&u).copied().unwrap_or_default()
                        }
                    }
                    prev = Some(ch);
                }
                score /= (e.text.chars().count() as f64).sqrt();
                let task = Task {
                    loc,
                    index,
                    purpose: Purpose::Weak,
                };
                candidates.push((task, score, last, &e.id));
            }
        }
        if candidates.iter().all(|(_, score, _, _)| *score == 0.) {
            return candidates
                .iter()
                .find(|x| Some(x.3) == self.last_difficult.as_ref())
                .or_else(|| candidates.iter().max_by_key(|x| x.2))
                .map(|x| x.0);
        }
        candidates.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.2.cmp(&b.2)).then(a.3.cmp(b.3)));
        candidates
            .iter()
            .find(|x| self.clock - x.2 >= 2)
            .or_else(|| candidates.first())
            .map(|x| x.0)
    }
}
