//! Calendar days, not rolling 24-hour periods. The caller supplies local time.
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq, Eq)]
pub struct Streak {
    last: Option<i32>,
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
    pub fn frozen(&self, day: i32) -> bool {
        self.last.is_some_and(|last| day == last + 2)
    }
    pub fn earned(&self, day: i32) -> bool {
        self.last == Some(day)
    }
    pub fn credited(&self, day: i32) -> Option<bool> {
        self.calendar.get(&day).copied()
    }
    /// Days until local noon when this streak expires. Include the
    /// outstanding practice day before the final 12-hour window.
    pub fn deadline(&self, today: i32) -> Option<i32> {
        let last = self.last?;
        (self.days > 0 && today > last && today <= last + 2).then_some(last + 2)
    }
    pub fn update(&mut self, day: i32, noon_passed: bool, event: Credit) -> bool {
        let mut changed = false;
        // Older profiles only know their last credited day. Never invent
        // earlier dates, since they may include skipped days.
        if self.calendar.is_empty()
            && let Some(last) = self.last
        {
            self.calendar.insert(last, false);
            changed = true;
        }
        if self.last.is_some_and(|last| day < last) || self.practice_day.is_some_and(|d| day < d) {
            return changed;
        }
        if self.practice_day != Some(day) && (self.words != 0 || event == Credit::Word) {
            self.practice_day = Some(day);
            self.words = 0;
            changed = true;
        }
        if self.last.is_some_and(|last| day > last + 2) || self.frozen(day) && noon_passed {
            self.last = None;
            self.days = 0;
            changed = true;
        }
        if self.earned(day) || event == Credit::Tick {
            return changed;
        }
        if event == Credit::Word {
            self.words += 1;
            if self.words < 20 {
                return true;
            }
        }
        self.calendar.insert(day, self.frozen(day));
        self.days = self.days.saturating_add(1);
        self.last = Some(day);
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use Credit::*;
    #[test]
    fn one_credit_per_day_and_twelve_hours_of_grace() {
        let mut s = Streak::default();
        for _ in 0..19 {
            s.update(9, true, Word);
        }
        assert_eq!(s.days, 0);
        s.update(9, true, Word);
        s.update(9, true, Finish);
        assert_eq!(s.days, 1);
        s.update(10, false, Finish);
        s.update(11, true, Tick);
        assert!(!s.frozen(11));
        s.update(12, false, Tick);
        assert!(s.frozen(12));
        s.update(12, false, Finish);
        assert_eq!(s.days, 3);
        s.update(14, true, Tick);
        assert_eq!(s.days, 0);
        s.update(14, true, Finish);
        assert_eq!(s.days, 1);
        s.update(18, false, Finish);
        assert_eq!(s.days, 1);
    }
    #[test]
    fn words_do_not_carry_to_tomorrow() {
        let mut s = Streak::default();
        for _ in 0..19 {
            s.update(1, true, Word);
        }
        s.update(2, false, Word);
        assert_eq!((s.words, s.days), (1, 0));
    }
}
