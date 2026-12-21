//! Month navigation uses local calendar dates represented as UTC midnights.
//! This avoids losing or repeating a date at a daylight saving transition.
use super::*;

pub(super) struct Calendar {
    offset: Cell<i32>,
    shown: Cell<Option<(i32, i32, bool, bool)>>,
    month: gtk::Label,
    count: gtk::Label,
    next: glib::WeakRef<gtk::Button>,
    grid: gtk::Grid,
}

fn month_start(day: i32, offset: i32) -> glib::DateTime {
    let date = glib::DateTime::from_unix_utc(i64::from(day) * 86400).unwrap();
    glib::DateTime::from_utc(date.year(), date.month(), 1, 0, 0, 0.)
        .unwrap()
        .add_months(offset)
        .unwrap()
}

impl Calendar {
    pub(super) fn refresh(&self, state: &Streak, time: &glib::DateTime) {
        let today = local_day(time);
        let frozen = matches!(state.flame(time.to_unix()), Flame::Frozen { .. });
        let offset = self.offset.get();
        let key = Some((today, offset, state.earned(today), frozen));
        if self.shown.replace(key) == key {
            return;
        }
        let start = month_start(today, offset);
        let first = local_day(&start);
        let end = local_day(&start.add_months(1).unwrap());
        let weekday = start.day_of_week() - 1;
        self.month.set_text(&start.format("%B %Y").unwrap());
        if let Some(next) = self.next.upgrade() {
            next.set_sensitive(offset < 0);
        }
        while let Some(child) = self.grid.first_child() {
            self.grid.remove(&child);
        }
        for (i, title) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
            .iter()
            .enumerate()
        {
            self.grid.attach(&label(title, "dim"), i as i32, 0, 1, 1);
        }
        let mut count = 0;
        for day in first..end {
            let i = day - first;
            let number = label(&(i + 1).to_string(), "dateCell");
            let status = match state.credited(day) {
                Some(saved) => {
                    count += 1;
                    number.add_css_class("goalMet");
                    if saved {
                        number.add_css_class("rescued");
                        "Streak saved during freeze"
                    } else {
                        "Daily goal reached"
                    }
                }
                None if day == today && frozen => {
                    number.add_css_class("onIce");
                    "Frozen · Reach today's goal before the countdown ends"
                }
                None if day == today => "Today's goal pending",
                None if day > today => {
                    number.add_css_class("future");
                    "Upcoming"
                }
                None => "No recorded goal",
            };
            if day == today {
                number.add_css_class("today");
            }
            number.set_tooltip_text(Some(&format!(
                "{} · {status}",
                start.add_days(i).unwrap().format("%x").unwrap()
            )));
            self.grid
                .attach(&number, (weekday + i) % 7, 1 + (weekday + i) / 7, 1, 1);
        }
        self.count.set_text(&format!(
            "{count} {} this month",
            if count == 1 { "day" } else { "days" }
        ));
    }
}

impl Practice {
    pub(crate) fn streak_calendar(self: &Rc<Self>, body: &Panel) {
        let card = Panel::new(Vertical, 8);
        card.add_css_class("card");
        let heading = Panel::new(Horizontal, 8);
        let title = label("Day Streak", "section");
        title.set_xalign(0.);
        title.set_hexpand(true);
        heading.append(&title);
        heading.append(&self.badge());
        card.append(&heading);
        let nav = Panel::new(Horizontal, 8);
        let month = label("", "monthName");
        month.set_hexpand(true);
        let prev = toolbar::icon("go-previous-symbolic", "Previous month");
        let next = toolbar::icon("go-next-symbolic", "Next month");
        let today = button("Today");
        today.add_css_class("tool");
        nav.append(&prev);
        nav.append(&month);
        nav.append(&next);
        card.append(&nav);
        let grid = gtk::Grid::builder()
            .column_homogeneous(true)
            .column_spacing(5)
            .row_spacing(4)
            .build();
        card.append(&grid);
        let footer = Panel::new(Horizontal, 8);
        let count = label("", "dim");
        count.set_hexpand(true);
        count.set_xalign(0.);
        footer.append(&count);
        footer.append(&today);
        card.append(&footer);
        let legend = Panel::new(Horizontal, 14);
        legend.set_halign(gtk::Align::Center);
        legend.append(&label("●  Goal reached", "tag"));
        legend.append(&label("●  Streak saved", "savedKey"));
        legend.append(&label("◎  Today", "dim"));
        card.append(&legend);
        let calendar = Rc::new(Calendar {
            offset: Cell::new(0),
            shown: Cell::new(None),
            month,
            count,
            grid,
            next: next.downgrade(),
        });
        self.days.calendar.replace(Rc::downgrade(&calendar));
        for (b, delta) in [(prev, -1), (next, 1), (today, 0)] {
            let p = Rc::downgrade(self);
            let calendar = calendar.clone();
            b.connect_clicked(move |_| {
                if let Some(p) = p.upgrade() {
                    let offset = if delta == 0 {
                        0
                    } else {
                        (calendar.offset.get() + delta).clamp(-1200, 0)
                    };
                    calendar.offset.set(offset);
                    calendar.refresh(
                        &p.days.state.borrow(),
                        &glib::DateTime::now_local().unwrap(),
                    );
                }
            });
        }
        calendar.refresh(
            &self.days.state.borrow(),
            &glib::DateTime::now_local().unwrap(),
        );
        body.append(&card);
    }
}

#[test]
fn month_grid_handles_leap_days_and_new_year() {
    let day = local_day(&glib::DateTime::from_utc(2024, 1, 31, 0, 0, 0.).unwrap());
    assert_eq!(month_start(day, 0).day_of_week(), 1);
    let february = month_start(day, 1);
    assert_eq!(february.day_of_month(), 1);
    assert_eq!(local_day(&month_start(day, 2)) - local_day(&february), 29);
    let december = month_start(day, -1);
    assert_eq!((december.year(), december.month()), (2023, 12));
}
