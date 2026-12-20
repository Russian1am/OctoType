use super::*;

pub(super) fn left(text: &str, class: &str) -> gtk::Label {
    let l = label(text, class);
    l.set_xalign(0.);
    l.set_hexpand(true);
    l.set_wrap(true);
    l.set_max_width_chars(1);
    l
}
fn grid(width: i32, columns: u32) -> gtk::FlowBox {
    let g = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .max_children_per_line(columns)
        .min_children_per_line(1)
        .homogeneous(true)
        .column_spacing(10)
        .row_spacing(10)
        .build();
    g.set_width_request(width);
    g
}
fn meter(n: usize, total: usize) -> gtk::ProgressBar {
    let b = gtk::ProgressBar::new();
    b.set_fraction(n as f64 / total as f64);
    b
}
fn card(
    title: &str,
    number: usize,
    complete: bool,
    current: bool,
    width: i32,
) -> (gtk::Button, Panel) {
    let b = button("");
    b.add_css_class("courseCard");
    b.set_width_request(width);
    if current {
        b.add_css_class("selected")
    }
    let v = Panel::new(Vertical, 10);
    let line = Panel::new(Horizontal, 12);
    let index = label(
        &if complete {
            "✓".to_owned()
        } else {
            format!("{number:02}")
        },
        "courseIndex",
    );
    index.set_valign(Align::Center);
    if complete {
        index.add_css_class("done")
    }
    line.set_vexpand(true);
    line.append(&index);
    line.append(&left(title, "courseName"));
    v.append(&line);
    b.set_child(Some(&v));
    (b, v)
}
impl Hero {
    pub(super) fn frame(self: &Rc<Self>, languages: bool) -> Panel {
        self.action.take();
        self.drill.take();
        let body = Panel::new(Vertical, 16);
        body.add_css_class("course");
        let row = Panel::new(Horizontal, 12);
        let back = toolbar::icon("go-previous-symbolic", self.t("Назад · Esc", "Back · Esc"));
        self.connect(&back, |h| h.back());
        row.append(&back);
        let logo = gtk::Image::from_icon_name("io.github.Russian1am.OctoType");
        logo.set_pixel_size(32);
        if let Some(p) = self.owner.upgrade() {
            row.append(&p.badge());
        }
        row.append(&logo);
        let title = left("Zero-to-Hero", "headline");
        row.append(&title);
        if languages {
            let langs = Panel::new(Horizontal, 3);
            langs.add_css_class("segments");
            for (ru, name) in [(true, "Русский"), (false, "English")] {
                let b = button(name);
                b.add_css_class("tool");
                if self.ru.get() == ru {
                    b.add_css_class("selected")
                }
                self.connect(&b, move |h| {
                    if h.ru.replace(ru) != ru {
                        h.home()
                    }
                });
                langs.append(&b);
            }
            row.append(&langs);
        } else {
            row.append(&label(&self.book().keyboard.layout, "dim"));
        }
        body.append(&row);
        body.append(&gtk::Separator::new(Horizontal));
        body
    }
    pub(super) fn home(self: &Rc<Self>) {
        let page = self.frame(true);
        let c = self.book();
        let total = c.lessons().count();
        let next = self.progress(|s| s.next(c));
        let done = self.progress(|s| c.lessons().filter(|(_, l)| s.passed(l)).count());
        let banner = Panel::new(Horizontal, 16);
        let column = Panel::new(Vertical, 5);
        column.append(&left(
            self.t("Слепая печать", "Touch typing"),
            "courseTitle",
        ));
        column.append(&left(
            &format!(
                "{}  {done} / {total}     ·     {}",
                self.t("Выполнено", "Lessons completed"),
                c.keyboard.layout
            ),
            "dim",
        ));
        banner.append(&column);
        if let Some(loc) = next {
            let b = self.primary(
                if done == 0 && !self.progress(|s| s.in_progress(c.lesson(loc))) {
                    self.t("Начать", "Start")
                } else {
                    self.t("Продолжить", "Continue")
                },
                move |h| h.continue_course(loc),
            );
            banner.append(&b);
        } else {
            banner.append(&label(self.t("Курс пройден", "Course complete"), "section"));
        }
        page.append(&banner);
        page.append(&meter(done, total));
        let grid = grid(250, 3);
        for (i, l) in c.levels.iter().enumerate() {
            let n = self.progress(|p| l.lessons.iter().filter(|x| p.passed(x)).count());
            let total = l.lessons.len();
            let (b, v) = card(
                &l.title,
                i + 1,
                n == total,
                next.is_some_and(|x| x.0 == i),
                258,
            );
            let line = Panel::new(Horizontal, 6);
            line.append(&left(
                &format!("{}  {n}/{total}", self.t("Уроки", "Lessons")),
                "dim",
            ));
            line.append(&label(
                &format!(
                    "{}%  ·  {}",
                    l.min_accuracy_pct,
                    l.reference_wpm
                        .map_or_else(|| self.t("Старт", "Basics").into(), |n| format!("{n} WPM"))
                ),
                "dim",
            ));
            v.append(&line);
            v.append(&meter(n, total));
            self.connect(&b, move |h| h.level(i));
            grid.insert(&b, -1);
        }
        page.append(&grid);
        let foot = Panel::new(Horizontal, 10);
        let guide = button(self.t("Как заниматься", "Study guide"));
        self.connect(&guide, |h| h.guide());
        foot.append(&guide);
        let spring = Panel::new(Horizontal, 0);
        spring.set_hexpand(true);
        foot.append(&spring);
        for (name, t) in [
            (
                self.t("Повторение", "Review"),
                self.progress(|s| s.due(c, today())),
            ),
            (
                self.t("Слабые пары", "Weak patterns"),
                self.progress(|s| s.weak(c)),
            ),
        ] {
            if let Some(task) = t {
                let b = button(name);
                self.connect(&b, move |h| h.start(task));
                foot.append(&b);
            }
        }
        page.append(&foot);
        self.show(Page::Home, &page);
    }
    fn guide(self: &Rc<Self>) {
        let page = self.frame(false);
        let c = self.book();
        let s = &c.training.session;
        let k = &c.keyboard;
        for (title, paragraph) in [
            (
                format!("{}    {}    {}", k.layout, k.home_left, k.home_right),
                &c.training.start,
            ),
            (
                self.t(
                    &format!(
                        "{} минут   ·   {} дней в неделю",
                        s.minutes, s.days_per_week
                    ),
                    &format!(
                        "{} minutes   ·   {} days a week",
                        s.minutes, s.days_per_week
                    ),
                )
                .to_owned(),
                &s.instructions,
            ),
            (
                self.t("Итоговая проверка", "Final assessment").into(),
                &c.training.progression.exam.instructions,
            ),
        ] {
            page.append(&left(&title, "headline"));
            page.append(&left(paragraph, "courseCopy"));
        }
        page.append(&self.primary(self.t("К уровням", "All levels"), |h| h.home()));
        self.show(Page::Guide, &page);
    }
    pub(super) fn continue_course(self: &Rc<Self>, loc: Location) {
        let c = self.book();
        // Always show the instructions before starting a new level.
        let resume = self.progress(|s| s.in_progress(c.lesson(loc)));
        if !resume && loc.1 == 0 || self.blocked(loc).is_some() {
            self.level(loc.0);
            return;
        }
        let t = self.progress(|s| s.task(c, loc, glib::random_int() as usize));
        if resume {
            self.start(t);
        } else {
            self.confirm_lesson(t);
        }
    }
    pub(super) fn level(self: &Rc<Self>, i: usize) {
        let c = self.book();
        let page = self.frame(false);
        let l = &c.levels[i];
        let next = self.progress(|s| s.next(c));
        let exam = l.lessons[0].exercises[0].role == Role::Exam;
        let title = Panel::new(Horizontal, 8);
        title.append(&left(&format!("{:02}   {}", i + 1, l.title), "courseTitle"));
        let mut goal = format!("{}% {}", l.min_accuracy_pct, self.t("точности", "accuracy"));
        if let Some(wpm) = l.reference_wpm {
            goal += &format!("   ·   {}{wpm} WPM", if exam { "" } else { "≈ " });
        }
        title.append(&label(&goal, "tag"));
        page.append(&title);
        page.append(&left(
            if exam {
                &c.training.progression.exam.instructions
            } else {
                &l.instruction
            },
            "courseCopy",
        ));
        let grid = grid(290, 2);
        for (j, lesson) in l.lessons.iter().enumerate() {
            let loc = (i, j);
            let done = self.progress(|p| p.passed(lesson));
            let current = next == Some(loc);
            let (b, v) = card(&lesson.title, j + 1, done, current, 310);
            let status = if done {
                self.t("Выполнен", "Completed")
            } else {
                self.t("Не выполнен", "Not completed")
            };
            let t = self.progress(|s| s.task(c, loc, glib::random_int() as usize));
            let blocked = self.blocked(loc);
            let detail = if exam {
                let streak = self.progress(|s| s.exam.streak);
                format!(
                    "{}  {streak}/{}",
                    self.t("Серия", "Streak"),
                    c.training.progression.exam.forms_required
                )
            } else if current || self.progress(|s| s.in_progress(lesson)) {
                format!(
                    "{}  {}/{}",
                    self.t("Задание", "Exercise"),
                    t.index + 1,
                    lesson.exercises.len()
                )
            } else {
                format!(
                    "{}  {}",
                    self.t("Заданий", "Exercises"),
                    lesson.exercises.len()
                )
            };
            let row = Panel::new(Horizontal, 6);
            row.append(&left(status, if done { "tag" } else { "dim" }));
            row.append(&label(&detail, "dim"));
            v.append(&row);
            if let Some(reason) = blocked {
                b.set_sensitive(false);
                b.set_tooltip_text(Some(reason));
                if current || done {
                    v.append(&left(reason, "tag"))
                }
            } else {
                self.connect(&b, move |h| h.confirm_lesson(t));
                if current {
                    self.action.replace(Some(b.clone()));
                }
            }
            grid.insert(&b, -1);
        }
        page.append(&grid);
        self.show(Page::Level(i), &page);
    }
    fn confirm_lesson(self: &Rc<Self>, t: Task) {
        let page = self.frame(false);
        let panel = Panel::new(Vertical, 18);
        panel.set_valign(Align::Center);
        panel.set_vexpand(true);
        let title = self.t("Перейти к этому уроку?", "Open this lesson?");
        panel.append(&label(title, "courseTitle"));
        let lesson = self.book().lesson(t.loc);
        let name = label(
            &format!(
                "{:02}.{:02}   ·   {}",
                t.loc.0 + 1,
                t.loc.1 + 1,
                lesson.title
            ),
            "section",
        );
        name.set_wrap(true);
        panel.append(&name);
        let message = if t.purpose == Purpose::Exam {
            self.t(
                "Первая напечатанная буква начнёт попытку на сегодня.",
                "Your first typed character starts today's attempt.",
            )
        } else {
            self.t(
                "Прогресс остальных уроков сохранится.",
                "Your progress in other lessons will be kept.",
            )
        };
        let caption = label(message, "dim");
        caption.set_wrap(true);
        panel.append(&caption);
        let actions = Panel::new(Horizontal, 12);
        actions.set_halign(Align::Center);
        let cancel = button(self.t("Отмена", "Cancel"));
        self.connect(&cancel, |h| h.back());
        actions.append(&cancel);
        actions.append(&self.primary(self.t("Перейти", "Open lesson"), move |h| h.start(t)));
        panel.append(&actions);
        page.append(&panel);
        self.show(Page::Summary(t.loc), &page);
    }
    pub(super) fn blocked(&self, loc: Location) -> Option<&'static str> {
        let c = self.book();
        let l = c.lesson(loc);
        if self.failures.borrow().get(&l.id).copied().unwrap_or(0) >= 2 {
            return Some(self.t("Продолжите в следующем занятии", "Try again next session"));
        }
        if l.exercises[0].role == Role::Exam
            && self.progress(|s| s.exam.day.is_some_and(|d| d >= today()))
        {
            return Some(self.t(
                "Сегодня попытка уже была. Возвращайтесь завтра.",
                "Today's attempt is over. Come back tomorrow.",
            ));
        }
        None
    }
}
