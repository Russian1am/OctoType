//! One input gate for keyboard events, the timer, the text effect and hints.
use super::*;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drawer {
    Settings,
    Themes,
    Runs,
    Statistics,
    Busy,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Exam {
    Ready,
    Countdown(Instant),
    Running,
    Finished,
    Cancelled,
}
#[derive(PartialEq, Eq, Clone, Copy)]
enum Block {
    Panel,
    Preparing,
    Storage,
    Results,
    Focus,
    Ready,
    Countdown,
}
pub struct Flow {
    pub panel: Cell<Option<Drawer>>,
    sides: [gtk::Revealer; 3],
    pub exam: Cell<Exam>,
    prompt: Panel,
    space: gtk::Label,
    caption: gtk::Label,
    blocked: Cell<Option<Block>>,
}

impl Flow {
    pub fn new(surface: &gtk::Overlay, field: &gtk::Overlay) -> Self {
        use gtk::{Align::*, RevealerTransitionType::*};
        let sides =
            [(Start, SlideRight), (End, SlideLeft), (Fill, SlideUp)].map(|(align, transition)| {
                let view = gtk::Revealer::builder()
                    .transition_duration(210)
                    .halign(align)
                    .transition_type(transition)
                    .build();
                if align == Fill {
                    view.set_margin_top(54);
                }
                view.set_margin_start(10);
                view.set_margin_end(10);
                view.set_margin_bottom(10);
                view.set_can_target(false);
                surface.add_overlay(&view);
                view.connect_child_revealed_notify(|w| {
                    if !w.reveals_child() && !w.is_child_revealed() {
                        w.set_child(gtk::Widget::NONE);
                    }
                });
                view
            });
        let prompt = Panel::new(Vertical, 12);
        prompt.set_halign(Center);
        prompt.set_valign(Center);
        prompt.set_can_target(false);
        let space = label("␣", "space");
        space.set_halign(Center);
        let caption = label("", "headline");
        prompt.append(&space);
        prompt.append(&caption);
        field.add_overlay(&prompt);
        Self {
            panel: Cell::default(),
            sides,
            exam: Cell::new(Exam::Ready),
            prompt,
            space,
            caption,
            blocked: Cell::default(),
        }
    }
}
impl Practice {
    pub fn mode(&self) -> Mode {
        MODES[self.rules.get().mode]
    }
    fn block(&self) -> Option<Block> {
        if self.bench {
            return None;
        }
        if self.intro.borrow().is_some()
            || self.flow.panel.get().is_some()
            || self.hero.get().is_some_and(|h| h.visible.get())
        {
            return Some(Block::Panel);
        }
        if self.backpressure.get() {
            return Some(Block::Storage);
        }
        if self.preparing.get() {
            return Some(Block::Preparing);
        }
        if self.summary.is_visible() {
            return Some(Block::Results);
        }
        if self.mode() == Mode::Exam {
            match self.flow.exam.get() {
                Exam::Ready => return Some(Block::Ready),
                Exam::Countdown(_) => return Some(Block::Countdown),
                Exam::Running => (),
                _ => return Some(Block::Results),
            }
        }
        (!self.area.has_focus()).then_some(Block::Focus)
    }
    pub fn available(&self) -> bool {
        self.flow.blocked.get().is_none()
    }
    pub fn sync_gate(&self) {
        let flow = &self.flow;
        let reason = self.block();
        let was = flow.blocked.replace(reason);
        if reason.is_some() && was.is_none() {
            let mut state = self.area.imp().session.borrow_mut();
            let s = state.as_mut().unwrap();
            if self.mode() == Mode::Exam || s.complete() {
                s.blur()
            } else {
                s.pause(self.micros())
            }
        }
        self.area.set_blur(reason.is_some());
        let ready = reason == Some(Block::Ready);
        let countdown = reason == Some(Block::Countdown);
        flow.prompt.set_visible(ready || countdown);
        flow.space.set_visible(ready);
        if ready {
            set_changed(&flow.caption, "Press Space to start");
        }
        if countdown && let Exam::Countdown(start) = flow.exam.get() {
            set_changed(
                &flow.caption,
                &(3 - start.elapsed().as_secs().min(2)).to_string(),
            );
        }
        if countdown {
            flow.caption.add_css_class("countdown")
        } else {
            flow.caption.remove_css_class("countdown")
        }
        self.sync_keyboard();
    }
    pub fn start_exam(self: &Rc<Self>) {
        if self.flow.blocked.get() != Some(Block::Ready) || !self.area.has_focus() {
            return;
        }
        self.flow.exam.set(Exam::Countdown(Instant::now()));
        self.sync_gate();
        self.start_timer();
    }
    pub fn start_timer(self: &Rc<Self>) {
        if self.clock.replace(true) || self.bench {
            return;
        }
        let generation = self.generation.get();
        let weak = Rc::downgrade(self);
        // Ordinary practice displays whole seconds and has no deadline.
        // Elapsed time still comes from the monotonic session clock.
        let interval = if matches!(self.mode(), Mode::Practice | Mode::Weak) {
            250
        } else {
            50
        };
        glib::timeout_add_local(Duration::from_millis(interval), move || {
            let Some(p) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if generation != p.generation.get() {
                return glib::ControlFlow::Break;
            }
            if let Exam::Countdown(start) = p.flow.exam.get() {
                if start.elapsed() >= Duration::from_secs(3) {
                    p.flow.exam.set(Exam::Running);
                    p.started.set(now());
                    p.area
                        .imp()
                        .session
                        .borrow_mut()
                        .as_mut()
                        .unwrap()
                        .start_clock(p.micros());
                    p.refresh();
                }
                p.sync_gate();
                return glib::ControlFlow::Continue;
            }
            if !p.available() && p.mode() != Mode::Exam && !p.timed() {
                p.clock.set(false);
                return glib::ControlFlow::Break;
            }
            let mut state = p.area.imp().session.borrow_mut();
            let s = state.as_mut().unwrap();
            let limit = if p.timed() {
                u64::from(p.rules.get().seconds) * 1_000_000
            } else {
                u64::MAX
            };
            let elapsed = s.elapsed_at(p.micros()).min(limit);
            let update = s.m.elapsed / 1_000_000 != elapsed / 1_000_000;
            s.m.elapsed = elapsed;
            s.expired = elapsed == limit;
            if p.mode() == Mode::Rhythm && p.available() {
                p.check_catch(s, p.micros());
            }
            if p.mode() == Mode::Race && p.available() {
                p.race_tick(s, p.micros(), false);
            }
            let expired = s.expired;
            drop(state);
            if expired {
                p.next();
                return glib::ControlFlow::Break;
            }
            if update {
                p.refresh();
            }
            glib::ControlFlow::Continue
        });
    }
    pub fn close_panel(&self) {
        if self.flow.panel.take().is_some() {
            for view in &self.flow.sides {
                view.set_can_target(false);
                view.set_reveal_child(false);
            }
            palette::apply(&self.config.borrow(), &self.area, &self.provider);
            self.controls_state();
        }
        self.area.grab_focus();
        self.sync_gate();
    }
    pub fn controls_state(&self) {
        for (btn, kind) in
            self.keys
                .borrow()
                .iter()
                .zip([Drawer::Settings, Drawer::Statistics, Drawer::Runs])
        {
            if self.flow.panel.get() == Some(kind)
                || kind == Drawer::Settings && self.flow.panel.get() == Some(Drawer::Themes)
            {
                btn.add_css_class("selected");
            } else {
                btn.remove_css_class("selected");
            }
        }
    }
    pub fn busy(self: &Rc<Self>, main: &glib::MainLoop) {
        if self.flow.panel.get() == Some(Drawer::Busy) {
            return;
        }
        self.open(Drawer::Busy, Some(main.clone()));
    }
    pub fn panel(self: &Rc<Self>, which: Drawer) {
        self.open(which, None);
    }
    fn open(self: &Rc<Self>, which: Drawer, quit: Option<glib::MainLoop>) {
        if self.preparing.get() && which != Drawer::Busy {
            return;
        }
        let previous = self.flow.panel.get();
        if previous == Some(which) || previous == Some(Drawer::Themes) && which == Drawer::Settings
        {
            self.close_panel();
            return;
        }
        palette::apply(&self.config.borrow(), &self.area, &self.provider);
        self.flow.panel.set(Some(which));
        self.sync_gate();
        self.controls_state();
        if !self.preparing.get() {
            self.flush(false);
        }
        let (i, title) = match which {
            Drawer::Busy => (2, "Database busy"),
            Drawer::Settings => (0, "Settings"),
            Drawer::Themes => (0, "Appearance & Themes"),
            Drawer::Runs => (1, "Runs"),
            Drawer::Statistics => (2, "Statistics"),
        };
        let shell = Panel::new(Vertical, 12);
        shell.add_css_class("drawer");
        let heading = Panel::new(Horizontal, 8);
        let title = label(title, "headline");
        title.set_xalign(0.);
        title.set_hexpand(true);
        heading.append(&title);
        let close = toolbar::icon("window-close-symbolic", "Close · Esc");
        let weak = Rc::downgrade(self);
        close.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.close_panel()
            }
        });
        heading.append(&close);
        shell.append(&heading);
        let body = Panel::new(Vertical, 12);
        let scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&body)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        if i != 2 {
            scroll.set_min_content_width(348);
        } else {
            body.set_margin_start(12);
            body.set_margin_end(12);
        }
        body.set_margin_end(8);
        shell.append(&scroll);
        let mut focus = close;
        match which {
            Drawer::Busy => {
                let warning = label(
                    "Close other database editors. Quitting now may lose unsaved progress.",
                    "warning",
                );
                warning.set_wrap(true);
                body.append(&warning);
                focus = button("Keep waiting");
                focus.add_css_class("primary");
                let weak = Rc::downgrade(self);
                focus.connect_clicked(move |_| {
                    if let Some(p) = weak.upgrade() {
                        p.close_panel()
                    }
                });
                body.append(&focus);
                let exit = button("Quit anyway");
                exit.add_css_class("danger");
                let main = quit.unwrap();
                exit.connect_clicked(move |_| main.quit());
                body.append(&exit);
            }
            Drawer::Settings => options::settings(self, &body),
            Drawer::Themes => {
                let weak = Rc::downgrade(self);
                palette::editor(
                    self,
                    &body,
                    &self.area,
                    &self.provider,
                    &self.config.borrow(),
                    move |cfg| {
                        if let Some(p) = weak.upgrade() {
                            p.close_panel();
                            p.update(cfg);
                        }
                    },
                );
            }
            Drawer::Statistics => {
                self.streak_calendar(&body);
                let saved = self.worker.borrow().as_ref().unwrap().barrier();
                statistics::show(&body, self.rules.get().ru, saved);
            }
            Drawer::Runs => history::show(&body, &self.config.borrow()),
        }
        for (index, view) in self.flow.sides.iter().enumerate() {
            if index == i {
                view.set_child(Some(&shell));
            }
            view.set_can_target(index == i);
            view.set_reveal_child(index == i);
        }
        focus.grab_focus();
    }
    pub fn fullscreen(&self) {
        if let Some(win) = self.win.upgrade() {
            if win.is_fullscreen() {
                win.unfullscreen()
            } else {
                win.fullscreen()
            }
        }
        if self.flow.panel.get().is_none() {
            self.area.grab_focus();
        }
    }
}
