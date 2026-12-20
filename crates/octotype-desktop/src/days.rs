use super::*;
use streak::{Credit, Streak};
type Badge = (glib::WeakRef<gtk::Label>, glib::WeakRef<gtk::Label>);
pub(super) struct Days {
    pub state: Cell<Streak>,
    zone: RefCell<glib::TimeZone>,
    pub dirty: Cell<bool>,
    badges: RefCell<Vec<Badge>>,
}
impl Days {
    pub fn new(state: Streak) -> Self {
        Self {
            state: Cell::new(state),
            zone: RefCell::new(glib::TimeZone::local()),
            dirty: Cell::new(false),
            badges: RefCell::default(),
        }
    }

    fn record(&self, day: i32, noon_passed: bool, event: Credit) -> bool {
        let mut state = self.state.get();
        let before = state.days;
        state.update(day, noon_passed, event);
        if self.state.replace(state) != state {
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
fn local_time(d: &glib::DateTime) -> (i32, i64) {
    let seconds = d.to_unix() + d.utc_offset().as_seconds();
    let day = seconds.div_euclid(86400) as i32;
    let remaining = if d.hour() >= 12 {
        0
    } else {
        glib::DateTime::from_local(d.year(), d.month(), d.day_of_month(), 12, 0, 0.)
            .map_or(43200 - seconds.rem_euclid(86400), |noon| {
                noon.to_unix() - d.to_unix()
            })
    };
    (day, remaining)
}
impl Practice {
    pub fn badge(&self) -> Panel {
        let row = Panel::new(Horizontal, 4);
        row.set_valign(gtk::Align::Center);
        row.add_css_class("dayBadge");
        let timer = label("", "dayTime");
        let value = label("", "dayValue");
        let fire = gtk::DrawingArea::new();
        fire.set_size_request(20, 24);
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
        });
        row.append(&timer);
        row.append(&fire);
        row.append(&value);
        self.days
            .badges
            .borrow_mut()
            .push((timer.downgrade(), value.downgrade()));
        self.update_days(Credit::Tick);
        row
    }
    pub fn update_days(&self, event: Credit) {
        let time = glib::DateTime::now_local().unwrap();
        self.days.zone.replace(time.timezone());
        let (day, left) = local_time(&time);
        self.days.record(day, left == 0, event);
        let state = self.days.state.get();
        let frozen = state.frozen(day);
        let text = if frozen {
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
        } else {
            format!(
                "Day streak · Finish a round or type 20 words in Free Practice ({}/20)",
                state.words
            )
        };
        self.days.badges.borrow_mut().retain(|(t, v)| {
            let (Some(t), Some(v)) = (t.upgrade(), v.upgrade()) else {
                return false;
            };
            let Some(row) = v.parent() else { return false };
            t.set_visible(frozen);
            set_changed(&t, &text);
            set_changed(&v, &state.days.to_string());
            if row.tooltip_text().as_deref() != Some(&hint) {
                row.set_tooltip_text(Some(&hint));
            }
            for (class, on) in [("frozen", frozen), ("earned", state.earned(day))] {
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
                .is_some_and(|w| w.save_streak(self.days.state.get()))
        {
            self.days.dirty.set(false);
        }
    }
}
