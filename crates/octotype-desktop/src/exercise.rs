//! Advance exercises outside the key handler. GTK retains widget ownership, while the worker prepares the next lesson.
use super::*;

impl Practice {
    pub(super) fn schedule(self: &Rc<Self>) {
        if self.pending.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(p) = weak.upgrade() {
                p.pending.set(false);
                if p.preparing.get() {
                    return;
                }
                let mut selection = p.sel.borrow_mut();
                let Some(sel) = selection.as_mut() else {
                    return;
                };
                let mut binding = p.area.imp().session.borrow_mut();
                let s = binding.as_mut().unwrap();
                let slide = sel.mode == Mode::Practice && s.needs_block();
                let extend = p.timed() && !s.expired && s.target.len() - s.m.pos < 100;
                if slide || extend {
                    let cfg = p.active_config();
                    let words = if slide {
                        sel.practice(&s.model, &s.target[s.m.pos..], cfg.ru, 30, cfg.digits)
                    } else {
                        sel.block(&s.model, now(), 30)
                    };
                    let block = lesson::punctuate(&cfg, words);
                    drop(binding);
                    p.area.append_block(&block, slide);
                } else {
                    drop(binding);
                }
                drop(selection);
                if p.complete() && !p.bench {
                    p.next();
                    return;
                }
                p.refresh();
                if !p.saving.replace(true) {
                    let weak = Rc::downgrade(&p);
                    glib::timeout_add_local_once(Duration::from_millis(200), move || {
                        if let Some(p) = weak.upgrade() {
                            p.saving.set(false);
                            if !p.preparing.get() {
                                p.flush(false)
                            }
                        }
                    });
                }
            }
        });
    }
    pub(super) fn next(self: &Rc<Self>) {
        self.prepare(false);
    }
    pub(super) fn prepare(self: &Rc<Self>, reset: bool) {
        if self.preparing.replace(true) {
            if reset {
                self.reset_pending.set(true);
            }
            return;
        }
        self.generation.set(self.generation.get() + 1);
        self.backpressure.set(false);
        self.clock.set(false);
        self.controls.set_sensitive(false);
        let old = self.active_config();
        let c = self.config.borrow().clone();
        let done = !reset
            && self.complete()
            && (old.mode != Mode::Exam as usize
                || self
                    .area
                    .imp()
                    .session
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .m
                    .attempts
                    > 0);
        if done && !self.bench {
            self.update_days(streak::Credit::Finish);
            self.flush_days();
        }
        if old.mode == Mode::Exam as usize {
            self.flow.exam.set(if done {
                Exam::Finished
            } else {
                Exam::Cancelled
            });
        }
        self.sync_gate();
        let batch = if reset {
            self.summary.set_visible(false);
            None
        } else {
            self.batch(true, true)
        };
        let sender = self.worker.borrow().as_ref().unwrap().sender();
        let mut sel = self.sel.take().unwrap();
        let model = {
            let mut binding = self.area.imp().session.borrow_mut();
            let s = binding.as_mut().unwrap();
            if done {
                let m = s.m;
                if matches!(MODES[old.mode], Mode::Rhythm | Mode::Race) {
                    self.round_summary(m);
                } else {
                    self.summary.set_label(&format!(
                        "{:.1} WPM   {:.0} CPM   {} {:.1}%   {} {}   {:.1} s    ↵ Enter",
                        m.net(),
                        m.cpm(),
                        c.t("точность", "accuracy"),
                        100. * m.accuracy(),
                        m.pos - m.correct as usize,
                        c.t("ошибок", "errors"),
                        m.elapsed as f64 / 1e6
                    ));
                }
                if let Some(meters) = self.numbers[0].parent() {
                    meters.set_opacity(0.);
                }
                self.showing_metrics.set(None);
                self.summary.set_sensitive(false);
                self.summary.set_visible(true);
                if self
                    .game
                    .borrow()
                    .as_ref()
                    .is_some_and(|g| g.state == rhythm::State::Caught)
                    && self.summary.settings().is_gtk_enable_animations()
                    && c.smooth
                {
                    self.summary.set_opacity(0.);
                } else {
                    self.summary.set_opacity(1.);
                    fade(&self.summary);
                }
            }
            std::mem::take(&mut s.model)
        };

        let weak = Rc::downgrade(self);
        let task = gtk::gio::spawn_blocking(move || -> std::result::Result<_, String> {
            let mut receipt = None;
            if let Some(mut batch) = batch {
                let (tx, rx) = std::sync::mpsc::channel();
                batch.committed = Some(tx);
                sender.send(batch).map_err(|_| "SQLite disconnected")?;
                receipt = Some(rx);
            }
            let mut model = model;
            if reset {
                sender.reset().map_err(|e| e.to_string())?;
                model = Default::default();
            } else if old.profile() != c.profile() {
                let db = db::open(&dir("DATA").join("octotype.db"), c.full_sync)
                    .map_err(|e| e.to_string())?;
                model = db::load(&db, c.profile()).map_err(|e| e.to_string())?;
            }
            let changed = reset || old.rules() != c.rules();
            if changed {
                sel = lesson::selector(&c, &model);
            }
            let next = lesson::create(&c, model, &mut sel).map_err(|e| e.to_string())?;
            if let Some(rx) = receipt {
                rx.recv().map_err(|_| "SQLite save failed")?;
            }
            Ok((next, sel, c.rules()))
        });
        glib::spawn_future_local(async move {
            let result = task.await;
            let Some(p) = weak.upgrade() else {
                return;
            };
            match result {
                Ok(Ok((session, sel, rules))) => {
                    let changed = p.rules.replace(rules) != rules;
                    p.sel.replace(Some(sel));
                    p.area.imp().continuous.set(p.mode() == Mode::Practice);
                    p.area.set(session);
                    if changed || reset {
                        fade(&p.area);
                    }
                    p.started.set(now());
                    p.preparing.set(false);
                    if !p.summary.is_visible() {
                        p.flow.exam.set(Exam::Ready);
                    }
                    p.summary.set_sensitive(true);
                    if p.reset_pending.take() {
                        p.prepare(true);
                        return;
                    }
                    p.controls.set_sensitive(true);
                    if reset {
                        p.days.state.replace(Default::default());
                        p.days.dirty.set(false);
                        p.update_days(streak::Credit::Tick);
                        p.courses.replace(Default::default());
                        for dirty in &p.dirty_courses {
                            dirty.set(false);
                        }
                        for c in p.coaches.borrow_mut().iter_mut().flatten() {
                            *c = rhythm::Coach::new(c.baseline.clone());
                        }
                    }
                    if !p.summary.is_visible() {
                        p.new_game();
                    }
                    if changed {
                        p.rebuild();
                        p.persist();
                    }
                    p.refresh();
                    if reset {
                        p.hint.set_text("Statistics reset");
                    }
                    if p.flow.panel.get().is_none() {
                        p.area.grab_focus();
                    }
                    p.sync_gate();
                }
                failure => {
                    let message = match failure {
                        Ok(Err(e)) => e,
                        _ => "OctoType · worker failed".into(),
                    };
                    p.hint.set_text(&message);
                    p.hint.set_visible(true);
                    eprintln!("{message}");
                    p.summary.set_label(&message);
                    p.summary.set_sensitive(false);
                    p.summary.set_visible(true);
                }
            }
        });
    }
}
