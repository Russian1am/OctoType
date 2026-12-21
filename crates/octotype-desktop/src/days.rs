use super::*;
use streak::{Credit, Streak};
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
}
impl Days {
    pub fn new(state: Streak) -> Self {
        Self {
            state: RefCell::new(state),
            calendar: RefCell::default(),
            zone: RefCell::new(glib::TimeZone::local()),
            dirty: Cell::new(false),
            badges: RefCell::default(),
        }
    }

    fn record(&self, day: i32, noon_passed: bool, event: Credit) -> bool {
        let mut state = self.state.borrow_mut();
        let before = state.days;
        if state.update(day, noon_passed, event) {
            self.dirty.set(true);
        }
        before != state.days
    }

    // The timer refreshes the cached zone and renders badges. Use the actual
    // instant of the last character, including across midnight and DST changes.
    pub fn practice_word(&self) -> bool {
        let time = now();
        let zone = self.zone.borrow();
        let interval = zone.find_interval(glib::TimeType::Universal, time);
        let local = time + i64::from(zone.offset(interval));
        self.record(
            local.div_euclid(86400) as i32,
            local.rem_euclid(86400) >= 43200,
            Credit::Word,
        )
    }
}
fn local_day(d: &glib::DateTime) -> i32 {
    (d.to_unix() + d.utc_offset().as_seconds()).div_euclid(86400) as i32
}
fn remaining(time: &glib::DateTime, deadline: i32) -> i64 {
    // Construct local noon on the deadline itself so DST changes are counted.
    let date = time.add_days(deadline - local_day(time)).unwrap();
    let noon =
        glib::DateTime::from_local(date.year(), date.month(), date.day_of_month(), 12, 0, 0.)
            .unwrap();
    (noon.to_unix() - time.to_unix()).max(0)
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
        self.update_days(Credit::Tick);
        row
    }
    pub fn update_days(&self, event: Credit) {
        let time = glib::DateTime::now_local().unwrap();
        self.days.zone.replace(time.timezone());
        let day = local_day(&time);
        self.days.record(day, time.hour() >= 12, event);
        let state = self.days.state.borrow();
        let frozen = state.frozen(day);
        let deadline = state.deadline(day);
        let text = if let Some(end) = deadline {
            let left = remaining(&time, end);
            format!(
                "{:02}:{:02}:{:02}",
                left / 3600,
                left % 3600 / 60,
                left % 60
            )
        } else {
            String::new()
        };
        let hint = if frozen {
            "Frozen streak · Finish a round or type 20 words before noon".into()
        } else if state.earned(day) {
            "Day streak · Today's goal reached".into()
        } else if deadline.is_some() {
            format!(
                "Time until reset · Finish a round or type 20 words ({}/20) · Final 12 hours frozen",
                state.words
            )
        } else {
            format!(
                "Day streak · Finish a round or type 20 words in Free Practice ({}/20)",
                state.words
            )
        };
        if let Some(calendar) = self.days.calendar.borrow().upgrade() {
            calendar.refresh(&state, day);
        }
        self.days.badges.borrow_mut().retain(|badge| {
            let (Some(t), Some(v), Some(fire)) = (
                badge.timer.upgrade(),
                badge.value.upgrade(),
                badge.fire.upgrade(),
            ) else {
                return false;
            };
            let Some(row) = v.parent() else { return false };
            t.set_visible(deadline.is_some());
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
            for (class, on) in [
                ("frozen", frozen),
                ("pending", deadline.is_some() && !frozen),
                ("earned", state.earned(day)),
            ] {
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
