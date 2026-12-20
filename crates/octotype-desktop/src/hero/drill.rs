use super::pages::left;
use super::*;
use course::{Line, Score};

struct Keys {
    panel: Panel,
    caps: HashMap<String, gtk::Label>,
    lit: Vec<gtk::Label>,
}
impl Keys {
    fn new(h: &Hero) -> Self {
        let panel = Panel::new(Vertical, 5);
        let mut caps = HashMap::new();
        let k = &h.book().keyboard;
        let mut names = HashMap::new();
        for (ch, key) in &k.keys {
            if key.shift.is_none() {
                names.insert(key.code.clone(), ch.to_uppercase().to_string());
            }
        }
        // The course only lists keys used in exercises. Fill the unshifted
        // legends of the other US keys so the diagram still matches the PC.
        for (code, name) in [
            ("Backquote", "\u{60}"),
            ("BracketLeft", "["),
            ("BracketRight", "]"),
            ("Slash", "/"),
        ] {
            names.entry(code.into()).or_insert_with(|| name.into());
        }
        let rows = [
            "Backquote Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus",
            "KeyQ KeyW KeyE KeyR KeyT KeyY KeyU KeyI KeyO KeyP BracketLeft BracketRight",
            "KeyA KeyS KeyD KeyF KeyG KeyH KeyJ KeyK KeyL Semicolon Quote",
            "ShiftLeft KeyZ KeyX KeyC KeyV KeyB KeyN KeyM Comma Period Slash ShiftRight",
            "Space",
        ];
        for row in rows {
            let strip = Panel::new(Horizontal, 5);
            strip.set_halign(Align::Center);
            for code in row.split_whitespace() {
                let name = match code {
                    "Space" => h.t("Пробел", "Space"),
                    "ShiftLeft" | "ShiftRight" => "Shift",
                    _ => names.get(code).map_or("·", String::as_str),
                };
                let cap = label(name, "key");
                cap.add_css_class("courseKey");
                if code == "Space" {
                    cap.set_width_request(215)
                }
                if code.starts_with("Shift") {
                    cap.set_width_request(62)
                }
                if matches!(code, "KeyF" | "KeyJ") {
                    cap.add_css_class("anchor")
                }
                strip.append(&cap);
                caps.insert(code.to_string(), cap);
            }
            panel.append(&strip);
        }
        Self {
            panel,
            caps,
            lit: vec![],
        }
    }
    fn light(&mut self, code: &str) {
        if let Some(cap) = self.caps.get(code) {
            cap.add_css_class("active");
            self.lit.push(cap.clone());
        }
    }
    fn update(&mut self, h: &Hero, ch: char, fingers: bool) -> String {
        for cap in self.lit.drain(..) {
            cap.remove_css_class("active")
        }
        let key = &h.book().keyboard.keys[&ch];
        self.light(&key.code);
        let mut text = if ch == ' ' {
            h.t("Пробел", "Space").to_string()
        } else {
            ch.to_string()
        };
        if let Some(shift) = &key.shift {
            self.light(shift);
            let name = if shift == "ShiftLeft" {
                h.t("Левый Shift", "Left Shift")
            } else {
                h.t("Правый Shift", "Right Shift")
            };
            text = format!("{name}  +  {text}");
        }
        if fingers {
            let finger = match key.finger.as_str() {
                "left_little" => h.t("левый мизинец", "left little finger"),
                "left_ring" => h.t("левый безымянный", "left ring finger"),
                "left_middle" => h.t("левый средний", "left middle finger"),
                "left_index" => h.t("левый указательный", "left index finger"),
                "right_little" => h.t("правый мизинец", "right little finger"),
                "right_ring" => h.t("правый безымянный", "right ring finger"),
                "right_middle" => h.t("правый средний", "right middle finger"),
                "right_index" => h.t("правый указательный", "right index finger"),
                _ => h.t("большой палец", "either thumb"),
            };
            text += &format!("   ·   {finger}");
        }
        text
    }
}
pub(super) struct Drill {
    task: Task,
    line: Line,
    prior: Option<usize>,
    text: gtk::Label,
    offsets: Vec<u32>,
    bar: gtk::ProgressBar,
    status: gtk::Label,
    hint: gtk::Label,
    keys: Option<Keys>,
    reveal: gtk::Revealer,
    colors: Vec<gdk::RGBA>,
    hint_button: gtk::Button,
}
impl Drill {
    pub fn interrupt(&mut self, h: &Hero) {
        if self.line.started() {
            self.line = Line::new(&self.task.exercise(h.book()).text);
            self.update(h);
            self.status.set_text(h.t(
                "Фокус потерян. Начните строку заново.",
                "Focus lost. Start the text again.",
            ));
        }
    }
    pub fn toggle(&mut self, h: &Hero) {
        if self.task.exercise(h.book()).role != Role::Practice {
            return;
        }
        self.reveal.set_reveal_child(!self.reveal.reveals_child());
        self.hint_button.set_label(if self.reveal.reveals_child() {
            h.t("Скрыть   F1", "Hide   F1")
        } else {
            h.t("Подсказка   F1", "Hint   F1")
        });
        self.update(h);
    }
    fn update(&mut self, h: &Hero) {
        let Some(ch) = self.line.current() else {
            return;
        };
        let n = self.line.score.accepted as usize;
        // Pango takes UTF-8 byte ranges. Keep the text and word wrapping
        // stable when moving past a space or a Cyrillic character.
        let start = self.offsets[n];
        let end = start + ch.len_utf8() as u32;
        let attrs = gtk::pango::AttrList::new();
        let paint = |a, b, index: usize, background| {
            let c = self.colors[index];
            let rgb = |v: f32| (v * 65535.) as u16;
            let make = if background {
                gtk::pango::AttrColor::new_background
            } else {
                gtk::pango::AttrColor::new_foreground
            };
            let mut attr = make(rgb(c.red()), rgb(c.green()), rgb(c.blue()));
            attr.set_start_index(a);
            attr.set_end_index(b);
            attrs.insert(attr);
        };
        if start > 0 {
            paint(0, start, 9, false);
        }
        paint(start, end, 0, false);
        paint(
            start,
            end,
            if self.line.wrong.is_some() { 10 } else { 11 },
            true,
        );
        paint(end, u32::MAX, 8, false);
        self.text.set_attributes(Some(&attrs));
        if let Some(scroll) = self
            .text
            .ancestor(gtk::ScrolledWindow::static_type())
            .and_downcast::<gtk::ScrolledWindow>()
        {
            let adj = scroll.vadjustment();
            if adj.upper() > adj.page_size()
                && let Some(bounds) = self.text.compute_bounds(&scroll)
            {
                let caret = self.text.layout().index_to_pos(start as i32);
                let top = adj.value()
                    + bounds.y() as f64
                    + (self.text.layout_offsets().1 + caret.y() / gtk::pango::SCALE) as f64;
                adj.clamp_page(top - 12., top + 60.);
            }
        }
        self.bar
            .set_fraction(n as f64 / self.line.text.len() as f64);
        if let Some(wrong) = self.line.wrong {
            self.status.add_css_class("warning");
            self.status.set_text(if layout_mismatch(wrong, h.ru.get()) {
                h.t(
                    "Переключите раскладку на русскую",
                    "Switch to the US layout",
                )
            } else {
                h.t(
                    "Ещё раз · курсор остался на месте",
                    "Try again · the cursor waits for the correct key",
                )
            });
        } else {
            self.status.remove_css_class("warning");
            self.status.set_text(&format!(
                "{} / {}     ·     {}  {}",
                n,
                self.line.text.len(),
                h.t("Ошибки", "Errors"),
                self.line.score.errors
            ));
        }
        if self.reveal.reveals_child()
            && let Some(keys) = &mut self.keys
        {
            self.hint.set_text(&keys.update(
                h,
                ch,
                self.task.exercise(h.book()).role == Role::Intro,
            ));
        }
    }
}
fn stats(h: &Hero, s: Score) -> String {
    let speed = s.cpm().map_or_else(
        || "—".to_string(),
        |v| format!("{:.1} WPM   ·   {v:.0} CPM", v / 5.),
    );
    format!(
        "{:.2}%   ·   {speed}   ·   {}  {}",
        s.accuracy(),
        h.t("Ошибки", "Errors"),
        s.errors
    )
}
impl Hero {
    pub(super) fn start(self: &Rc<Self>, t: Task) {
        if !matches!(t.purpose, Purpose::Review | Purpose::Weak) && self.blocked(t.loc).is_some() {
            self.level(t.loc.0);
            return;
        }
        let c = self.book();
        let l = c.lesson(t.loc);
        let e = t.exercise(c);
        let page = self.frame(false);
        let row = Panel::new(Horizontal, 12);
        row.append(&left(&l.title, "headline"));
        let kind = match t.purpose {
            Purpose::Repair | Purpose::Weak => self.t("Слабые пары", "Weak patterns"),
            Purpose::Review => self.t("Повторение", "Review"),
            Purpose::Exam if self.progress(|p| p.exam.reused(l.exercises.len())) => {
                self.t("Знакомый вариант", "Reused form")
            }
            _ => match e.role {
                Role::Intro => self.t("Знакомство", "Introduction"),
                Role::Guided => self.t("С подсказками", "Guided"),
                Role::Practice => self.t("Практика", "Practice"),
                Role::Check => self.t("Проверка", "Check"),
                Role::Exam => self.t("Экзамен", "Exam"),
            },
        };
        let tag = if t.purpose == Purpose::Lesson {
            format!("{kind}   ·   {} / {}", t.index + 1, l.exercises.len())
        } else {
            kind.into()
        };
        row.append(&label(&tag, "section"));
        page.append(&row);
        let display = match e.role {
            Role::Intro => format!(
                "{}     ·     {} {}     ·     {}",
                self.t("Исходная позиция", "Home row"),
                c.keyboard.home_left,
                c.keyboard.home_right,
                l.new_chars
                    .iter()
                    .map(|x| if *x == ' ' {
                        "␣".into()
                    } else {
                        x.to_string()
                    })
                    .collect::<Vec<_>>()
                    .join("  ")
            ),
            Role::Check | Role::Exam => self
                .t(
                    "Печатайте вслепую. Подсказки отключены.",
                    "Keep your eyes on the text. Hints are off.",
                )
                .into(),
            _ => format!(
                "{}    {}",
                self.t("Отрабатываем", "Focus"),
                l.focus
                    .iter()
                    .take(10)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("   ")
            ),
        };
        page.append(&left(&display, "dim"));
        let bar = gtk::ProgressBar::new();
        page.append(&bar);
        let text = left(&e.text, "courseText");
        text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        text.set_vexpand(true);
        text.set_justify(gtk::Justification::Center);
        text.set_xalign(0.5);
        text.set_height_request(108);
        text.set_yalign(0.5);
        page.append(&text);
        let status = label("", "dim");
        page.append(&status);
        let hint_button = button(self.t("Подсказка   F1", "Hint   F1"));
        if e.role == Role::Practice {
            hint_button.set_halign(Align::Center);
            self.connect(&hint_button, |h| {
                if let Some(d) = h.drill.borrow_mut().as_mut() {
                    d.toggle(h)
                }
            });
            page.append(&hint_button);
        }
        let reveal = revealer();
        let p = self.owner.upgrade().unwrap();
        if !p.config.borrow().smooth {
            reveal.set_transition_duration(0);
        }
        let hint = label("", "section");
        let keys = (!matches!(e.role, Role::Check | Role::Exam)).then(|| Keys::new(self));
        if let Some(keys) = &keys {
            let pane = Panel::new(Vertical, 12);
            pane.append(&hint);
            pane.append(&keys.panel);
            reveal.set_child(Some(&pane));
            reveal.set_reveal_child(e.role != Role::Practice);
            page.append(&reveal);
        }
        let colors = palette::resolved(&p.config.borrow());
        let mut d = Drill {
            task: t,
            line: Line::new(&e.text),
            prior: None,
            text,
            offsets: e.text.char_indices().map(|(i, _)| i as u32).collect(),
            bar,
            status,
            hint,
            keys,
            reveal,
            colors,
            hint_button,
        };
        d.update(self);
        self.drill.replace(Some(d));
        self.show(Page::Typing(t.loc), &page);
    }
    pub(super) fn type_char(self: &Rc<Self>, ch: char) {
        let mut slot = self.drill.borrow_mut();
        let Some(d) = slot.as_mut() else { return };
        let p = self.owner.upgrade().unwrap();
        if d.task.purpose == Purpose::Exam && d.prior.is_none() {
            let count = self.book().lesson(d.task.loc).exercises.len();
            d.prior = self.change(|s| s.exam.begin(today(), d.task.index, count));
            if d.prior.is_none() {
                drop(slot);
                self.back();
                return;
            }
        }
        d.line.input(ch, p.micros());
        if d.line.current().is_some() {
            d.update(self);
            return;
        }
        let d = slot.take().unwrap();
        drop(slot);
        let t = d.task;
        let total = self.progress(|s| s.check_total(self.book(), t, d.line.score));
        if total.is_some() || t.purpose == Purpose::Exam {
            let page = self.frame(false);
            let line = Rc::new(d.line);
            let prompt = left(
                self.t("Смотрели на клавиатуру?", "Did you look at the keyboard?"),
                "courseTitle",
            );
            prompt.set_margin_top(70);
            page.append(&prompt);
            page.append(&left(&stats(self, total.unwrap_or(line.score)), "number"));
            let row = Panel::new(Horizontal, 12);
            for (blind, name) in [
                (true, self.t("Нет, печатал вслепую", "No, I typed by touch")),
                (false, self.t("Да, смотрел", "Yes, I looked")),
            ] {
                let b = button(name);
                let line = line.clone();
                self.connect(&b, move |h| {
                    h.finish(t, &line, blind, d.prior.unwrap_or_default())
                });
                row.append(&b);
            }
            page.append(&row);
            self.show(Page::Summary(t.loc), &page);
        } else {
            self.finish(t, &d.line, true, 0)
        }
    }
    fn finish(self: &Rc<Self>, t: Task, line: &Line, blind: bool, prior: usize) {
        let c = self.book();
        let l = c.lesson(t.loc);
        let total = self.progress(|s| s.check_total(c, t, line.score));
        let result = self.change(|s| s.finish(c, t, line, blind, today(), prior));
        let frame = self.frame(false);
        let overlay = gtk::Overlay::new();
        overlay.set_vexpand(true);
        let page = Panel::new(Vertical, 18);
        page.set_valign(Align::Center);
        let success = matches!(
            result,
            Outcome::Passed | Outcome::Exam(true) | Outcome::Reviewed(true) | Outcome::Practised
        );
        if let Some(p) = self.owner.upgrade() {
            if result != Outcome::Next {
                p.update_days(streak::Credit::Finish);
                p.flush_days();
            }
            if success && p.config.borrow().smooth {
                overlay.set_child(Some(&celebrate::confetti()));
            }
        }
        overlay.add_overlay(&page);
        overlay.set_measure_overlay(&page, true);
        frame.append(&overlay);
        let centered = |text: &str, class: &str| {
            let item = left(text, class);
            item.set_justify(gtk::Justification::Center);
            item.set_xalign(0.5);
            item.set_max_width_chars(50);
            item
        };
        let title = match result {
            Outcome::Passed => self.t("Урок выполнен", "Lesson completed"),
            Outcome::Next => self.t("Задание выполнено", "Exercise complete"),
            Outcome::Retry => {
                *self.failures.borrow_mut().entry(l.id.clone()).or_default() += 1;
                self.t("Повторите обе проверки", "Repeat both checks")
            }
            Outcome::Reviewed(true) => self.t("Повторение выполнено", "Review complete"),
            Outcome::Reviewed(false) => self.t("Повторите завтра", "Review again tomorrow"),
            Outcome::Practised => self.t("Тренировка завершена", "Practice complete"),
            Outcome::Exam(true) => self.t("Первая попытка зачтена", "First pass recorded"),
            Outcome::Exam(false) => self.t("Серия прервана", "Streak reset"),
        };
        let header = centered(title, "courseTitle");

        page.append(&header);
        page.append(&centered(&l.title, "dim"));
        let panel = Panel::new(Vertical, 16);
        panel.add_css_class("rank");
        panel.set_margin_start(24);
        panel.set_margin_end(24);
        panel.set_width_request(380);
        panel.set_halign(Align::Center);
        panel.append(&centered(&stats(self, line.score), "number"));
        let pairs = line.difficult_pairs().join("     ");
        panel.append(&centered(
            &format!("{}    {pairs}", self.t("Трудные пары", "Difficult pairs")),
            "courseCopy",
        ));
        if let Some(s) = total {
            panel.append(&centered(
                &format!(
                    "{}   {:.2}%   ·   {}  {}%",
                    self.t("Обе проверки", "Both checks"),
                    s.accuracy(),
                    self.t("Порог", "Target"),
                    c.levels[t.loc.0].min_accuracy_pct
                ),
                "section",
            ));
        }
        page.append(&panel);
        let row = Panel::new(Horizontal, 12);
        row.set_halign(Align::Center);
        let blocked = self.blocked(t.loc);
        if matches!(result, Outcome::Next | Outcome::Retry) && blocked.is_none() {
            let task = self.progress(|s| s.task(c, t.loc, 0));
            let name = if result == Outcome::Retry {
                self.t("Отработать ошибки", "Practise mistakes")
            } else {
                self.t("Далее", "Continue")
            };
            row.append(&self.primary(&format!("{name}    ↵"), move |h| h.start(task)));
        } else if result == Outcome::Passed
            && let Some(loc) = self.progress(|s| s.next(c))
        {
            row.append(&self.primary(
                self.t("Следующий урок", "Next lesson"),
                move |h| h.continue_course(loc),
            ));
        } else if let Some(reason) = blocked
            && !matches!(t.purpose, Purpose::Weak | Purpose::Review)
        {
            page.append(&centered(reason, "tag"));
        }
        let back = button(self.t("К урокам", "Lessons"));
        self.connect(&back, |h| h.back());
        row.append(&back);
        let home = button(self.t("Все уровни", "All levels"));
        self.connect(&home, |h| h.home());
        row.append(&home);
        page.append(&row);
        self.show(Page::Summary(t.loc), &frame);
    }
}
