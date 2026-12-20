//! Offline typing course. Checkpoints always point at the start of a text.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod review;
use review::History;

#[derive(Deserialize)]
pub struct Course {
    pub keyboard: Keyboard,
    pub training: Training,
    pub levels: Vec<Level>,
}
#[derive(Deserialize)]
pub struct Keyboard {
    pub layout: String,
    pub home_left: String,
    pub home_right: String,
    pub keys: BTreeMap<char, Key>,
}
#[derive(Deserialize)]
pub struct Key {
    pub code: String,
    pub finger: String,
    pub shift: Option<String>,
}
#[derive(Deserialize)]
pub struct Training {
    pub start: String,
    pub session: Session,
    pub progression: Progression,
    pub review: Review,
}
#[derive(Deserialize)]
pub struct Session {
    pub minutes: u32,
    pub days_per_week: u32,
    pub instructions: String,
}
#[derive(Deserialize)]
pub struct Review {
    pub interval_days: Vec<i32>,
    pub adaptive: Adaptive,
}
#[derive(Deserialize)]
pub struct Adaptive {
    pub window_target_positions: usize,
    pub min_observations: usize,
}
#[derive(Deserialize)]
pub struct Progression {
    #[serde(rename = "final")]
    pub exam: Exam,
}
#[derive(Deserialize)]
pub struct Exam {
    pub min_cpm: u64,
    pub min_accuracy_pct: u64,
    pub forms_required: usize,
    pub instructions: String,
}
#[derive(Deserialize)]
pub struct Level {
    pub title: String,
    pub instruction: String,
    pub min_accuracy_pct: u64,
    pub reference_wpm: Option<u32>,
    pub lessons: Vec<Lesson>,
}
#[derive(Deserialize)]
pub struct Lesson {
    pub id: String,
    pub title: String,
    pub new_chars: Vec<char>,
    pub focus: Vec<String>,
    pub exercises: Vec<Exercise>,
}
#[derive(Deserialize)]
pub struct Exercise {
    pub id: String,
    pub role: Role,
    pub text: String,
}
#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Intro,
    Guided,
    Practice,
    Check,
    Exam,
}
impl Role {
    pub fn training(self) -> bool {
        matches!(self, Self::Guided | Self::Practice)
    }
}
pub type Location = (usize, usize);
impl Course {
    pub fn lesson(&self, (level, lesson): Location) -> &Lesson {
        &self.levels[level].lessons[lesson]
    }
    pub fn lessons(&self) -> impl Iterator<Item = (Location, &Lesson)> {
        self.levels
            .iter()
            .enumerate()
            .flat_map(|(i, l)| l.lessons.iter().enumerate().map(move |(j, x)| ((i, j), x)))
    }
}
#[derive(Serialize, Deserialize, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Score {
    pub accepted: u64,
    pub errors: u64,
    pub us: u64,
}
impl Score {
    pub fn pool(self, next: Self) -> Self {
        Self {
            accepted: self.accepted + next.accepted,
            errors: self.errors + next.errors,
            us: self.us + next.us,
        }
    }
    pub fn accuracy(self) -> f64 {
        100. * self.accepted as f64 / (self.accepted + self.errors).max(1) as f64
    }
    pub fn cpm(self) -> Option<f64> {
        (self.us > 0).then(|| 60e6 * self.accepted as f64 / self.us as f64)
    }
    pub fn qualifies(self, threshold: u64) -> bool {
        self.accepted > 0
            && (self.accepted * 100 >= threshold * (self.accepted + self.errors)
                || (self.accepted < 50 && self.errors <= 1))
    }
}
#[derive(Default, Serialize, Deserialize, Clone, Copy)]
struct Position {
    ch: char,
    previous: Option<char>,
    missed: bool,
    interval: Option<u64>,
}
pub struct Line {
    pub text: Vec<char>,
    pub score: Score,
    pub wrong: Option<char>,
    first: Option<u64>,
    last: u64,
    positions: Vec<Position>,
}
impl Line {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.chars().collect(),
            score: Score::default(),
            wrong: None,
            first: None,
            last: 0,
            positions: vec![],
        }
    }
    pub fn current(&self) -> Option<char> {
        self.text.get(self.positions.len()).copied()
    }
    pub fn started(&self) -> bool {
        self.first.is_some()
    }
    pub fn input(&mut self, ch: char, us: u64) {
        let Some(expected) = self.current() else {
            return;
        };
        if ch.is_control() {
            return;
        }
        let start = *self.first.get_or_insert(us);
        if expected != ch {
            self.score.errors += 1;
            self.wrong = Some(ch);
            return;
        }
        let missed = self.wrong.take().is_some();
        let delta = us.saturating_sub(self.last);
        let prev = self.positions.last();
        let clean = !missed && prev.is_some_and(|p| !p.missed) && delta <= 2_000_000;
        self.positions.push(Position {
            ch,
            previous: prev.map(|p| p.ch),
            missed,
            interval: clean.then_some(delta),
        });
        self.score.accepted += 1;
        self.last = us;
        self.score.us = us.saturating_sub(start);
    }
    pub fn difficult_pairs(&self) -> Vec<String> {
        let mut pairs = BTreeMap::new();
        for p in &self.positions {
            if let Some(a) = p.previous {
                let t = pairs.entry((a, p.ch)).or_insert((0, 0));
                t.0 += usize::from(p.missed);
                t.1 = t.1.max(p.interval.unwrap_or_default());
            }
        }
        let mut ranked: Vec<_> = pairs.into_iter().collect();
        ranked.sort_by_key(|(_, s)| std::cmp::Reverse(*s));
        ranked
            .into_iter()
            .take(2)
            .map(|((a, b), _)| format!("{a}{b}").replace(' ', "␣"))
            .collect()
    }
}

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Progress {
    passed: BTreeSet<String>,
    attempts: BTreeMap<String, Attempt>,
    pub exam: ExamRecord,
    history: History,
}
#[derive(Default, Serialize, Deserialize, Clone)]
struct Attempt {
    next: String,
    first: Option<Score>,
    repair: bool,
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct ExamRecord {
    pub day: Option<i32>,
    pub streak: usize,
    used: Vec<usize>,
    pub recycled: bool,
}
impl ExamRecord {
    pub fn reused(&self, count: usize) -> bool {
        self.recycled || self.used.len() >= count
    }
    pub fn draw(&self, count: usize, seed: usize) -> usize {
        let available: Vec<_> = (0..count)
            .filter(|i| {
                if self.used.len() >= count {
                    self.used.last() != Some(i)
                } else {
                    !self.used.contains(i)
                }
            })
            .collect();
        available[seed % available.len()]
    }
    // Reserve the first attempt at the first keystroke. Exiting halfway
    // cannot be used to reroll the form or retain a broken streak.
    pub fn begin(&mut self, day: i32, index: usize, count: usize) -> Option<usize> {
        if self.day.is_some_and(|d| d >= day) {
            return None;
        }
        self.day = Some(day);
        if self.used.len() >= count {
            self.used.clear();
            self.recycled = true;
        }
        self.used.push(index);
        Some(std::mem::take(&mut self.streak))
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Lesson,
    Repair,
    Review,
    Weak,
    Exam,
}
#[derive(Debug, Clone, Copy)]
pub struct Task {
    pub loc: Location,
    pub index: usize,
    pub purpose: Purpose,
}
impl Task {
    pub fn exercise(self, course: &Course) -> &Exercise {
        &course.lesson(self.loc).exercises[self.index]
    }
}
#[derive(PartialEq, Eq, Debug)]
pub enum Outcome {
    Next,
    Passed,
    Retry,
    Reviewed(bool),
    Practised,
    Exam(bool),
}
impl Progress {
    pub fn in_progress(&self, l: &Lesson) -> bool {
        self.attempts.contains_key(&l.id)
    }
    pub fn passed(&self, l: &Lesson) -> bool {
        self.passed.contains(&l.id)
    }
    pub fn next(&self, c: &Course) -> Option<Location> {
        c.lessons()
            .find(|(_, l)| !self.passed(l))
            .map(|(loc, _)| loc)
    }
    pub fn task(&self, c: &Course, loc: Location, seed: usize) -> Task {
        let l = c.lesson(loc);
        if l.exercises[0].role == Role::Exam {
            return Task {
                loc,
                index: self.exam.draw(l.exercises.len(), seed),
                purpose: Purpose::Exam,
            };
        }
        let a = self.attempts.get(&l.id);
        let index = a
            .and_then(|s| l.exercises.iter().position(|x| x.id == s.next))
            .unwrap_or(0);
        let repair = a.is_some_and(|a| a.repair) && l.exercises[index].role.training();
        Task {
            loc,
            index,
            purpose: if repair {
                Purpose::Repair
            } else {
                Purpose::Lesson
            },
        }
    }
    pub fn check_total(&self, c: &Course, t: Task, score: Score) -> Option<Score> {
        let l = c.lesson(t.loc);
        if t.exercise(c).role != Role::Check || t.index + 1 != l.exercises.len() {
            return None;
        }
        self.attempts.get(&l.id)?.first.map(|s| s.pool(score))
    }
    pub fn due(&self, c: &Course, day: i32) -> Option<Task> {
        self.history.due(c, day)
    }
    pub fn weak(&self, c: &Course) -> Option<Task> {
        self.history.pick(c, None)
    }
    pub fn finish(
        &mut self,
        c: &Course,
        t: Task,
        line: &Line,
        blind: bool,
        day: i32,
        prior: usize,
    ) -> Outcome {
        let l = c.lesson(t.loc);
        let e = t.exercise(c);
        let threshold = c.levels[t.loc.0].min_accuracy_pct;
        let intervals = &c.training.review.interval_days;
        let score = line.score;
        assert!(line.current().is_none() && score.accepted as usize == e.text.chars().count());
        self.history.record(c, e, line);
        match t.purpose {
            Purpose::Exam => {
                let exam = &c.training.progression.exam;
                let ok = blind
                    && score.us > 0
                    && score.accepted * 100
                        >= exam.min_accuracy_pct * (score.accepted + score.errors)
                    && score.accepted * 60_000_000 >= exam.min_cpm * score.us;
                if ok {
                    self.exam.streak = prior + 1;
                    if self.exam.streak >= exam.forms_required {
                        self.passed.insert(l.id.clone());
                        return Outcome::Passed;
                    }
                }
                return Outcome::Exam(ok);
            }
            Purpose::Weak => return Outcome::Practised,
            Purpose::Review => {
                let ok = score.qualifies(threshold);
                self.history.schedule(l, intervals, day, ok);
                return Outcome::Reviewed(ok);
            }
            _ => (),
        }
        let mut next = Attempt::default();
        let first_check = || {
            l.exercises
                .iter()
                .position(|e| e.role == Role::Check)
                .unwrap()
        };
        let index = if t.purpose == Purpose::Repair {
            first_check()
        } else if let Some(total) = self.check_total(c, t, score) {
            if blind && total.qualifies(threshold) {
                if self.passed.insert(l.id.clone()) {
                    self.history.schedule(l, intervals, day, false);
                }
                self.attempts.remove(&l.id);
                return Outcome::Passed;
            }
            next.repair = true;
            self.history.pick(c, Some(t.loc)).unwrap().index
        } else if e.role == Role::Check && t.index + 1 == l.exercises.len() {
            first_check()
        } else {
            if e.role == Role::Check {
                next.first = Some(score);
            }
            t.index + 1
        };
        next.next = l.exercises[index].id.clone();
        let outcome = if next.repair {
            Outcome::Retry
        } else {
            Outcome::Next
        };
        self.attempts.insert(l.id.clone(), next);
        outcome
    }
}
