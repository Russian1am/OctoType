use super::*;
use streak::{Credit, Flame, Streak};
mod calendar;
struct Badge {
    timer: glib::WeakRef<gtk::Label>,
    value: glib::WeakRef<gtk::Label>,
    fire: glib::WeakRef<gtk::DrawingArea>,
}
pub(super) struct Days {
    pub state: RefCell<Streak>,
    calendar: RefCell<std::rc::Weak<calendar::Calendar>>,
    zone: RefCell<glib::TimeZone>,
    pub dirty: Cell<bool>,
    badges: RefCell<Vec<Badge>>,
    displayed: Cell<Option<(Flame, u32, u8, bool)>>,
}
impl Days {
    pub fn new(mut state: Streak) -> Self {
        let zone = glib::TimeZone::local();
        let migrated = state.migrate(now(), |day| {
            let midnight = (i64::from(day) + 1) * 86400;
            let (interval, local) = zone.adjust_time(glib::TimeType::Standard, midnight);
            local - i64::from(zone.offset(interval)) - 1
        });
        Self {
            state: RefCell::new(state),
            calendar: RefCell::default(),
            zone: RefCell::new(zone),
            dirty: Cell::new(migrated),
            badges: RefCell::default(),
            displayed: Cell::new(None),
        }
    }

    fn record(&self, day: i32, time: i64, event: Credit) -> bool {
        let mut state = self.state.borrow_mut();
        let before = state.days;
        if state.update(day, time, event) {
            self.dirty.set(true);
        }
        before != state.days || (event == Credit::Word && state.words == 20)
    }

    // The timer refreshes the cached zone and renders badges. Use the actual
    // instant of the last character, including across midnight and DST changes.
    pub fn practice_word(&self) -> bool {
        let time = now();
        let zone = self.zone.borrow();
        let interval = zone.find_interval(glib::TimeType::Universal, time);
        let local = time + i64::from(zone.offset(interval));
        self.record(local.div_euclid(86400) as i32, time, Credit::Word)
    }
}
fn local_day(d: &glib::DateTime) -> i32 {
    (d.to_unix() + d.utc_offset().as_seconds()).div_euclid(86400) as i32
}
impl Practice {
    pub fn badge(&self) -> Panel {
        let row = Panel::new(Horizontal, 4);
        row.set_valign(gtk::Align::Center);
        row.add_css_class("dayBadge");
        let timer = label("", "dayTime");
        let value = label("", "dayValue");
        let fire = gtk::DrawingArea::new();
        fire.set_size_request(24, 26);
        fire.set_draw_func(|w, cr, _, _| {
            let col = w.style_context().color();
            cr.set_source_rgb(col.red().into(), col.green().into(), col.blue().into());
            cr.move_to(10., 1.);
            cr.curve_to(13., 6., 20., 10., 18., 17.);
            cr.curve_to(17., 21., 13., 23., 11., 23.);
            cr.curve_to(15., 19., 13., 16., 10., 13.);
            cr.curve_to(10., 16., 5., 18., 9., 23.);
            cr.curve_to(1., 22., -1., 13., 5., 8.);
            cr.line_to(6., 12.);
            cr.curve_to(9., 10., 11., 6., 10., 1.);
            let _ = cr.fill();
            if w.has_css_class("ice") {
                // A six-armed snowflake stays legible without an emoji font.
                cr.translate(16., 17.);
                cr.arc(0., 0., 8., 0., std::f64::consts::TAU);
                cr.set_source_rgb(0.06, 0.42, 0.77);
                let _ = cr.fill();
                cr.set_source_rgb(0.88, 0.98, 1.);
                cr.set_line_width(1.3);
                cr.set_line_cap(gtk::cairo::LineCap::Round);
                for _ in 0..6 {
                    cr.move_to(0., 0.);
                    cr.line_to(0., 6.);
                    cr.move_to(-1.6, 4.6);
                    cr.line_to(0., 3.2);
                    cr.line_to(1.6, 4.6);
                    cr.rotate(std::f64::consts::PI / 3.);
                }
                let _ = cr.stroke();
            }
        });
        row.append(&timer);
        row.append(&fire);
        row.append(&value);
        self.days.badges.borrow_mut().push(Badge {
            timer: timer.downgrade(),
            value: value.downgrade(),
            fire: fire.downgrade(),
        });
        self.days.displayed.set(None);
        self.update_days(Credit::Tick);
        row
    }
    pub fn update_days(&self, event: Credit) {
        let time = glib::DateTime::now_local().unwrap();
        self.days.zone.replace(time.timezone());
        let day = local_day(&time);
        self.days.record(day, time.to_unix(), event);
        let state = self.days.state.borrow();
        let flame = state.flame(time.to_unix());
        if let Some(calendar) = self.days.calendar.borrow().upgrade() {
            calendar.refresh(&state, &time);
        }
        // A frozen flame carries its remaining seconds. Never skip a tick
        // of the countdown or the local-day update above.
        let shown = Some((flame, state.days, state.words, state.earned(day)));
        if self.days.displayed.replace(shown) == shown {
            return;
        }
        let frozen = matches!(flame, Flame::Frozen { .. });
        let (text, hint) = match flame {
            Flame::Frozen { remaining } => (
                format!(
                    "{:02}:{:02}:{:02}",
                    remaining / 3600,
                    remaining / 60 % 60,
                    remaining % 60
                ),
                format!(
                    "Frozen streak · Finish a round or type 20 words before the timer ends ({}/20)",
                    state.words
                ),
            ),
            Flame::Burning if state.earned(day) => {
                (String::new(), "Day streak · Today's goal reached".into())
            }
            Flame::Burning | Flame::Inactive => (
                String::new(),
                format!(
                    "Day streak · Finish a round or type 20 words in Free Practice ({}/20)",
                    state.words
                ),
            ),
        };
        self.days.badges.borrow_mut().retain(|badge| {
            let (Some(t), Some(v), Some(fire)) = (
                badge.timer.upgrade(),
                badge.value.upgrade(),
                badge.fire.upgrade(),
            ) else {
                return false;
            };
            let Some(row) = v.parent() else { return false };
            t.set_visible(frozen);
            if fire.has_css_class("ice") != frozen {
                if frozen {
                    fire.add_css_class("ice");
                } else {
                    fire.remove_css_class("ice");
                }
                fire.queue_draw();
            }
            set_changed(&t, &text);
            set_changed(&v, &state.days.to_string());
            if row.tooltip_text().as_deref() != Some(&hint) {
                row.set_tooltip_text(Some(&hint));
            }
            for (class, on) in [("frozen", frozen), ("burning", flame == Flame::Burning)] {
                if on {
                    row.add_css_class(class)
                } else {
                    row.remove_css_class(class)
                }
            }
            true
        });
    }
    pub fn flush_days(&self) {
        if self.days.dirty.get()
            && self
                .worker
                .borrow()
                .as_ref()
                .is_some_and(|w| w.save_streak(self.days.state.borrow().clone()))
        {
            self.days.dirty.set(false);
        }
    }
}
