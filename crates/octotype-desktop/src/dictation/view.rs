use super::*;
use gtk::Align;
mod paint;

pub(super) struct View {
    chooser: RefCell<Option<gtk::FileChooserNative>>,
    language: gtk::Button,
    voice: gtk::Button,
    words: gtk::Button,
    style: gtk::Button,
    volume: gtk::Scale,
    speed: gtk::Scale,
    primary: gtk::Button,
    import: gtk::Button,
    remove: gtk::Button,
    finish: gtk::Button,
    review: gtk::Button,
    status: gtk::Label,
    metrics: gtk::Label,
    hint: gtk::Label,
    results: gtk::Label,
    pub editor: gtk::DrawingArea,
    wave: gtk::DrawingArea,
    bar: gtk::ProgressBar,
    transfer: DownloadPanel,
    scroll: Cell<f64>,
    target: Cell<f64>,
    amplitude: Cell<f64>,
    history: RefCell<VecDeque<f64>>,
    pub colors: RefCell<Vec<gdk::RGBA>>,
}
fn row() -> Panel {
    let b = Panel::new(Horizontal, 8);
    b.set_halign(Align::Center);
    b
}
fn tool(name: &str, tip: &str) -> gtk::Button {
    let b = button(name);
    b.add_css_class("tool");
    b.set_tooltip_text(Some(tip));
    b.set_focus_on_click(false);
    b
}
struct DownloadPanel {
    panel: Panel,
    title: gtk::Label,
    details: gtk::Label,
    bar: gtk::ProgressBar,
    pause: gtk::Button,
    cancel: gtk::Button,
}
impl DownloadPanel {
    fn new() -> Self {
        let panel = Panel::new(Vertical, 6);
        panel.add_css_class("transfer");
        panel.set_size_request(336, 124);
        panel.set_halign(Align::End);
        panel.set_valign(Align::End);
        panel.set_margin_end(12);
        panel.set_margin_bottom(12);
        // Keep the natural requisition independent of the status and digits.
        let title = label("", "tag");
        let details = label("", "dim");
        for text in [&title, &details] {
            text.set_single_line_mode(true);
            text.set_xalign(0.);
            text.set_ellipsize(gtk::pango::EllipsizeMode::End);
            text.set_max_width_chars(1);
        }
        let bar = gtk::ProgressBar::new();
        let pause = tool("Pause", "Pause or resume the transfer");
        pause.set_width_request(90);
        let cancel = tool("Cancel", "Discard partial download");
        let line = row();
        line.append(&pause);
        line.append(&cancel);
        panel.append(&title);
        panel.append(&details);
        panel.append(&bar);
        panel.append(&line);
        panel.set_visible(false);
        Self {
            panel,
            title,
            details,
            bar,
            pause,
            cancel,
        }
    }
    fn update(&self, name: &str, c: &Channel) {
        let paused = c.phase == Phase::Paused;
        let visible = paused || c.phase == Phase::Downloading;
        self.panel.set_visible(visible);
        if !visible {
            return;
        }
        let fraction = c.fraction.clamp(0., 1.);
        let state = if paused { "Paused" } else { &c.progress };
        let title = format!("{name} · {state}");
        set_changed(&self.title, &title);
        self.title.set_tooltip_text(Some(&title));
        let mut line = format!(
            "{:.0}%   ·   {:.1} / {:.1} MB",
            fraction * 100.,
            fraction * c.download_mb,
            c.download_mb
        );
        if !paused {
            line.push_str(&format!("   ·   {:.1} MB/s", c.rate_mb));
        }
        set_changed(&self.details, &line);
        self.bar.set_fraction(fraction);
        self.pause
            .set_label(if paused { "Resume" } else { "Pause" });
    }
}

#[gtk::test]
#[ignore = "requires GTK with a display"]
fn download_size_does_not_depend_on_progress() {
    let v = DownloadPanel::new();
    let mut baseline = None;
    for (phase, state, fraction) in [
        (Phase::Downloading, "Preparing", 0.),
        (Phase::Downloading, "Downloading", 0.999),
        (
            Phase::Downloading,
            "Server cannot resume · restarting this file",
            0.42,
        ),
        (Phase::Paused, "", 0.42),
        (Phase::Downloading, "Installing", 1.),
    ] {
        let c = Channel {
            phase,
            progress: state.into(),
            fraction,
            download_mb: 68.,
            rate_mb: 123.4,
            ..Default::default()
        };
        v.update("Python 3.14", &c);
        let w = v.panel.measure(Horizontal, -1).1;
        let h = v.panel.measure(Vertical, w).1;
        assert_eq!(*(baseline.get_or_insert((w, h))), (w, h));
    }
}

fn slider(parent: &Panel, title: &str, min: f64, value: u16) -> gtk::Scale {
    let b = gtk::MenuButton::builder().label(title).build();
    b.add_css_class("parameter");
    let pop = gtk::Popover::new();
    let box_ = Panel::new(Vertical, 8);
    let scale = gtk::Scale::with_range(Horizontal, min, 200., 5.);
    scale.set_width_request(215);
    scale.set_value(value.into());
    scale.add_mark(100., gtk::PositionType::Bottom, None);
    box_.append(&label(title, "dim"));
    box_.append(&scale);
    pop.set_child(Some(&box_));
    b.set_popover(Some(&pop));
    parent.append(&b);
    let weak = b.downgrade();
    let update = move |s: &gtk::Scale| {
        if let Some(b) = weak.upgrade() {
            b.set_label(&if min == 0. {
                format!("Volume {:.0}%", s.value())
            } else {
                format!("{:.2}×", s.value() / 100.)
            });
        }
    };
    update(&scale);
    scale.connect_value_changed(update);
    scale
}
impl View {
    pub fn new(p: &Rc<Practice>, opts: Settings) -> Self {
        let page = Panel::new(Vertical, 10);
        page.set_margin_top(22);
        page.set_margin_bottom(16);
        let head = row();
        let logo = gtk::Image::from_icon_name("io.github.Russian1am.OctoType");
        logo.set_pixel_size(39);
        head.append(&p.badge());
        head.append(&logo);
        head.append(&label("OctoType", "brand"));
        head.append(&label(" /  Audio", "audioTitle"));
        let back = toolbar::icon("go-previous-symbolic", "Back · Esc");
        let weak = Rc::downgrade(p);
        back.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.exit_audio()
            }
        });
        head.append(&back);
        page.append(&head);
        let controls = Panel::new(Vertical, 10);
        controls.append(&toolbar::make_deck(p, true));
        let strip = toolbar::strip();
        let language = tool("", "Switch model · keeps each language’s round");
        language.add_css_class("selected");
        let voice = tool("", "Switch voice for upcoming clips");
        let words = tool("", "Round length · 10 / 25 / 50 / 100");
        let style = tool("", "Editor · Code / Line / Classic");
        strip.append(&language);
        strip.append(&voice);
        let volume = slider(&strip, "Volume · 0–200%", 0., opts.volume);
        let speed = slider(&strip, "Speech rate · 0.5–2×", 50., opts.speed);
        strip.append(&gtk::Separator::new(Vertical));
        strip.append(&words);
        strip.append(&style);
        let remove = toolbar::icon("user-trash-symbolic", "Remove this voice and its runtime");
        strip.append(&remove);
        controls.append(&strip);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&controls)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .hscrollbar_policy(gtk::PolicyType::Automatic)
            .build();
        page.append(&scroll);
        let body = Panel::new(Vertical, 8);
        body.set_margin_start(34);
        body.set_margin_end(34);
        page.append(&body);
        let metrics = label("", "number");
        metrics.set_margin_top(12);
        metrics.set_ellipsize(gtk::pango::EllipsizeMode::End);
        body.append(&metrics);
        let wave = gtk::DrawingArea::new();
        wave.set_content_height(72);
        body.append(&wave);
        let status = label("", "dim");
        status.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        body.append(&status);
        let hint = label("", "audioHint");
        hint.set_height_request(50);
        hint.set_wrap(true);
        hint.set_lines(2);
        hint.set_justify(gtk::Justification::Center);
        body.append(&hint);
        let center = gtk::Overlay::new();
        let editor = gtk::DrawingArea::new();
        editor.set_vexpand(true);
        editor.set_focusable(true);
        editor.set_content_height(90);
        let click = gtk::GestureClick::new();
        let weak = editor.downgrade();
        click.connect_pressed(move |_, _, _, _| {
            if let Some(w) = weak.upgrade() {
                w.grab_focus();
            }
        });
        editor.add_controller(click);
        center.set_child(Some(&editor));
        let results = label("", "results");
        results.set_halign(Align::Center);
        results.set_valign(Align::Center);
        results.set_justify(gtk::Justification::Center);
        results.set_wrap(true);
        let result_scroll = gtk::ScrolledWindow::builder()
            .child(&results)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        result_scroll.set_can_target(true);
        center.add_overlay(&result_scroll);
        body.append(&center);
        let actions = row();
        let primary = button("Start");
        primary.add_css_class("primary");
        let import = button("Import ZIP");
        import.set_tooltip_text(Some(
            "Use local model files. Runtime packages still require internet on first install.",
        ));
        let finish = button("Finish");
        let review = button("Review mistakes");
        for b in [&primary, &import, &review, &finish] {
            b.set_focus_on_click(false);
            actions.append(b)
        }
        body.append(&actions);
        let bar = gtk::ProgressBar::new();
        bar.set_margin_top(7);
        body.append(&bar);
        let hints = row();
        for (key, text) in [
            ("Alt", "Replay"),
            ("Hold Alt", "Show text"),
            ("Esc", "Back"),
        ] {
            hints.append(&label(key, "hotkey"));
            hints.append(&label(text, "dim"));
        }
        body.append(&hints);
        p.stack.add_named(&page, Some("audio"));
        let transfer = DownloadPanel::new();
        p.surface.add_overlay(&transfer.panel);
        Self {
            chooser: Default::default(),
            language,
            voice,
            words,
            style,
            volume,
            speed,
            primary,
            import,
            remove,
            finish,
            review,
            status,
            metrics,
            hint,
            results,
            editor,
            wave,
            bar,
            transfer,
            scroll: Cell::default(),
            target: Cell::default(),
            amplitude: Cell::default(),
            history: Default::default(),
            colors: Default::default(),
        }
    }
}
impl Audio {
    fn click(self: &Rc<Self>, b: &gtk::Button, f: impl Fn(&Rc<Self>) + 'static) {
        let weak = Rc::downgrade(self);
        b.connect_clicked(move |_| {
            if let Some(a) = weak.upgrade() {
                f(&a)
            }
        });
    }
    pub(super) fn bind(self: &Rc<Self>) {
        let v = &self.view;
        self.click(&v.language, |a| a.settings(|s| s.ru = !s.ru));
        self.click(&v.voice, |a| a.settings(|s| s.voice ^= 1));
        self.click(&v.style, |a| {
            a.view.scroll.set(0.);
            a.settings(|s| s.style = (s.style + 1) % 3)
        });
        self.click(&v.words, |a| {
            a.settings(|s| {
                s.words = match s.words {
                    10 => 25,
                    25 => 50,
                    50 => 100,
                    _ => 10,
                }
            })
        });
        for (scale, volume) in [(&v.volume, true), (&v.speed, false)] {
            let weak = Rc::downgrade(self);
            scale.connect_value_changed(move |s| {
                if let Some(a) = weak.upgrade() {
                    let n = s.value().round() as u16;
                    a.settings(|o| if volume { o.volume = n } else { o.speed = n });
                }
            });
        }
        self.click(&v.primary, |a| {
            let phase = a.channel().borrow().phase;
            match phase {
                Phase::Ready => a.start(false),
                Phase::Sleeping => a.enter(),
                Phase::Failed => {
                    let mut c = a.channel().borrow_mut();
                    if !c.installed && c.worker.is_some() {
                        drop(c);
                        a.download(None);
                    } else if c.active() && c.worker.is_some() {
                        c.phase = Phase::Ready;
                        c.focus(a.focused.get(), a.us());
                        c.send(json!({"cmd":"retry"}));
                    } else {
                        c.reset();
                        c.connect(a.opts.get())
                    }
                }
                Phase::Missing | Phase::Paused => a.download(None),
                _ => (),
            }
            a.refresh()
        });
        self.click(&v.finish, |a| {
            a.channel().borrow_mut().reset();
            a.refresh();
            a.view.editor.grab_focus();
        });
        self.click(&v.review, |a| a.start(true));
        self.click(&v.remove, |a| {
            let mut c = a.channel().borrow_mut();
            if !c.active() {
                c.reset();
                if c.worker.is_none() {
                    c.connect(a.opts.get())
                }
                c.phase = Phase::Removing;
                c.send(json!({"cmd":"delete"}));
            }
            drop(c);
            a.refresh();
        });
        self.click(&v.import, |a| {
            let Some(w) = a.owner.upgrade().and_then(|p| p.win.upgrade()) else {
                return;
            };
            let dialog = gtk::FileChooserNative::new(
                Some("Import tiny-voca ZIP"),
                Some(&w),
                gtk::FileChooserAction::Open,
                Some("Install"),
                Some("Cancel"),
            );
            let weak = Rc::downgrade(a);
            dialog.connect_response(move |d, response| {
                if response == gtk::ResponseType::Accept
                    && let Some(a) = weak.upgrade()
                    && let Some(file) = d.file().and_then(|f| f.path())
                {
                    a.download(Some(file))
                }
                d.destroy();
                if let Some(a) = weak.upgrade() {
                    a.view.chooser.take();
                }
            });
            dialog.show();
            a.view.chooser.replace(Some(dialog));
        });
        self.click(&v.transfer.pause, |a| {
            if a.channel().borrow().phase == Phase::Paused {
                a.download(None)
            } else {
                a.channel().borrow_mut().send(json!({"cmd":"pause"}))
            }
        });
        self.click(&v.transfer.cancel, |a| {
            a.channel().borrow_mut().send(json!({"cmd":"cancel"}))
        });
        self.paint();
    }
    fn download(&self, path: Option<std::path::PathBuf>) {
        let mut c = self.channel().borrow_mut();
        if c.worker.is_none() {
            c.connect(self.opts.get())
        }
        c.phase = Phase::Downloading;
        c.progress = "Preparing".into();
        c.rate_mb = 0.;
        c.send(json!({"cmd":"download","archive":path}));
        drop(c);
        self.refresh();
    }
    pub(super) fn refresh(&self) {
        let opts = self.opts.get();
        let c = self.channel().borrow();
        let v = &self.view;
        let phase = c.phase;
        let name = if opts.ru { "Russian" } else { "English" };
        let bootstrap = c.python.is_some();
        v.transfer
            .update(if bootstrap { "Python 3.14" } else { name }, &c);
        if !self.visible.get() {
            return;
        }
        let active = c.active();
        if !active {
            v.scroll.set(0.);
            v.target.set(0.);
            v.amplitude.set(0.);
            v.history.borrow_mut().clear();
        }
        let finished = c.round.is_some() && !active;
        let ready = phase == Phase::Ready;
        let review = c.round.as_ref().is_some_and(|r| r.review);
        let waiting = matches!(
            phase,
            Phase::Checking | Phase::Loading | Phase::Removing | Phase::Downloading
        ) || c.preparing;
        v.language.set_label(name);
        let can_switch = !waiting || (phase == Phase::Loading && c.round.is_none());
        v.language
            .set_sensitive(can_switch && !self.channels[(!opts.ru) as usize].borrow().suspended);
        v.voice
            .set_label(if opts.voice == 0 { "Female" } else { "Male" });
        v.voice.set_sensitive(!review || finished);
        v.words.set_label(&format!("{} words", opts.words));
        v.words.set_sensitive(!active && !c.preparing);
        v.style.set_label(["Code", "Line", "Classic"][opts.style]);
        v.remove.set_visible(c.installed);
        v.remove.set_sensitive(!active && !waiting && !finished);
        v.import.set_visible(
            !bootstrap
                && (matches!(phase, Phase::Missing | Phase::Paused)
                    || phase == Phase::Failed && !c.installed && c.worker.is_some()),
        );
        v.primary.set_label(match phase {
            Phase::Missing if bootstrap => "Install Python 3.14",
            Phase::Missing => "Download model",
            Phase::Paused => "Resume",
            Phase::Sleeping => "Load model",
            Phase::Failed => "Retry",
            Phase::Ready if finished => "New round",
            Phase::Ready if !c.preparing => "Start",
            _ => "Preparing…",
        });
        v.primary
            .set_visible(!active || matches!(phase, Phase::Failed | Phase::Sleeping));
        v.primary.set_sensitive(!waiting);
        v.finish.set_visible(c.round.is_some());
        v.finish
            .set_label(if active { "End round" } else { "Finish" });
        v.review
            .set_visible(finished && c.round.as_ref().is_some_and(|r| r.missed > 0));
        v.review.set_sensitive(ready);
        let status = match phase {
            Phase::Checking => "Checking voice files…",
            Phase::Missing if bootstrap => {
                "Audio needs its own Python interpreter. Your system Python will stay unchanged."
            }
            Phase::Missing => {
                "Model not installed · Download or import a ZIP. First setup needs internet for the runtime."
            }
            Phase::Downloading => "Installing · You can keep practising in another mode",
            Phase::Paused => "Download paused · Progress saved",
            Phase::Removing => "Removing voice…",
            Phase::Loading => "Loading local voice…",
            Phase::Sleeping => "Voice unloaded · Your results are saved for this session",
            Phase::Failed => &c.error,
            Phase::Ready if c.preparing => "Choosing words…",
            Phase::Ready if finished && review => "Review complete",
            Phase::Ready if finished => "Round complete",
            Phase::Ready if !active => {
                "Ready · Listen, then type each clip. Spaces between clips are optional."
            }
            Phase::Ready if !self.focused.get() => "Paused",
            Phase::Ready if c.playing && c.generating => "Playing · Preparing next clip",
            Phase::Ready if c.playing => "Playing",
            Phase::Ready if c.round.as_ref().is_some_and(|r| !r.enabled) => "Preparing clip…",
            Phase::Ready if c.generating => "Type what you heard · Preparing next clip",
            _ => "Type what you heard",
        };
        if v.status.text().as_str() != status {
            v.status.set_text(status);
            v.status.set_tooltip_text(Some(status));
        }
        let description = if !matches!(phase, Phase::Missing | Phase::Paused) {
            String::new()
        } else if let Some(version) = &c.python {
            format!(
                "Python {version} detected  ·  Download {:.1} MB for Audio",
                c.download_mb
            )
        } else {
            format!(
                "Local speech  ·  Female and male voices  ·  {:.1} MB including runtime",
                c.download_mb
            )
        };
        let mut hint = description.as_str();
        let mut summary = String::new();
        if let Some(r) = &c.round {
            let m = r.metrics(self.us());
            let extra = if review {
                format!(
                    "   ·   Review {}/{}   ·   {} fixed   ·   {} left",
                    r.at,
                    r.phrases.len(),
                    r.at - r.missed,
                    r.phrases.len() - r.at + r.missed
                )
            } else {
                format!(
                    "   ·   Errors  {}   ·   {:.0} s",
                    r.errors,
                    m.elapsed as f64 / 1e6
                )
            };
            set_changed(
                &v.metrics,
                &format!(
                    "{:.0} WPM   ·   {:.1}%   ·   {}/{} words{extra}",
                    m.net(),
                    m.accuracy() * 100.,
                    r.words,
                    r.total
                ),
            );
            v.bar
                .set_fraction(m.pos as f64 / r.session.target.len().max(1) as f64);
            if r.done() {
                summary = if review {
                    format!("Original round\n{}\n\nReview\n{}", c.original, r.summary())
                } else {
                    c.original.clone()
                };
                hint = if r.missed == 0 {
                    "No clips left to review"
                } else {
                    "Review the clips you missed"
                };
            } else if r.alt.visible {
                hint = &r.phrases[r.at].text
            }
        } else {
            set_changed(
                &v.metrics,
                &format!(
                    "{}   ·   {} words   ·   {} clips",
                    if opts.ru { "tiny-voca-ru" } else { "tiny-voca" },
                    opts.words,
                    (opts.words - 3) / 3 + 1
                ),
            );
            v.bar.set_fraction(0.);
        }
        set_changed(&v.hint, hint);
        if let Some(sw) = v.results.ancestor(gtk::ScrolledWindow::static_type()) {
            sw.set_visible(finished)
        }
        set_changed(&v.results, &summary);
        v.editor.queue_draw();
        v.wave.queue_draw();
    }
}
