//! Update the status bar and keyboard after a coalesced input burst.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Value {
    Empty,
    Speed(f64),
    Percent(f64),
    Consistency(f32),
    Time(u64),
}

impl Practice {
    pub(super) fn refresh(&self) {
        let session = self.area.imp().session.borrow();
        let s = session.as_ref().unwrap();
        let m = s.m;
        let c = &*self.config.borrow();
        let mode = MODES[self.rules.get().mode];
        let complete = s.complete();
        let position = s.cursor();
        let visible = m.attempts > 0 || mode == Mode::Exam && self.flow.exam.get() == Exam::Running;
        let meters = c.metrics
            && (!self.zen.get() || c.zen_metrics)
            && mode != Mode::Benchmark
            && !self.summary.is_visible();
        if self.showing_metrics.replace(Some(visible)) != Some(visible) {
            let opacity = if visible { 1. } else { 0. };
            if meters && let Some(panel) = self.numbers[0].parent() {
                panel.set_opacity(opacity)
            }
            self.count.set_opacity(opacity);
            self.bar.set_opacity(opacity);
        }
        if self.zen.get() {
            if meters {
                self.refresh_meters(m, mode, complete);
            }
            return;
        }
        if let Some(keyboard) = &*self.keyboard.borrow() {
            let next = s.target.get(position).copied();
            keyboard.light(self.lit.replace(next), next);
        }
        let fraction = if mode == Mode::Practice {
            0.
        } else if self.timed() {
            (m.elapsed as f64 / 1e6 / self.rules.get().seconds as f64).min(1.)
        } else {
            position as f64 / s.target.len() as f64
        };
        if self.bar.fraction() != fraction {
            self.bar.set_fraction(fraction);
        }
        if mode == Mode::Practice || self.timed() {
            set_changed(&self.count, &format!("{} characters", m.retired + m.pos))
        } else {
            set_changed(&self.count, &format!("{} / {}", position, s.target.len()));
        }
        if meters {
            self.refresh_meters(m, mode, complete);
        }
        if mode == Mode::Rhythm
            && let Some(game) = self.game.borrow().as_ref()
        {
            set_changed(&self.hint, &format!("Target  {:.1} WPM", game.target));
            return;
        }
        if mode == Mode::Race {
            set_changed(
                &self.hint,
                &format!("Octopus   ·   {} WPM", self.rules.get().opponent_wpm),
            );
            return;
        }
        let msg = if m.fatigue > 0.4 {
            "Consider a short break"
        } else {
            ""
        };
        if matches!(mode, Mode::Practice | Mode::Weak) && m.attempts == 0 {
            let review = weak(&s.model);
            if !review.is_empty() {
                set_changed(&self.hint, &format!("Review   ·   {review}"));
                return;
            }
        }
        set_changed(&self.hint, msg);
    }
    fn refresh_meters(&self, m: typing::Metrics, mode: Mode, complete: bool) {
        use Value::*;
        let values = if m.attempts == 0 && mode != Mode::Exam {
            [Empty, Empty, Time(0)]
        } else {
            let sec = if self.timed() {
                u64::from(self.rules.get().seconds).saturating_sub(m.elapsed / 1000000)
            } else {
                m.elapsed / 1000000
            };
            [
                if m.elapsed < 500000
                    || mode == Mode::Accuracy && !complete
                    || mode == Mode::Speed && !m.safe()
                {
                    Empty
                } else {
                    Speed(m.net().round_ties_even())
                },
                if m.attempts == 0 {
                    Empty
                } else if mode == Mode::Race {
                    Percent(
                        self.race
                            .borrow()
                            .as_ref()
                            .map_or(0., |r| 100. * r.accuracy()),
                    )
                } else if mode == Mode::Rhythm {
                    Percent(
                        self.game
                            .borrow()
                            .as_ref()
                            .map_or(0., |g| 100. * g.accuracy()),
                    )
                } else if mode == Mode::Smooth {
                    Consistency(100. * m.consistency)
                } else {
                    Percent(100. * m.accuracy())
                },
                Time(sec),
            ]
        };
        let previous = self.displayed.replace(Some(values));
        for (i, label) in self.numbers.iter().enumerate() {
            if previous.is_some_and(|old| old[i] == values[i]) {
                continue;
            }
            match values[i] {
                Empty => label.set_text("—"),
                Speed(n) => label.set_text(&format!("{n:.0}")),
                Percent(n) => set_changed(label, &format!("{n:.1}%")),
                Consistency(n) => set_changed(label, &format!("{n:.0}%")),
                Time(sec) => label.set_text(&format!("{}:{:02}", sec / 60, sec % 60)),
            }
        }
    }
}
