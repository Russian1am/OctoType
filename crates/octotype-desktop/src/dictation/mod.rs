//! Independent page and language sessions. A suspended exercise never replaces
//! the normal practice checkpoint, calibration or learner history.
use super::*;
use octotype_desktop::audio::Worker;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::rc::Weak;
use std::sync::mpsc::TrySendError;
mod round;
mod view;
use round::Round;
use view::View;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    ru: bool,
    voice: u8,
    volume: u16,
    speed: u16,
    words: usize,
    style: usize,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            ru: false,
            voice: 0,
            volume: 100,
            speed: 100,
            words: 25,
            style: 0,
        }
    }
}
impl Settings {
    pub fn normalize(&mut self) {
        self.voice = self.voice.min(1);
        self.volume = self.volume.min(200);
        self.speed = self.speed.clamp(50, 200);
        self.style = self.style.min(2);
        if ![10, 25, 50, 100].contains(&self.words) {
            self.words = 25
        }
    }
    fn language(self) -> &'static str {
        if self.ru { "ru" } else { "en" }
    }
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Phase {
    #[default]
    Checking,
    Missing,
    Paused,
    Downloading,
    Loading,
    Ready,
    Sleeping,
    Failed,
    Removing,
}
#[derive(Default)]
struct Channel {
    worker: Option<Worker>,
    queued: VecDeque<Value>,
    phase: Phase,
    installed: bool,
    progress: String,
    rate_mb: f64,
    download_mb: f64,
    python: Option<String>,
    fraction: f64,
    error: String,
    round: Option<Round>,
    original: String,
    generating: bool,
    level: f64,
    playing: bool,
    preparing: bool,
    suspended: bool,
    serial: u64,
    version: u64,
}
impl Channel {
    fn connect(&mut self, opts: Settings) {
        self.phase = Phase::Checking;
        self.error.clear();
        self.queued.clear();
        self.worker = Some(Worker::spawn(dir("DATA").join("voices"), opts.language()));
    }
    fn send(&mut self, v: Value) {
        if v["cmd"] == "volume"
            && self
                .queued
                .back()
                .is_some_and(|prev| prev["cmd"] == "volume")
        {
            self.queued.pop_back();
        }
        self.queued.push_back(v);
        self.flush();
    }
    fn flush(&mut self) {
        let Some(w) = &self.worker else { return };
        while let Some(v) = self.queued.pop_front() {
            match w.send(v) {
                Ok(()) => (),
                Err(TrySendError::Full(v)) => {
                    self.queued.push_front(v);
                    break;
                }
                Err(TrySendError::Disconnected(_)) => break,
            }
        }
    }
    fn active(&self) -> bool {
        self.round.as_ref().is_some_and(|r| !r.done())
    }
    fn can_start_with_enter(&self) -> bool {
        // The last character submits the clip. A trailing Enter must leave
        // review results on screen until the user chooses an action.
        self.round.as_ref().is_none_or(|r| r.done() && !r.review)
    }
    fn plan(&mut self, opts: Settings, completed: Option<bool>) {
        if let Some(r) = &self.round {
            self.send(r.plan(opts, self.version, completed));
        }
    }
    fn reset(&mut self) {
        self.round = None;
        self.original.clear();
        self.playing = false;
        self.level = 0.;
        self.generating = false;
        self.serial += 1;
        self.preparing = false;
        self.send(json!({"cmd":"reset"}));
    }
    fn focus(&mut self, active: bool, us: u64) {
        if let Some(r) = self.round.as_mut().filter(|r| !r.done()) {
            if !active {
                r.pause(us)
            } else if r.enabled && self.phase == Phase::Ready {
                r.session.start_clock(us)
            }
        }
        if self.worker.is_some() {
            self.send(json!({"cmd":"focus","value":active}))
        }
    }
    fn poll(&mut self, opts: Settings, us: u64, focused: bool) -> bool {
        self.flush();
        let mut dirty = false;
        while let Some(msg) = self.worker.as_ref().and_then(|w| w.events.try_recv().ok()) {
            if msg["round"]
                .as_u64()
                .is_some_and(|id| self.round.as_ref().is_none_or(|r| r.id != id))
            {
                continue;
            }
            // The waveform samples the latest level independently. Only a
            // playback transition changes the toolbar or the status text.
            if msg["event"] == "level" {
                self.level = msg["level"].as_f64().unwrap_or_default();
                let playing = msg["active"] == true;
                dirty |= self.playing != playing;
                self.playing = playing;
                continue;
            }
            dirty = true;
            match msg["event"].as_str().unwrap_or_default() {
                "state" => {
                    if let Some(value) = msg.get("python") {
                        self.python = value.as_str().map(str::to_owned);
                    }
                    if let Some(total) = msg["total"].as_f64() {
                        self.download_mb = total / 1e6;
                        self.fraction = msg["done"].as_f64().unwrap_or_default() / total.max(1.);
                    }
                    self.phase = match msg["state"].as_str().unwrap_or_default() {
                        "Loading" => {
                            self.installed = true;
                            Phase::Loading
                        }
                        "Preparing" => Phase::Downloading,
                        "Paused" => Phase::Paused,
                        _ => {
                            self.installed = false;
                            Phase::Missing
                        }
                    };
                }
                "download" => {
                    self.phase = Phase::Downloading;
                    let done = msg["done"].as_f64().unwrap_or_default();
                    let total = msg["total"].as_f64().unwrap_or_default();
                    let rate = msg["rate"].as_f64().unwrap_or_default();
                    self.fraction = done / total.max(1.);
                    let state = match msg["state"].as_str().unwrap_or_default() {
                        "Waiting for connection" => "Offline · saved · retrying",
                        other => other,
                    };
                    self.progress = state.to_owned();
                    self.download_mb = total / 1e6;
                    self.rate_mb = rate / 1e6;
                }
                "ready" => {
                    self.installed = true;
                    self.phase = Phase::Ready;
                    self.python = None;
                    self.error.clear();
                    self.send(json!({"cmd":"volume","value":opts.volume}));
                    self.focus(focused, us);
                    if self.active() {
                        self.version += 1;
                        self.plan(opts, None);
                        if self.round.as_ref().is_some_and(|r| r.enabled) {
                            self.send(json!({"cmd":"replay"}));
                        }
                    }
                }
                "unloaded" => {
                    self.phase = Phase::Sleeping;
                    self.suspended = false;
                }
                "closed" => {
                    self.suspended = false;
                    self.worker.take();
                    if self.active() {
                        self.focus(false, us);
                        self.error = "Audio worker stopped · restart this round".to_owned();
                        self.phase = Phase::Failed;
                    }
                    if !matches!(self.phase, Phase::Missing | Phase::Sleeping | Phase::Failed) {
                        self.phase = Phase::Failed;
                        self.error = "Audio worker stopped. Reload the model.".into();
                    }
                }
                "error" => {
                    self.suspended = false;
                    self.phase = Phase::Failed;
                    self.installed = msg["installed"].as_bool().unwrap_or(self.installed);
                    self.error = msg["text"]
                        .as_str()
                        .unwrap_or("Audio engine error")
                        .to_owned();
                    self.generating = false;
                    self.playing = false;
                    self.focus(false, us);
                }
                "generating" | "generated" => {
                    if msg["version"] == self.version {
                        self.generating = msg["event"] == "generating"
                    }
                }
                "playing" => {
                    if let Some(r) = self.round.as_mut()
                        && let Some(part) = r.phrases.get_mut(r.at)
                        && msg["index"] == part.id
                    {
                        r.enabled = true;
                        part.recording.get_or_insert((
                            self.version,
                            msg["speaker"].as_u64().unwrap_or_default(),
                            msg["rate"].as_u64().unwrap_or_default(),
                        ));
                        if focused {
                            r.session.start_clock(us)
                        }
                    }
                }
                _ => (),
            }
        }
        dirty
    }
}
pub struct Audio {
    owner: Weak<Practice>,
    channels: [RefCell<Channel>; 2],
    opts: Cell<Settings>,
    view: View,
    visible: Cell<bool>,
    focused: Cell<bool>,
    last_clock: Cell<u64>,
    polling: Cell<bool>,
}
impl Practice {
    pub fn listen(self: &Rc<Self>) {
        self.close_panel();
        let audio = self.audio.get_or_init(|| Audio::build(self));
        self.stack.set_visible_child_name("audio");
        audio.visible.set(true);
        if !audio.polling.get() {
            audio.schedule()
        }
        audio.enter();
        self.sync_gate();
    }
    pub fn exit_audio(&self) {
        if let Some(a) = self.audio.get()
            && a.visible.replace(false)
        {
            a.leave();
            self.stack.set_visible_child_name("practice");
            self.area.grab_focus();
            self.sync_gate();
        }
    }
}
impl Audio {
    fn channel(&self) -> &RefCell<Channel> {
        &self.channels[self.opts.get().ru as usize]
    }
    fn us(&self) -> u64 {
        self.owner.upgrade().map_or(0, |p| p.micros())
    }
    fn build(p: &Rc<Practice>) -> Rc<Self> {
        let opts = p.config.borrow().audio;
        let a = Rc::new(Self {
            owner: Rc::downgrade(p),
            channels: Default::default(),
            opts: Cell::new(opts),
            view: View::new(p, opts),
            visible: Cell::new(false),
            focused: Cell::new(true),
            last_clock: Cell::new(0),
            polling: Cell::new(false),
        });
        a.bind();
        let weak = Rc::downgrade(&a);
        p.win.upgrade().unwrap().connect_is_active_notify(move |w| {
            if let Some(a) = weak.upgrade() {
                a.focused.set(w.is_active());
                if a.visible.get() {
                    a.channel().borrow_mut().focus(w.is_active(), a.us());
                    a.refresh();
                }
            }
        });
        a
    }
    fn schedule(self: &Rc<Self>) {
        if !self.visible.get() && self.channels.iter().all(|c| c.borrow().worker.is_none()) {
            self.polling.set(false);
            return;
        }
        self.polling.set(true);
        let weak = Rc::downgrade(self);
        let fast = self.visible.get() && {
            let c = self.channel().borrow();
            c.active() || c.phase == Phase::Loading
        };
        glib::timeout_add_local_once(
            Duration::from_millis(if fast { 16 } else { 120 }),
            move || {
                let Some(a) = weak.upgrade() else { return };
                let us = a.us();
                let opts = a.opts.get();
                let mut dirty = false;
                for (i, c) in a.channels.iter().enumerate() {
                    let mut c = c.borrow_mut();
                    let selected = i == opts.ru as usize;
                    dirty |= c.poll(opts, us, selected && a.visible.get() && a.focused.get());
                    if !a.visible.get() && c.phase == Phase::Ready {
                        *c = Channel::default();
                    }
                    if selected && a.visible.get() {
                        if let Some(r) = c.round.as_mut()
                            && r.enabled
                            && r.alt.reveal(us)
                        {
                            r.hints += 1;
                            dirty = true;
                        }
                        if c.active() && us - a.last_clock.get() > 200_000 {
                            a.last_clock.set(us);
                            dirty = true
                        }
                    }
                }
                if dirty {
                    a.refresh()
                }
                if a.visible.get() {
                    a.animate()
                }
                a.schedule();
            },
        );
    }
    fn enter(&self) {
        if let Some(p) = self.owner.upgrade() {
            self.view
                .colors
                .replace(palette::resolved(&p.config.borrow()));
        }
        let opts = self.opts.get();
        let mut c = self.channel().borrow_mut();
        if c.worker.is_none() {
            c.round = None;
            c.connect(opts)
        } else if c.phase == Phase::Ready {
            c.focus(self.focused.get(), self.us());
        } else if c.phase == Phase::Sleeping && !c.suspended {
            c.phase = Phase::Loading;
            c.send(json!({"cmd":"init"}))
        }
        drop(c);
        self.view.editor.grab_focus();
        self.refresh();
    }
    fn leave(&self) {
        for c in &self.channels {
            let mut c = c.borrow_mut();
            if c.round.is_some() {
                c.reset()
            }
            if !matches!(
                c.phase,
                Phase::Downloading | Phase::Paused | Phase::Removing
            ) {
                c.worker.take();
                *c = Channel::default();
            }
        }
        self.refresh();
    }
    pub fn shutdown(&self) {
        for slot in &self.channels {
            if let Some(w) = slot.borrow_mut().worker.take() {
                w.shutdown()
            }
        }
    }
    fn settings(&self, edit: impl FnOnce(&mut Settings)) {
        let old = self.opts.get();
        let mut opts = old;
        edit(&mut opts);
        if let Some(p) = self.owner.upgrade() {
            p.config.borrow_mut().audio = opts;
            p.persist()
        }
        if old.ru != opts.ru {
            let mut c = self.channel().borrow_mut();
            if c.round.is_some() && c.worker.is_some() && c.phase != Phase::Sleeping {
                c.focus(false, self.us());
                c.suspended = true;
                c.send(json!({"cmd":"suspend"}));
            } else if c.round.is_none() {
                *c = Channel::default();
            }
            drop(c);
            self.opts.set(opts);
            self.enter();
            return;
        }
        self.opts.set(opts);
        let mut c = self.channel().borrow_mut();
        if old.volume != opts.volume && c.worker.is_some() {
            c.send(json!({"cmd":"volume","value":opts.volume}))
        }
        if old.voice != opts.voice || old.speed != opts.speed {
            c.version += 1;
            if c.active() && c.phase == Phase::Ready {
                c.plan(opts, None)
            }
        }
        drop(c);
        self.refresh();
    }
    fn start(self: &Rc<Self>, review: bool) {
        let opts = self.opts.get();
        let mut c = self.channel().borrow_mut();
        if c.phase != Phase::Ready || c.preparing {
            return;
        }
        if review {
            let Some(r) = &c.round else { return };
            let parts = r.mistakes();
            if parts.is_empty() || !r.done() {
                return;
            }
            c.serial += 1;
            c.round = Some(Round::new(c.serial, parts, opts.ru, true));
            c.plan(opts, None);
        } else {
            c.reset();
            c.preparing = true;
            c.version += 1;
            let id = c.serial;
            let seed = self.us() ^ now() as u64;
            let weak = Rc::downgrade(self);
            let task = gtk::gio::spawn_blocking(move || {
                let mut selector = Selector::new(lesson::corpus(opts.ru), seed);
                selector.limit = 1000;
                selector.mode = Mode::Practice;
                let text = selector.block(&Default::default(), now(), opts.words);
                round::split(&text)
            });
            glib::spawn_future_local(async move {
                let result = task.await;
                let Some(a) = weak.upgrade() else { return };
                let mut c = a.channel().borrow_mut();
                if !c.preparing || c.serial != id || opts.ru != a.opts.get().ru {
                    return;
                }
                c.preparing = false;
                if let Ok(parts) = result
                    && parts.iter().map(|p| p.words.len()).sum::<usize>() == opts.words
                {
                    c.round = Some(Round::new(id, parts, opts.ru, false));
                    c.plan(a.opts.get(), None);
                } else {
                    c.error = "Could not create a lesson. Check the word list.".into();
                    c.phase = Phase::Failed
                }
                drop(c);
                a.refresh();
            });
        }
        drop(c);
        self.view.editor.grab_focus();
        self.refresh();
    }
    pub fn key(
        self: &Rc<Self>,
        k: gdk::Key,
        id: u32,
        mods: gdk::ModifierType,
        up: bool,
    ) -> glib::Propagation {
        use glib::Propagation::*;
        if !up && let Some(p) = self.owner.upgrade() {
            if k == gdk::Key::Escape {
                p.exit_audio();
                return Stop;
            }
            if k == gdk::Key::F11 {
                p.fullscreen();
                return Stop;
            }
        }
        let us = self.us();
        let mut c = self.channel().borrow_mut();
        if c.phase != Phase::Ready {
            return Proceed;
        }
        if !c.active() {
            if !up
                && (k == gdk::Key::Return || k == gdk::Key::KP_Enter)
                && self.view.editor.has_focus()
            {
                if c.can_start_with_enter() {
                    drop(c);
                    self.start(false);
                }
                return Stop;
            }
            return Proceed;
        }
        let r = c.round.as_mut().unwrap();
        if !r.enabled {
            return Stop;
        }
        let alt = matches!(k, gdk::Key::Alt_L | gdk::Key::Alt_R);
        let system =
            mods.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SUPER_MASK);
        if alt && !system {
            if !up {
                r.alt.press(id, us)
            } else if r.alt.release(id, us) {
                r.replays += 1;
                c.send(json!({"cmd":"replay"}))
            }
        } else if !up && (system || mods.contains(gdk::ModifierType::ALT_MASK)) {
            r.alt = Default::default();
            drop(c);
            self.refresh();
            return Proceed;
        } else {
            let ch = if k == gdk::Key::BackSpace {
                Some('\x08')
            } else {
                k.to_unicode().filter(|ch| !ch.is_control())
            };
            if !up && ch.is_none() {
                return Proceed;
            }
            let key = Key {
                ch,
                physical: id,
                us,
                up,
                ..Default::default()
            };
            if let Some(bad) = r.input(key) {
                if r.done()
                    && let Some(p) = self.owner.upgrade()
                {
                    p.update_days(streak::Credit::Finish);
                    p.flush_days();
                }
                if r.done() && !r.review {
                    c.original = r.summary()
                }
                c.level = 0.;
                c.playing = false;
                c.plan(self.opts.get(), Some(bad));
            } else if up {
                // Hold/rollover have been recorded. No visible text changed.
                return Stop;
            }
        }
        drop(c);
        self.refresh();
        Stop
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_clip(round: &mut Round, text: &str) -> bool {
        round.enabled = true;
        let mut result = None;
        for ch in text.chars() {
            assert!(result.is_none());
            result = round.input(Key {
                ch: Some(ch),
                us: round.session.m.pos as u64 + 1,
                physical: round.session.m.pos as u32,
                ..Default::default()
            });
        }
        result.unwrap()
    }

    #[test]
    fn review_ends_at_last_missed_clip_and_enter_keeps_results() {
        let opts = Settings::default();
        let mut c = Channel::default();
        assert!(c.can_start_with_enter());
        let mut original = Round::new(1, round::split("a b c d e f g h i"), false, false);
        assert!(!type_clip(&mut original, "a b c"));
        assert!(type_clip(&mut original, "x e f"));
        assert!(!type_clip(&mut original, "g h i"));
        let missed = original.mistakes();
        c.round = Some(original);
        assert!(c.can_start_with_enter());

        for answer in ["d e f", "x e f"] {
            c.round = Some(Round::new(2, missed.clone(), false, true));
            c.plan(opts, None);
            assert_eq!(c.queued.pop_front().unwrap()["plan"], json!([[1, "d e f"]]));
            let review = c.round.as_mut().unwrap();
            let bad = type_clip(review, answer);
            assert_eq!(review.mistakes().len(), usize::from(answer == "x e f"));
            c.plan(opts, Some(bad));
            let end = c.queued.pop_front().unwrap();
            assert_eq!(end["completed"], 1);
            assert_eq!(end["plan"], json!([]));
            assert!(!c.active());
            assert!(!c.can_start_with_enter());
        }
    }
}
