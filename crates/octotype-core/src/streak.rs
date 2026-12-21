//! Count local calendar dates, but time the flame using elapsed Unix seconds.
use serde::{Deserialize, Serialize};

const ACTIVE: i64 = 24 * 3600;
const EXPIRED: i64 = ACTIVE + 12 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flame {
    Burning,
    Frozen { remaining: i64 },
    Inactive,
}

#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq, Eq)]
pub struct Streak {
    last: Option<i32>,
    #[serde(default)]
    last_at: Option<i64>,
    pub days: u32,
    practice_day: Option<i32>,
    pub words: u8,
    /// Local day -> whether the goal was met during the rescue window.
    #[serde(default)]
    calendar: std::collections::BTreeMap<i32, bool>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Credit {
    Tick,
    Word,
    Finish,
}
impl Streak {
    /// Old profiles stored just a date. Give them the latest possible time
    /// on that date once, without ever moving an existing timestamp forward.
    pub fn migrate(&mut self, now: i64, end_of_day: impl FnOnce(i32) -> i64) -> bool {
        let Some(last) = self.last else { return false };
        if self.last_at.is_some() || self.days == 0 {
            return false;
        }
        self.last_at = Some(end_of_day(last).min(now));
        self.calendar.entry(last).or_insert(false);
        true
    }
    pub fn flame(&self, now: i64) -> Flame {
        let Some(last) = self.last_at else {
            return Flame::Inactive;
        };
        let age = now.saturating_sub(last);
        if self.days == 0 || age >= EXPIRED {
            Flame::Inactive
        } else if age >= ACTIVE {
            Flame::Frozen {
                remaining: EXPIRED - age,
            }
        } else {
            Flame::Burning
        }
    }
    pub fn earned(&self, day: i32) -> bool {
        self.last == Some(day)
    }
    pub fn credited(&self, day: i32) -> Option<bool> {
        self.calendar.get(&day).copied()
    }
    pub fn update(&mut self, day: i32, now: i64, event: Credit) -> bool {
        let phase = self.flame(now);
        let mut changed = false;
        if phase == Flame::Inactive && self.last.is_some() {
            self.last = None;
            self.last_at = None;
            self.days = 0;
            changed = true;
        }
        if self.last_at.is_some_and(|last| now < last) {
            return changed;
        }
        if self.practice_day != Some(day) && (self.words != 0 || event == Credit::Word) {
            self.practice_day = Some(day);
            self.words = 0;
            changed = true;
        }
        if event == Credit::Tick {
            return changed;
        }
        if event == Credit::Word {
            self.words = self.words % 20 + 1;
            if self.words < 20 {
                return true;
            }
        }
        // Later qualifying sessions restart the clock without adding a
        // second calendar credit or overwriting a rescued day's marker.
        if self.last.is_none_or(|last| day > last) {
            self.calendar
                .insert(day, matches!(phase, Flame::Frozen { .. }));
            self.days = self.days.saturating_add(1);
            self.last = Some(day);
        }
        self.last_at = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Credit::*;
    use Flame::*;
    const MONDAY: i64 = 18 * 3600;
    #[test]
    fn exact_boundaries_and_offline_expiry() {
        let mut s = Streak::default();
        assert_eq!(s.flame(MONDAY), Inactive);
        s.update(0, MONDAY, Finish);
        assert_eq!(s.flame(MONDAY + 86399), Burning);
        assert_eq!(s.flame(MONDAY + 86400), Frozen { remaining: 43200 });
        assert_eq!(s.flame(MONDAY + 86401), Frozen { remaining: 43199 });
        assert_eq!(s.flame(MONDAY + 129599), Frozen { remaining: 1 });
        assert_eq!(s.flame(MONDAY + 129600), Inactive);
        let mut rescued = s.clone();
        rescued.update(2, MONDAY + 129599, Finish);
        assert_eq!(rescued.days, 2);
        assert_eq!(rescued.credited(2), Some(true));
        assert_eq!(rescued.flame(MONDAY + 129600), Burning);
        let mut late = s.clone();
        late.update(2, MONDAY + 129600, Finish);
        assert_eq!(late.days, 1);
        assert_eq!(late.credited(2), Some(false));
        s.update(2, MONDAY + 129600, Tick);
        assert_eq!(s.days, 0);
        assert_eq!(s.credited(0), Some(false));
    }
    #[test]
    fn later_same_day_round_extends_clock_only() {
        let mut s = Streak::default();
        s.update(0, MONDAY, Finish);
        s.update(0, MONDAY + 3600, Finish);
        assert_eq!(s.days, 1);
        assert_eq!(s.flame(MONDAY + ACTIVE), Burning);
        s.update(1, MONDAY + ACTIVE + 3600, Finish);
        s.update(1, MONDAY + ACTIVE + 3700, Finish);
        assert_eq!(s.days, 2);
        assert_eq!(s.credited(1), Some(true));
    }
    #[test]
    fn each_twenty_words_renews_and_partial_work_does_not() {
        let mut s = Streak::default();
        for n in 1..=40 {
            s.update(0, n, Word);
            assert_eq!(s.days, u32::from(n >= 20));
        }
        for n in 1..20 {
            s.update(1, ACTIVE + 40 + n, Word);
        }
        assert_eq!(s.flame(ACTIVE + 60), Frozen { remaining: 43180 });
        s.update(1, ACTIVE + 60, Word);
        assert_eq!(s.days, 2);
        assert_eq!(s.credited(1), Some(true));
        assert_eq!(s.flame(ACTIVE + 60), Burning);
    }
    #[test]
    fn words_do_not_carry_to_tomorrow() {
        let mut s = Streak::default();
        for _ in 0..19 {
            s.update(1, 172799, Word);
        }
        s.update(2, 172800, Word);
        assert_eq!((s.words, s.days), (1, 0));
    }
}
