use crate::{code, learner::Model};
#[derive(Default, Clone, Copy, Debug)]
pub struct Key {
    pub us: u64,
    pub physical: u32,
    pub logical: u32,
    pub ch: Option<char>,
    pub mods: u32,
    pub up: bool,
}
#[derive(Default, Clone, Copy, Debug)]
pub struct Event {
    pub key: Key,
    pub at: usize,
    pub expected: Option<char>,
    pub repeat: bool,
    pub overlap: bool,
    pub interruption: bool,
    pub hold: u64,
    pub iki: u64,
    pub sample: Trail,
}
#[derive(Default, Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Metrics {
    /// Number of characters retired from the active practice buffer.
    #[serde(default)]
    pub retired: usize,
    #[serde(default)]
    pub retired_correct: u32,
    #[serde(default)]
    pub credited_through: usize,
    pub elapsed: u64,
    pub printable: u32,
    pub correct: u32,
    pub keys: u32,
    pub attempts: u32,
    pub first: u32,
    pub fixes: u32,
    pub pos: usize,
    pub overlaps: u32,
    pub hold: u64,
    pub releases: u32,
    pub bins: [u32; 8],
    pub consistency: f32,
    pub fatigue: f32,
}
fn ratio(n: u32, d: u32) -> f64 {
    if d == 0 { 0. } else { n as f64 / d as f64 }
}
impl Metrics {
    pub fn cpm(&self) -> f64 {
        if self.elapsed == 0 {
            0.
        } else {
            self.correct as f64 * 60e6 / self.elapsed as f64
        }
    }
    pub fn net(&self) -> f64 {
        self.cpm() / 5.
    }
    pub fn gross(&self) -> f64 {
        if self.elapsed == 0 {
            0.
        } else {
            self.printable as f64 * 12e6 / self.elapsed as f64
        }
    }
    pub fn first_pass(&self) -> f64 {
        ratio(self.first, self.attempts)
    }
    pub fn accuracy(&self) -> f64 {
        ratio(self.correct, (self.retired + self.pos) as u32)
    }
    pub fn corrections(&self) -> f64 {
        ratio(self.fixes, self.attempts)
    }
    pub fn kspc(&self) -> f64 {
        ratio(self.keys, self.correct)
    }
    pub fn safe(&self) -> bool {
        self.attempts >= 12
            && self.first_pass() >= 0.97
            && self.corrections() < 0.04
            && self.fatigue < 0.4
    }
}
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Rhythm {
    samples: [f32; 31],
    n: usize,
    baseline: Option<(f32, f32, f32)>,
    error: f32,
}
impl Rhythm {
    fn accept(&mut self, ms: f32, m: &mut Metrics, ordered: &mut Option<[f32; 31]>) -> bool {
        let v = ms.ln();
        let n = self.n.min(31);
        let sorted = ordered.get_or_insert_with(|| {
            let mut a = self.samples;
            a[..n].sort_unstable_by(f32::total_cmp);
            a
        });
        if n >= 9 {
            let med = sorted[n / 2];
            let diff = (v - med).abs();
            const SCALE: f32 = 4. * 1.4826;
            // diff > SCALE * upper_median(deviations) iff more than half
            // the scaled deviations are strictly below diff. Keep f32 ties.
            if diff > SCALE * 0.08
                && sorted[..n]
                    .iter()
                    .filter(|&&sample| diff > SCALE * (sample - med).abs())
                    .count()
                    > n / 2
            {
                return false;
            }
        }
        let mut used = n;
        if n == sorted.len() {
            let old = self.samples[self.n % sorted.len()];
            let pos = sorted.partition_point(|x| *x < old);
            sorted.copy_within(pos + 1..n, pos);
            used -= 1;
        }
        let pos = sorted[..used].partition_point(|x| *x < v);
        sorted.copy_within(pos..used, pos + 1);
        sorted[pos] = v;
        self.samples[self.n % 31] = v;
        self.n += 1;
        let n = self.n.min(31);
        let s = &self.samples[..n];
        let avg = s.iter().sum::<f32>() / n as f32;
        let sd = (s.iter().map(|x| (x - avg).powi(2)).sum::<f32>() / n as f32).sqrt();
        if n >= 4 {
            m.consistency = (-sd).exp()
        }
        if n == 31 {
            let &mut (b, e, d) = self.baseline.get_or_insert((avg, self.error, sd));
            m.fatigue =
                (0.45 * (avg - b) + 0.30 * (self.error - e) + 0.25 * (sd - d)).clamp(0., 1.);
        }
        true
    }
}
/// Only the correctness mask is needed for display and undo. Do not retain
/// arbitrary mistyped characters when raw event recording is disabled.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Progress {
    pub target: String,
    matched: Vec<bool>,
    metrics: Metrics,
    rhythm: Rhythm,
    pub reserve: String,
    pub seed: u64,
    pub last_us: u64,
    #[serde(default)]
    speed: Vec<f64>,
}
impl Progress {
    pub fn valid(&self) -> bool {
        let n = self.target.chars().count();
        let m = self.metrics;
        (1..=32768).contains(&n)
            && !self.target.contains('\0')
            && self.matched.len() == m.pos
            && m.retired <= u32::MAX as usize
            && m.retired_correct as usize <= m.retired
            && m.retired + m.pos <= m.attempts as usize
            && m.attempts as usize <= n + m.retired
            && m.first <= m.attempts
            && m.correct as usize
                == m.retired_correct as usize + self.matched.iter().filter(|x| **x).count()
            && self.reserve.len() < 65536
            // Legacy saves can reset attempts while retaining the rhythm window.
            && self.rhythm.n < usize::MAX / 2
            && self.speed.len() <= 3600
            && self.last_us < u64::MAX / 2
            && m.elapsed < u64::MAX / 2
    }
}
/// Last four consecutive first attempts within one word. Intervals are
/// newest first. The worker aggregates the suffixes, even with raw logging off.
#[derive(Default, Clone, Copy, Debug)]
pub struct Trail {
    pub gram: u32,
    pub errors: u8,
    pub intervals: [u32; 3],
}
impl Trail {
    fn append(&mut self, expected: char, ok: bool, us: u64) {
        let valid = (20_000..=1_500_000).contains(&us);
        if !valid
            || !expected.is_alphabetic()
            || !matches!(self.gram as u8, b'a'..=b'z' | 128..=160)
        {
            *self = Self::default();
        }
        self.gram = self.gram << 8 | u32::from(code(expected));
        self.errors = self.errors << 1 | u8::from(!ok);
        self.intervals.rotate_right(1);
        self.intervals[0] = if valid { us as u32 } else { 0 };
        if !expected.is_alphabetic() {
            self.gram &= 255;
        }
    }
}
pub struct Session {
    trail: Trail,
    boundary: Option<usize>,
    pub target: Vec<char>,
    pub typed: Vec<char>,
    pub m: Metrics,
    pub events: Vec<Event>,
    pub speed: Vec<f64>,
    record_speed: bool,
    last_sample: u64,
    pub model: Model,
    pub ru: bool,
    pub train: bool,
    pub strict: bool,
    held: [Option<(u64, bool)>; 512],
    active: usize,
    start: Option<u64>,
    carry: u64,
    pub expired: bool,
    last: Option<u64>,
    rhythm: Rhythm,
    // Derived from the ring on first use, never copied into checkpoints.
    ordered: Option<[f32; 31]>,
    clean: bool,
}
impl Session {
    pub fn new(text: &str, ru: bool, mut model: Model) -> Self {
        let target: Vec<_> = text.chars().collect();
        model.reserve_skills(256);
        Self {
            typed: Vec::with_capacity(target.len()),
            trail: Trail::default(),
            boundary: None,
            target,
            m: Metrics::default(),
            speed: Vec::new(),
            record_speed: true,
            last_sample: 0,
            events: Vec::with_capacity(256),
            model,
            ru,
            train: true,
            strict: false,
            held: [None; 512],
            active: 0,
            start: None,
            carry: 0,
            expired: false,
            last: None,
            rhythm: Rhythm::default(),
            ordered: None,
            clean: false,
        }
    }
    pub fn disable_speed_chart(&mut self) {
        self.record_speed = false;
        self.speed = Vec::new();
    }
    pub fn checkpoint(&self) -> Progress {
        self.checkpoint_with_speed(true)
    }
    /// Continuous practice never produces a history chart. Its checkpoint
    /// should stay proportional to the active buffer, even after hours.
    pub fn checkpoint_with_speed(&self, include_speed: bool) -> Progress {
        Progress {
            target: self.target.iter().collect(),
            matched: self
                .typed
                .iter()
                .zip(&self.target)
                .map(|(a, b)| a == b)
                .collect(),
            metrics: self.m,
            rhythm: self.rhythm.clone(),
            reserve: String::new(),
            seed: 0,
            last_us: 0,
            speed: if include_speed {
                self.speed.clone()
            } else {
                Vec::new()
            },
        }
    }
    pub fn restore(progress: Progress, ru: bool, model: Model, train: bool) -> Self {
        let mut s = Self::new(&progress.target, ru, model);
        for (&ch, matched) in s.target.iter().zip(progress.matched) {
            s.typed.push(if matched { ch } else { '\0' });
        }
        s.train = train;
        s.speed = progress.speed;
        s.last_sample = progress.metrics.elapsed / 1_000_000;
        s.rhythm = progress.rhythm;
        s.m = progress.metrics;
        s.carry = s.m.elapsed;
        s
    }
    pub fn elapsed_at(&self, us: u64) -> u64 {
        self.carry + self.start.map_or(0, |t| us.saturating_sub(t))
    }
    pub fn reset_clock(&mut self) {
        self.start = None;
        self.carry = 0;
        self.m.elapsed = 0;
    }
    pub fn start_clock(&mut self, us: u64) {
        self.start.get_or_insert(us);
    }
    pub fn pause(&mut self, us: u64) {
        self.carry = self.elapsed_at(us);
        self.m.elapsed = self.carry;
        self.start = None;
        self.blur();
    }
    /// Credit a word at its last correct character, including a corrected
    /// typo. Backspacing or reloading a checkpoint cannot count it twice.
    pub fn practice_word(&mut self) -> bool {
        let end = self.m.pos;
        let absolute = self.m.retired + end;
        if end == 0
            || absolute <= self.m.credited_through
            || self.target[end - 1] == ' '
            || self.target.get(end).is_some_and(|&ch| ch != ' ')
        {
            return false;
        }
        let start = self.target[..end]
            .iter()
            .rposition(|&ch| ch == ' ')
            .map_or(0, |i| i + 1);
        if self.typed[start..end] != self.target[start..end] {
            return false;
        }
        self.m.credited_through = absolute;
        true
    }
    pub fn needs_block(&mut self) -> bool {
        let boundary = *self.boundary.get_or_insert_with(|| {
            self.target
                .iter()
                .enumerate()
                .filter(|(_, c)| **c == ' ')
                .nth(29)
                .map_or(usize::MAX, |(i, _)| i + 1)
        });
        self.m.pos >= boundary
    }
    pub fn slide(&mut self, block: &str) {
        assert!(self.needs_block());
        let end = self.boundary.take().unwrap();
        self.m.retired += end;
        self.m.retired_correct += self.typed[..end]
            .iter()
            .zip(&self.target)
            .filter(|(a, b)| a == b)
            .count() as u32;
        self.m.pos -= end;
        self.target.drain(..end);
        self.typed.drain(..end);
        self.target.push(' ');
        self.target.extend(block.chars());
    }
    pub fn blur(&mut self) {
        self.held.fill(None);
        self.active = 0;
        self.last = None;
        self.clean = false
    }
    /// A pending mistake in strict mode is painted at the retry position.
    pub fn cursor(&self) -> usize {
        if self.strict {
            self.m.correct as usize
        } else {
            self.m.pos
        }
    }
    pub fn complete(&self) -> bool {
        self.expired
            || (self.m.pos == self.target.len()
                && (!self.strict || self.m.pos == self.m.correct as usize))
    }
    pub fn input(&mut self, key: Key, now: i64) -> bool {
        let i = self.typed.len();
        let mut e = Event {
            key,
            at: self.m.retired + i,
            expected: self.target.get(i).copied(),
            ..Default::default()
        };
        let slot = self.held.get_mut(key.physical as usize);
        let m = &mut self.m;
        if key.up {
            if let Some((t, printable)) = slot.and_then(Option::take) {
                e.hold = key.us.saturating_sub(t);
                if printable {
                    self.active -= 1;
                    m.hold += e.hold;
                    m.releases += 1
                }
                self.events.push(e);
            }
            return false;
        }
        let printable = key.ch.is_some_and(|c| !c.is_control());
        if let Some(s) = slot {
            e.repeat = s.is_some();
            if !e.repeat {
                *s = Some((key.us, printable));
                e.overlap = self.active > 0 && printable;
                self.active += printable as usize
            }
        }
        if e.repeat {
            self.events.push(e);
            return false;
        }
        m.keys += 1;
        let Some(c) = key.ch else {
            self.events.push(e);
            return false;
        };
        if c == '\x08' {
            if let Some(old) = self.typed.pop() {
                m.pos -= 1;
                m.correct -= (old == self.target[m.pos]) as u32;
                m.fixes += 1;
                let id = code(self.target[m.pos]) as u32;
                if self.train {
                    self.model.record_fix(id);
                }
                m.elapsed = self.carry + key.us.saturating_sub(*self.start.get_or_insert(key.us))
            }
            self.last = None;
            self.clean = false;
            self.events.push(e);
            return true;
        }
        // In Rhythm a wrong key remains red until Backspace or a retry.
        // Never skip an untyped position, including the last character.
        if self.strict && printable && m.pos > m.correct as usize {
            self.typed.pop();
            m.pos -= 1;
            e.at = m.pos;
            e.expected = self.target.get(m.pos).copied();
        }
        if !printable || e.expected.is_none() {
            self.events.push(e);
            return false;
        }
        m.elapsed = self.carry + key.us.saturating_sub(*self.start.get_or_insert(key.us));
        e.iki = self
            .last
            .replace(key.us)
            .map_or(0, |t| key.us.saturating_sub(t));
        e.interruption = e.iki > 2_500_000;
        let ok = e.expected == Some(c);
        let i = m.pos;
        let first = m.retired + i == m.attempts as usize;
        let mut ms = 0.;
        if first {
            self.trail.append(self.target[i], ok, e.iki);
            e.sample = self.trail;
            m.attempts += 1;
            m.first += ok as u32;
            self.rhythm.error = 0.92 * self.rhythm.error + 0.08 * (!ok as u32 as f32);
            if ok && self.clean && !e.interruption && e.iki > 0 {
                m.bins[(e.iki / 80000).min(7) as usize] += 1;
                let dt = e.iki as f32 / 1000.;
                if self.rhythm.accept(dt, m, &mut self.ordered) {
                    ms = dt
                }
            }
            if self.train {
                // GDK_SHIFT_MASK is normalized to bit 0 at the input boundary.
                if key.mods & 1 != 0 {
                    self.model.observe(
                        4 * crate::learner::CONTEXT + u32::from(code(self.target[i])),
                        ok,
                        ms,
                        now,
                    )
                }
                self.model.learn(&self.target, i, ok, ms, now, self.ru)
            }
        }
        if !first {
            self.trail = Trail::default();
        }
        self.clean = ok && first;
        m.overlaps += e.overlap as u32;
        m.printable += 1;
        m.correct += ok as u32;
        m.pos += 1;
        // One sample per active second, bounded even in very long sessions.
        let second = m.elapsed / 1_000_000;
        if self.record_speed && second > self.last_sample && self.speed.len() < 3600 {
            self.last_sample = second;
            self.speed.push(m.net());
        }
        self.typed.push(c);
        self.events.push(e);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn press(s: &mut Session, ch: char, us: u64) {
        let k = Key {
            ch: Some(ch),
            us,
            ..Default::default()
        };
        assert!(s.input(k, 0));
        s.input(Key { up: true, ..k }, 0);
    }
    #[test]
    fn practice_retires_thirty_words_and_resumes_without_losing_totals() {
        let block = "ёж ".repeat(30);
        let mut s = Session::new(block.repeat(2).trim(), true, Model::default());
        let mut time = 0;
        for round in 1..=50 {
            for (i, ch) in block.chars().enumerate() {
                assert!(!s.needs_block());
                press(&mut s, if i == 0 { 'я' } else { ch }, time);
                time += 100_000;
            }
            assert!(s.needs_block());
            let before = s.m;
            s.slide(block.trim());
            assert_eq!(s.m.net(), before.net());
            assert_eq!(s.m.accuracy(), before.accuracy());
            assert_eq!(s.m.retired, 90 * round);
            assert_eq!(s.m.correct, 89 * round as u32);
            assert_eq!(s.m.pos, 0);
            assert_eq!(s.target.len(), 179);
            assert!(s.typed.is_empty());
            let checkpoint = s.checkpoint();
            assert!(checkpoint.valid());
            s = Session::restore(checkpoint, true, s.model, true);
        }
        press(&mut s, 'ё', time);
        press(&mut s, '\x08', time + 10);
        assert_eq!(s.m.correct, 4450);
        assert_eq!(s.m.attempts, 4501);
    }
    #[test]
    fn pause_breaks_diagnostic_intervals_and_freezes_elapsed() {
        let mut s = Session::new("book", false, Default::default());
        press(&mut s, 'b', 10);
        press(&mut s, 'o', 100_010);
        s.pause(110_010);
        press(&mut s, 'o', 1_200_010);
        assert_eq!(s.m.elapsed, 110_000);
        assert_eq!(s.events[4].sample.gram, u32::from(b'o'));
        assert_eq!(s.events[4].iki, 0);
        press(&mut s, 'k', 1_300_010);
        assert_eq!(s.m.elapsed, 210_000);
        assert_eq!(s.events[6].sample.gram, 0x6f6b);
    }
}

#[test]
fn rolling_filter_matches_two_sorts_after_wrap_and_restore() {
    let mut rhythm = Rhythm::default();
    let mut sorted = None;
    let mut metrics = Metrics::default();
    let mut seed = 123u32;
    let mut rejected = 0;
    for i in 0..12000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let ms = match i % 10 {
            0 => 2450.,
            1..=4 => 160.,
            _ => 60. + (seed % 300) as f32,
        };
        let mut a = rhythm.samples;
        let n = rhythm.n.min(31);
        let expected = if n < 9 {
            true
        } else {
            a[..n].sort_unstable_by(f32::total_cmp);
            let median = a[n / 2];
            for v in &mut a[..n] {
                *v = (*v - median).abs();
            }
            a[..n].sort_unstable_by(f32::total_cmp);
            (f32::ln(ms) - median).abs() <= 4. * 1.4826 * a[n / 2].max(0.08)
        };
        if i % 127 == 0 {
            sorted = None;
        }
        assert_eq!(
            rhythm.accept(ms, &mut metrics, &mut sorted),
            expected,
            "sample {i}"
        );
        rejected += usize::from(!expected);
        let mut ring = rhythm.samples;
        let n = rhythm.n.min(31);
        ring[..n].sort_unstable_by(f32::total_cmp);
        assert_eq!(sorted.unwrap()[..n], ring[..n]);
    }
    assert!(rejected > 1000 && rhythm.n > 5000);
}

#[test]
fn practice_credit_survives_backspace_and_resume() {
    let mut s = Session::new("one two three", false, Default::default());
    let mut n = 0;
    for (i, ch) in "one\x08e twa\x08o".chars().enumerate() {
        s.input(
            Key {
                ch: Some(ch),
                physical: i as u32,
                us: i as u64,
                ..Default::default()
            },
            0,
        );
        n += usize::from(ch != '\x08' && s.practice_word());
    }
    assert_eq!(n, 2);
    let mut s = Session::restore(s.checkpoint(), false, s.model, true);
    assert!(!s.practice_word());
}
