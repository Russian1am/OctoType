mod benchmark;
mod controls;
mod days;
mod dictation;
mod exercise;
mod flow;
mod game;
mod hero;
mod meters;
mod ocean;
mod onboarding;
mod persistence;
mod statistics;
use flow::{Drawer, Exam, Flow};
mod history;
mod options;
mod palette;
mod parameters;
mod reset;
mod toolbar;
use palette::theme;
mod area;
mod config;
mod lesson;
mod ui;
use area::TypingArea;
use config::{Config, dir};
use gtk::{Box as Panel, Orientation::*, gdk, glib, prelude::*, subclass::prelude::*};
use octotype_core::{adaptive::Selector, typing::Key, *};
use octotype_storage as db;
use std::{
    cell::{Cell, RefCell},
    env,
    path::Path,
    rc::Rc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ui::*;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn layout_mismatch(x: char, ru: bool) -> bool {
    x.is_alphabetic() && ((x.is_ascii() && ru) || (!ru && code(x) >= 128))
}
#[test]
fn latin_and_cyrillic() {
    assert!(layout_mismatch('D', true) && layout_mismatch('Ё', false));
    assert!(
        !layout_mismatch('!', true) && !layout_mismatch('Й', true) && !layout_mismatch('y', false)
    );
}
struct Practice {
    updates: Rc<octotype_desktop::update_ui::Updates>,
    days: days::Days,
    hero: std::cell::OnceCell<Rc<hero::Hero>>,
    courses: RefCell<[course::Progress; 2]>,
    dirty_courses: [Cell<bool>; 2],
    audio: std::cell::OnceCell<Rc<dictation::Audio>>,
    surface: gtk::Overlay,
    stack: gtk::Stack,
    intro: RefCell<Option<Rc<onboarding::Intro>>>,
    coaches: RefCell<[Option<rhythm::Coach>; 2]>,
    game: RefCell<Option<rhythm::Chase>>,
    race: RefCell<Option<race::Race>>,
    sea: gtk::DrawingArea,
    area: TypingArea,
    sel: RefCell<Option<Selector>>,
    config: RefCell<Config>,
    rules: Cell<config::Rules>,
    win: glib::WeakRef<gtk::Window>,
    controls: Panel,
    keys: RefCell<Vec<gtk::Button>>,
    keyboard_slot: Panel,
    summary: gtk::Button,
    provider: gtk::CssProvider,
    preparing: Cell<bool>,
    generation: Cell<u64>,
    revision: Cell<u64>,
    config_writing: Cell<bool>,
    save_version: std::sync::Arc<std::sync::Mutex<u64>>,
    labels: [gtk::Label; 3],
    worker: RefCell<Option<db::Worker>>,
    started: Cell<i64>,
    origin: Instant,
    offset: u64,
    epoch: i64,
    saving: Cell<bool>,
    clock: Cell<bool>,

    pending: Cell<bool>,

    flow: Flow,
    numbers: [gtk::Label; 3],
    displayed: Cell<Option<[meters::Value; 3]>>,
    hint: gtk::Label,
    keyboard: RefCell<Option<Keyboard>>,
    showing_metrics: Cell<Option<bool>>,
    bar: gtk::ProgressBar,
    lit: Cell<Option<char>>,
    zen: Cell<bool>,
    zen_hint: gtk::Revealer,
    keyboard_reveal: gtk::Revealer,
    reset_pending: Cell<bool>,
    backpressure: Cell<bool>,
    chrome: Vec<glib::WeakRef<gtk::Widget>>,
    count: gtk::Label,
    bench: bool,
    samples: RefCell<Vec<f64>>,
}
impl Practice {
    fn toggle_zen(&self) {
        self.close_panel();
        self.zen.set(!self.zen.get());
        self.zen_hint.set_reveal_child(self.zen.get());
        if !self.zen.get() {
            fade(&self.controls);
        }
        for w in self.chrome.iter().filter_map(|w| w.upgrade()) {
            w.set_visible(!self.zen.get())
        }
        self.sync_metrics();
        if !self.zen.get() {
            self.bar.set_visible(!matches!(
                self.mode(),
                Mode::Practice | Mode::Rhythm | Mode::Race
            ));
        }
        self.refresh();
        self.area.grab_focus();
    }
    fn micros(&self) -> u64 {
        self.offset + self.origin.elapsed().as_micros() as u64
    }
    fn timed(&self) -> bool {
        let r = self.rules.get();
        matches!(MODES[r.mode], Mode::Adaptive | Mode::Exam) && r.seconds > 0
    }
    fn active_config(&self) -> Config {
        let mut c = self.config.borrow().clone();
        c.set_rules(self.rules.get());
        c
    }
    fn complete(&self) -> bool {
        let binding = self.area.imp().session.borrow();
        let s = binding.as_ref().unwrap();
        self.mode() != Mode::Practice && (s.expired || (!self.timed() && s.complete()))
    }
    fn key(self: &Rc<Self>, k: gdk::Key, physical: u32, mods: gdk::ModifierType, up: bool) {
        if !self.available() {
            return;
        }
        let begin = Instant::now();
        let ch = if k == gdk::Key::BackSpace {
            Some('\x08')
        } else {
            k.to_unicode().filter(|c| !c.is_control())
        };
        let mut binding = self.area.imp().session.borrow_mut();
        let Some(s) = binding.as_mut() else { return };
        if ch.is_none()
            && !matches!(
                k,
                gdk::Key::Shift_L | gdk::Key::Shift_R | gdk::Key::Caps_Lock
            )
            && !up
        {
            return;
        }
        if !up && (s.expired || s.complete() && !self.timed()) {
            return;
        }
        if !up
            && let Some(x) = ch
            && MODES[self.rules.get().mode] != Mode::Free
            && layout_mismatch(x, s.ru)
        {
            self.hint.set_text(if s.ru {
                "Switch to the Russian layout"
            } else {
                "Switch layout · QWERTY"
            });
            s.blur();
            return;
        }
        use glib::translate::IntoGlib;
        let us = self.offset + begin.duration_since(self.origin).as_micros() as u64;
        if !up && self.timed() && s.elapsed_at(us) >= u64::from(self.rules.get().seconds) * 1000000
        {
            return;
        }
        let mode = self.mode();
        if !up
            && match mode {
                Mode::Race => self.race_tick(s, us, true),
                Mode::Rhythm => self.check_catch(s, us),
                _ => false,
            }
        {
            drop(binding);
            self.schedule();
            return;
        }
        let attempts = s.m.attempts;
        let changed = s.input(
            Key {
                us,
                physical,
                logical: k.into_glib(),
                mods: mods.bits(),
                ch,
                up,
            },
            self.epoch + (us - self.offset) as i64 / 1_000_000,
        );
        if changed
            && mode == Mode::Practice
            && ch != Some('\x08')
            && s.practice_word()
            && self.days.practice_word()
        {
            self.flush_days();
        }
        if changed && matches!(mode, Mode::Race | Mode::Rhythm) {
            self.game_key(s, ch);
        }
        if attempts == 0 && s.m.attempts > 0 && self.mode() != Mode::Exam {
            self.started.set(now());
        }
        if changed && !self.clock.get() {
            self.start_timer();
        }
        if changed {
            self.area.imp().hidden.set(false);
            self.area.queue_draw()
        }
        if changed || s.events.len() >= 96 {
            self.schedule()
        }
        if self.bench {
            self.samples
                .borrow_mut()
                .push(begin.elapsed().as_secs_f64() * 1e6)
        }
    }
}
// A pending rule change must not displace the exercise already in progress.
// Keep the decoded checkpoint so startup needs only one successful read.
fn startup_rules(
    c: &mut Config,
    mut read: impl FnMut(&Config) -> Result<Option<db::Resume>>,
) -> Result<(Config, Option<db::Resume>)> {
    c.select_mode(MODES[c.mode]);
    let unfinished = c.unfinished.take();
    let mut desired = c.clone();
    if let Some(rules) = unfinished {
        c.set_rules(rules);
    }
    let mut saved = read(c)?;
    if saved.is_none() && c.rules() != desired.rules() {
        let profile = (c.profile(), c.mode);
        c.set_rules(desired.rules());
        if profile != (c.profile(), c.mode) {
            saved = read(c)?;
        }
    }
    // A 0.4 checkpoint is playable once. Its mode ID remains historical.
    if desired.mode < Mode::Practice as usize {
        desired.select_mode(match MODES[desired.mode] {
            Mode::Benchmark => Mode::Exam,
            Mode::Drill | Mode::Review => Mode::Weak,
            _ => Mode::Practice,
        });
    }
    if saved.is_none() && c.mode < Mode::Practice as usize {
        *c = desired.clone();
        saved = read(c)?;
    }
    Ok((desired, saved))
}

#[test]
fn pending_settings_reuse_checkpoint_and_fallback() {
    let mut c = Config {
        mode: Mode::Free as usize,
        ..Config::default()
    };
    let mut pending = c.rules();
    pending.mode = Mode::Learn as usize;
    c.unfinished = Some(pending);
    let mut calls = 0;
    let (desired, saved) = startup_rules(&mut c, |_| {
        calls += 1;
        Ok(Some(db::Resume {
            id: 7,
            started: 1,
            state: typing::Session::new("тест", true, Default::default()).checkpoint(),
        }))
    })
    .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(saved.unwrap().id, 7);
    assert_eq!(c.rules(), pending);
    assert_eq!(desired.mode, Mode::Practice as usize);
    c.mode = Mode::Free as usize;
    c.unfinished = Some(pending);
    let mut tried = Vec::new();
    let (desired, saved) = startup_rules(&mut c, |cfg| {
        tried.push(MODES[cfg.mode]);
        Ok(None)
    })
    .unwrap();
    assert!(saved.is_none());
    assert_eq!(tried, [Mode::Learn, Mode::Free, Mode::Practice]);
    assert_eq!(desired.mode, c.mode);
}

fn run(mut config: Config, start: Instant, bench: bool) -> Result<()> {
    let c = &mut config;
    let path = dir("DATA").join("octotype.db");
    let conn = db::open(&path, c.full_sync)?;
    let days = days::Days::new(db::streak(&conn)?);
    let courses = [db::course(&conn, 0)?, db::course(&conn, 1)?];
    let coaches = [db::coach(&conn, 0)?, db::coach(&conn, 1)?];
    let mandatory = !bench && coaches.iter().all(Option::is_none);
    let draft = if mandatory { db::draft(&conn)? } else { None };
    let (desired, saved) = startup_rules(c, |active| {
        Ok(db::resume(&conn, active.profile(), MODES[active.mode])?)
    })?;
    let m = db::load(&conn, c.profile())?;
    let mut sel = lesson::selector(c, &m);
    let mut resume_id = None;
    let mut started = now();
    let mut offset = 0;

    let resumed = saved.is_some();
    let s = if let Some(item) = saved {
        resume_id = Some(item.id);
        started = item.started;
        offset = item.state.last_us;

        sel.seed = item.state.seed;
        let mut restored = octotype_core::typing::Session::restore(
            item.state,
            c.ru,
            m,
            !matches!(MODES[c.mode], Mode::Benchmark | Mode::Free),
        );
        if MODES[c.mode] == Mode::Practice {
            restored.disable_speed_chart();
        }
        restored
    } else {
        lesson::create(c, m, &mut sel)?
    };
    let win = gtk::Window::builder()
        .title("OctoType")
        .default_width(1125)
        .default_height(790)
        .icon_name("io.github.Russian1am.OctoType")
        .build();
    let area: TypingArea = glib::Object::new();
    area.set_focusable(true);
    let focus = gtk::GestureClick::new();
    let weak_area = area.downgrade();
    focus.connect_pressed(move |_, _, _, _| {
        if let Some(w) = weak_area.upgrade() {
            w.grab_focus();
        }
    });
    area.add_controller(focus);
    area.set_vexpand(true);
    area.set_size_request(420, 68);
    area.set_overflow(gtk::Overflow::Hidden);
    area.imp().continuous.set(MODES[c.mode] == Mode::Practice);
    area.set(s);
    let provider = theme(c, &area);
    let body = Panel::new(Vertical, 8);
    body.set_margin_start(24);
    body.set_margin_end(24);
    body.set_margin_bottom(16);
    let surface = gtk::Overlay::new();
    surface.set_child(Some(&body));
    area.imp().surface.set(Some(&surface));
    let stack = gtk::Stack::new();
    stack.set_hhomogeneous(false);
    stack.set_vhomogeneous(false);
    stack.add_named(&surface, Some("practice"));
    let shell = gtk::Overlay::new();
    shell.set_child(Some(&stack));
    win.set_child(Some(&shell));
    let tips = Panel::new(Horizontal, 0);
    tips.set_valign(gtk::Align::Start);
    tips.set_halign(gtk::Align::Center);
    tips.set_margin_top(4);

    tips.set_can_target(false);
    let zen_hint = revealer();
    let fullscreen_hint = revealer();
    zen_hint.set_child(Some(&label("Press F9 to exit Zen mode", "tip")));
    fullscreen_hint.set_child(Some(&label("Press F11 to exit fullscreen", "tip")));
    for tip in [&zen_hint, &fullscreen_hint] {
        let text = tip.child().unwrap();
        text.set_margin_start(8);
        text.set_margin_end(8);
    }
    tips.append(&zen_hint);
    tips.append(&fullscreen_hint);
    surface.add_overlay(&tips);
    win.connect_fullscreened_notify(move |w| fullscreen_hint.set_reveal_child(w.is_fullscreen()));
    body.set_margin_top(24);
    let controls = Panel::new(Vertical, 10);
    controls.set_hexpand(true);
    let top = gtk::ScrolledWindow::builder()
        .child(&controls)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .build();
    let weak_controls = body.downgrade();
    top.set_hscrollbar_policy(gtk::PolicyType::External);
    top.hadjustment().connect_changed(move |adjustment| {
        if let Some(panel) = weak_controls.upgrade() {
            if adjustment.page_size() < 970. {
                panel.add_css_class("compact");
            } else {
                panel.remove_css_class("compact");
            }
        }
    });
    body.append(&top);
    let center = gtk::Overlay::new();
    center.set_vexpand(true);
    let content = Panel::new(Vertical, 8);
    center.set_child(Some(&content));
    body.append(&center);
    let body = content;
    let meters = Panel::new(Horizontal, 10);
    meters.set_halign(gtk::Align::Center);
    let labels = [label("WPM", "dim"), label("", "dim"), label("", "dim")];
    let numbers = std::array::from_fn(|i| {
        let l = label("—", "number");
        l.set_width_chars([4, 6, 5][i]);
        l.set_xalign(1.);
        meters.append(&l);
        meters.append(&labels[i]);
        l
    });
    let strip = Panel::new(Vertical, 0);
    strip.set_height_request(52);
    meters.set_valign(gtk::Align::Center);
    meters.set_vexpand(true);
    strip.append(&meters);
    let status = gtk::Overlay::new();
    status.set_vexpand(false);
    status.set_child(Some(&strip));
    body.append(&status);
    let sea = gtk::DrawingArea::new();
    sea.set_content_height(rhythm::balance::SCENE_HEIGHT);
    sea.set_visible(false);
    body.append(&sea);
    let summary = button("");
    summary.add_css_class("results");
    summary.set_halign(gtk::Align::Center);
    summary.set_visible(false);
    if let Some(text) = summary.child().and_downcast::<gtk::Label>() {
        text.set_wrap(true);
        text.set_justify(gtk::Justification::Center);
    }
    summary.set_valign(gtk::Align::Center);
    status.add_overlay(&summary);
    status.set_measure_overlay(&summary, true);
    let field = gtk::Overlay::new();
    field.set_child(Some(&area));
    field.set_vexpand(true);
    body.append(&field);
    let flow = Flow::new(&center, &field);
    let bar = gtk::ProgressBar::new();
    body.append(&bar);
    let info = Panel::new(Horizontal, 8);
    let hint = label("", "tag");
    hint.set_xalign(0.);
    hint.set_hexpand(true);
    hint.set_ellipsize(gtk::pango::EllipsizeMode::End);
    let count = label("", "dim");
    info.append(&hint);
    info.append(&count);

    let keyboard_slot = Panel::new(Vertical, 0);
    let keyboard_reveal = revealer();
    keyboard_reveal.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    keyboard_reveal.set_child(Some(&keyboard_slot));
    body.append(&keyboard_reveal);
    body.append(&info);
    let chrome: [gtk::Widget; 4] = [
        top.upcast(),
        bar.clone().upcast(),
        info.upcast(),
        keyboard_reveal.clone().upcast(),
    ];
    let p = Rc::new(Practice {
        updates: octotype_desktop::update_ui::Updates::new(
            &win,
            octotype_desktop::updater::Paths {
                data: dir("DATA"),
                cache: dir("CACHE"),
            },
        ),
        days,
        hero: Default::default(),
        courses: RefCell::new(courses),
        dirty_courses: Default::default(),
        audio: Default::default(),
        surface: shell,
        stack,
        intro: Default::default(),
        coaches: RefCell::new(coaches),
        game: Default::default(),
        race: Default::default(),
        sea,
        win: win.downgrade(),
        controls,
        keys: RefCell::default(),
        keyboard_slot,
        summary,
        provider,
        rules: Cell::new(c.rules()),
        config: RefCell::new(desired),
        preparing: Cell::new(false),
        generation: Cell::new(0),
        revision: Cell::new(0),
        config_writing: Cell::new(false),
        save_version: Default::default(),
        labels,
        area,
        worker: RefCell::new(Some(db::Worker::continuing(conn, c.raw_days, resume_id))),
        started: Cell::new(started),
        offset,
        epoch: now(),
        saving: Cell::new(false),
        clock: Cell::new(false),
        origin: Instant::now(),

        pending: Cell::new(false),

        sel: RefCell::new(Some(sel)),
        flow,
        numbers,
        displayed: Cell::new(None),
        hint,
        keyboard: RefCell::default(),
        showing_metrics: Cell::new(None),
        bar,
        count,
        lit: Cell::new(None),
        zen: Cell::new(false),
        zen_hint,
        keyboard_reveal,
        reset_pending: Cell::new(false),
        backpressure: Cell::new(false),
        chrome: chrome.iter().map(|w| w.downgrade()).collect(),
        bench,
        samples: RefCell::new(Vec::new()),
    });
    let weak = Rc::downgrade(&p);
    p.summary.connect_clicked(move |_| {
        if let Some(p) = weak.upgrade() {
            p.advance()
        }
    });
    ocean::attach(&p);
    p.new_game();
    p.rebuild();
    p.refresh();
    if mandatory {
        p.calibrate(draft);
    }
    if resumed {
        p.hint
            .set_text(c.t("Продолжайте с курсора", "Resume at the caret"));
    }
    let main = glib::MainLoop::new(None, false);
    let keys = gtk::EventControllerKey::new();
    // A held Space must not repeat into the first character after countdown.
    let held = Rc::new(RefCell::new(std::collections::HashSet::new()));
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let p = p.clone();
        let parent = win.downgrade();
        let held = held.clone();
        keys.connect_key_pressed(move |_, k, id, mods| {
            use glib::Propagation::*;
            let win = parent.upgrade().unwrap();
            if k == gdk::Key::F4 && mods.contains(gdk::ModifierType::ALT_MASK) {
                win.close();
                return Stop;
            }
            if let Some(i) = p.intro.borrow().as_ref() {
                if k == gdk::Key::Tab || k == gdk::Key::ISO_Left_Tab {
                    return Proceed;
                }
                return i.key(
                    &p,
                    typing::Key {
                        us: p.micros(),
                        physical: id,
                        logical: 0,
                        mods: 0,
                        ch: if k == gdk::Key::BackSpace {
                            Some('\x08')
                        } else {
                            k.to_unicode().filter(|c| !c.is_control())
                        },
                        up: false,
                    },
                );
            }
            if let Some(h) = p.hero.get().filter(|h| h.visible.get()) {
                return h.key(k, id, mods);
            }
            if let Some(audio) = p.audio.get()
                && p.stack.visible_child_name().as_deref() == Some("audio")
            {
                return audio.key(k, id, mods, false);
            }
            if !p.available() && p.area.has_focus() && k.to_unicode().is_some() {
                held.borrow_mut().insert(id);
            } else if p.available() && !held.borrow().is_empty() && held.borrow().contains(&id) {
                return Stop;
            }
            match k {
                gdk::Key::F2 => p.panel(Drawer::Settings),
                gdk::Key::F3 => p.panel(Drawer::Statistics),
                gdk::Key::F4 if !mods.contains(gdk::ModifierType::ALT_MASK) => {
                    p.panel(Drawer::Themes)
                }
                gdk::Key::F6 => p.panel(Drawer::Runs),
                gdk::Key::F9 => p.toggle_zen(),
                gdk::Key::F11 => p.fullscreen(),
                gdk::Key::Escape => p.close_panel(),

                _ if p.flow.panel.get().is_some() => return Proceed,
                gdk::Key::F5 => p.advance(),
                gdk::Key::Tab | gdk::Key::ISO_Left_Tab => return Proceed,
                _ if !p.area.has_focus()
                    || mods.intersects(
                        gdk::ModifierType::CONTROL_MASK
                            | gdk::ModifierType::ALT_MASK
                            | gdk::ModifierType::SUPER_MASK,
                    ) =>
                {
                    return Proceed;
                }
                gdk::Key::space if !p.available() => p.start_exam(),
                gdk::Key::Return | gdk::Key::KP_Enter
                    if p.available() || p.summary.is_visible() =>
                {
                    p.advance()
                }
                _ => p.key(k, id, mods, false),
            }
            Stop
        });
    }
    {
        let p = p.clone();
        keys.connect_key_released(move |_, k, id, m| {
            if let Some(i) = p.intro.borrow().as_ref() {
                i.key(
                    &p,
                    typing::Key {
                        us: p.micros(),
                        physical: id,
                        up: true,
                        ..Default::default()
                    },
                );
                return;
            }
            if let Some(h) = p.hero.get().filter(|h| h.visible.get()) {
                h.release(id);
                return;
            }
            if let Some(audio) = p.audio.get()
                && p.stack.visible_child_name().as_deref() == Some("audio")
            {
                let _ = audio.key(k, id, m, true);
                return;
            }
            if !held.borrow_mut().remove(&id) {
                p.key(k, id, m, true);
            }
        });
    }
    win.add_controller(keys);
    {
        let weak = Rc::downgrade(&p);
        p.area.connect_has_focus_notify(move |_| {
            if let Some(p) = weak.upgrade() {
                p.sync_gate()
            }
        });
    }
    let lock_notice = label(
        "Database busy · Saving will resume automatically. Close other database editors.",
        "warning",
    );
    lock_notice.set_visible(false);
    lock_notice.set_valign(gtk::Align::Start);
    lock_notice.set_wrap(true);
    surface.add_overlay(&lock_notice);
    let watch = {
        let weak = Rc::downgrade(&p);
        glib::timeout_add_seconds_local(1, move || {
            let Some(p) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            p.flush_courses();
            p.update_days(streak::Credit::Tick);
            p.flush_days();
            if p.backpressure.get() && !p.preparing.get() {
                p.flush(false);
            }
            let busy = p
                .worker
                .borrow()
                .as_ref()
                .is_some_and(db::Worker::waiting_for_lock);
            if busy && let Some(i) = p.intro.borrow().as_ref() {
                i.busy();
            }
            if lock_notice.is_visible() != busy {
                lock_notice.set_visible(busy);
            }
            glib::ControlFlow::Continue
        })
    };
    {
        let main = main.clone();
        let weak = Rc::downgrade(&p);
        win.connect_close_request(move |_| {
            if let Some(p) = weak.upgrade()
                && p.intro.borrow().is_none()
                && p.worker
                    .borrow()
                    .as_ref()
                    .is_some_and(db::Worker::waiting_for_lock)
            {
                p.busy(&main);
            } else {
                main.quit();
            }
            glib::Propagation::Stop
        });
    }
    let created = start.elapsed();
    win.present();
    if let Some(i) = p.intro.borrow().as_ref() {
        i.focus();
    } else {
        p.area.grab_focus();
    }
    p.sync_gate();
    let ready = start.elapsed();
    if bench {
        benchmark::schedule(main.clone(), p.clone(), start, created, ready);
    }
    if !mandatory && resumed && p.complete() {
        p.next();
    }
    if !bench {
        let updates = p.updates.clone();
        glib::idle_add_local_once(move || updates.check(false));
    }
    main.run();
    watch.remove();
    if let Some(a) = p.audio.get() {
        a.shutdown()
    }
    p.worker.borrow_mut().as_mut().unwrap().begin_shutdown();
    p.flush_courses();
    p.flush_days();
    if let Some(i) = p.intro.borrow().as_ref() {
        i.checkpoint(&p, true);
    }
    if bench && p.samples.borrow().is_empty() {
        return Err("Benchmark window not rendered".into());
    }
    if !p.preparing.get() {
        p.flush(true);
    }
    let saved = p.worker.take().unwrap().close();
    if p.revision.get() > 0 {
        let mut last = p.save_version.lock().unwrap();
        *last = u64::MAX;
        p.disk_config().save()?;
    }
    win.destroy();
    gtk::style_context_remove_provider_for_display(&gdk::Display::default().unwrap(), &p.provider);
    saved?;
    if p.updates.restart.get() {
        use std::os::unix::process::CommandExt;
        return Err(
            std::process::Command::new(octotype_desktop::updater::INSTALLED)
                .exec()
                .into(),
        );
    }
    Ok(())
}
fn main() -> Result<()> {
    start_app().map_err(|error| {
        if db::is_locked(error.as_ref()) {
            "OctoType could not access the database. Close other database editors and retry. The latest changes may not have been saved.".into()
        } else {
            error
        }
    })
}

fn start_app() -> Result<()> {
    let start = Instant::now();
    let args: Vec<_> = env::args().collect();
    let bench = args.get(1).is_some_and(|s| s == "--benchmark");
    let _isolation = if bench {
        Some(config::isolate()?)
    } else {
        None
    };
    // Exports and backups do not own an active exercise.
    let _training = args
        .get(1)
        .is_none()
        .then(config::lock_training)
        .transpose()?;
    let c = Config::load()?;
    if let Some(cmd) = args.get(1)
        && !bench
    {
        let db = db::open(&dir("DATA").join("octotype.db"), c.full_sync)?;
        match cmd.as_str() {
            "--export" => db::export(&db, &mut std::io::stdout())?,
            "--backup" => db::backup(
                &db,
                Path::new(args.get(2).ok_or("provide backup filename")?),
            )?,
            _ => return Err("usage: octotype [--export | --backup FILE]".into()),
        }
        return Ok(());
    }
    glib::set_prgname(Some("io.github.Russian1am.OctoType"));
    gtk::init().map_err(|_| "Нет графической сессии. Check DISPLAY or WAYLAND_DISPLAY.")?;
    glib::set_application_name("OctoType");
    let theme = gtk::IconTheme::for_display(&gdk::Display::default().unwrap());
    theme.add_search_path("assets/icons");
    run(c, start, bench)
}
