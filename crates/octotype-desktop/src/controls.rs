use super::*;

impl Practice {
    pub(super) fn persist(self: &Rc<Self>) {
        self.revision.set(self.revision.get() + 1);
        if !self.config_writing.replace(true) {
            self.write_config();
        }
    }

    // While a write is in flight the live Config is the pending value. Never
    // queue an unbounded number of snapshots behind slow filesystem writes.
    fn write_config(self: &Rc<Self>) {
        let sequence = self.revision.get();
        let cfg = self.disk_config();
        let lock = self.save_version.clone();
        let weak = Rc::downgrade(self);
        let task = gtk::gio::spawn_blocking(move || {
            let mut last = lock.lock().unwrap();
            if sequence <= *last {
                return Ok(());
            }
            *last = sequence;
            cfg.save().map_err(|e| e.to_string())
        });
        glib::spawn_future_local(async move {
            let result = task.await;
            let Some(p) = weak.upgrade() else { return };
            if p.revision.get() != sequence {
                p.write_config();
                return;
            }
            p.config_writing.set(false);
            match result {
                Ok(Ok(())) => (),
                Ok(Err(message)) => p.hint.set_text(&message),
                Err(_) => p.hint.set_text("OctoType · settings writer failed"),
            }
        });
    }
    pub(super) fn disk_config(&self) -> Config {
        let mut c = self.config.borrow().clone();
        c.unfinished = (self.rules.get() != c.rules()).then_some(self.rules.get());
        c
    }
    pub fn update(self: &Rc<Self>, c: Config) {
        let changed = c.rules() != self.config.borrow().rules();
        palette::apply(&c, &self.area, &self.provider);
        self.config.replace(c);
        self.persist();
        if changed {
            self.summary.set_visible(false);
            self.next();
        } else {
            self.rebuild();
            self.refresh();
        }
        self.area.grab_focus();
        self.sync_gate();
    }
    pub fn rebuild(self: &Rc<Self>) {
        let c = self.config.borrow().clone();
        let stat = toolbar::icon("view-statistics-symbolic", "Statistics · F3");
        let pref = toolbar::icon("emblem-system-symbolic", "Settings · F2");
        let runs = toolbar::icon("document-open-recent-symbolic", "Runs · F6");
        for (btn, which) in [
            (&runs, Drawer::Runs),
            (&pref, Drawer::Settings),
            (&stat, Drawer::Statistics),
        ] {
            let weak = Rc::downgrade(self);
            btn.connect_clicked(move |_| {
                if let Some(p) = weak.upgrade() {
                    p.panel(which)
                }
            });
        }
        let head = toolbar::header(self, &runs, &stat, &pref);
        let deck = toolbar::deck(self);
        self.area.imp().deck.set(Some(&deck));
        while let Some(child) = self.controls.first_child() {
            self.controls.remove(&child);
        }
        let header = gtk::CenterBox::new();
        header.set_center_widget(Some(&head));
        header.set_end_widget(Some(&self.updates.button()));
        self.controls.append(&header);
        self.controls.append(&deck);
        if matches!(
            self.mode(),
            Mode::Practice | Mode::Weak | Mode::Exam | Mode::Rhythm | Mode::Race
        ) {
            self.controls.append(&parameters::strip(self, &c));
        }
        self.keys.replace(vec![pref, stat, runs]);
        self.controls_state();
        let mode = self.mode();
        self.labels[1].set_text("accuracy");
        self.labels[2].set_text(if self.timed() { "remaining" } else { "time" });
        self.bar.set_visible(
            !self.zen.get() && !matches!(mode, Mode::Practice | Mode::Rhythm | Mode::Race),
        );
        self.sync_metrics();
        self.sync_keyboard();
    }
    pub(super) fn sync_metrics(&self) {
        let c = self.config.borrow();
        self.numbers[0].parent().unwrap().set_visible(
            c.metrics && (!self.zen.get() || c.zen_metrics) && self.mode() != Mode::Benchmark,
        );
        self.showing_metrics.set(None);
    }
    pub fn sync_keyboard(&self) {
        let enabled = self.config.borrow().keyboard || self.mode() == Mode::Learn;
        let show = enabled && self.mode() != Mode::Benchmark && self.available();
        let ru = self.rules.get().ru;
        if show && self.keyboard.borrow().as_ref().is_none_or(|k| k.ru != ru) {
            if let Some(k) = self.keyboard.take() {
                self.keyboard_slot.remove(&k.view);
            }
            let k = Keyboard::new(ru, None);
            self.keyboard_slot.append(&k.view);
            let next = self
                .area
                .imp()
                .session
                .borrow()
                .as_ref()
                .and_then(|s| s.target.get(s.cursor()).copied());
            k.light(None, next);
            self.lit.set(next);
            self.keyboard.replace(Some(k));
        }
        if self.keyboard_reveal.reveals_child() != show {
            self.keyboard_reveal.set_reveal_child(show);
        }
    }
    pub(super) fn advance(self: &Rc<Self>) {
        if self.summary.is_visible() {
            if self.summary.is_sensitive() {
                self.summary.set_visible(false);
                self.flow.exam.set(Exam::Ready);
                self.new_game();
                self.refresh();
                self.sync_gate();
            }
            self.area.grab_focus();
        } else if !self.preparing.get() {
            self.next();
        }
    }
}
