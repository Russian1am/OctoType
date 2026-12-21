//! GTK adapter. Network, verification, database backup and PackageKit all run off-thread.
use crate::updater::{self, Error, Offer, Paths, Phase, Transfer, VERSION};
use gtk::{glib, prelude::*};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    sync::{Arc, mpsc},
    time::Duration,
};

struct Dialog {
    window: gtk::Window,
    detail: gtk::Label,
    notes: gtk::Label,
    scroll: gtk::ScrolledWindow,
    status: gtk::Label,
    progress: gtk::ProgressBar,
    later: gtk::Button,
    action: gtk::Button,
}
pub struct Updates {
    parent: glib::WeakRef<gtk::Window>,
    paths: Arc<Paths>,
    header: glib::WeakRef<gtk::Button>,
    dialog: OnceCell<Dialog>,
    phase: Cell<Phase>,
    offer: RefCell<Option<Arc<Offer>>>,
    job: RefCell<Option<Arc<Transfer>>>,
    error: RefCell<String>,
    pub restart: Cell<bool>,
}
fn text_label() -> gtk::Label {
    gtk::Label::builder()
        .xalign(0.)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .max_width_chars(52)
        .build()
}
impl Updates {
    pub fn new(parent: &gtk::Window, paths: Paths) -> Rc<Self> {
        Rc::new(Self {
            parent: parent.downgrade(),
            paths: Arc::new(paths),
            header: Default::default(),
            dialog: Default::default(),
            phase: Default::default(),
            offer: Default::default(),
            job: Default::default(),
            error: Default::default(),
            restart: Cell::new(false),
        })
    }
    pub fn button(self: &Rc<Self>) -> gtk::Button {
        let b = gtk::Button::with_label("Update");
        b.set_valign(gtk::Align::Center);
        b.add_css_class("tool");
        b.update_property(&[gtk::accessible::Property::Label("Update OctoType")]);
        self.header.set(Some(&b));
        self.sync_button();
        let ui = Rc::downgrade(self);
        b.connect_clicked(move |_| {
            if let Some(ui) = ui.upgrade() {
                ui.present()
            }
        });
        b
    }
    fn sync_button(&self) {
        if let Some(b) = self.header.upgrade() {
            let offer = self.offer.borrow();
            b.set_visible(offer.is_some());
            if let Some(o) = offer.as_ref() {
                b.set_tooltip_text(Some(&format!("Version {} is available", o.version())));
            }
        }
    }
    fn change(&self, phase: Phase) -> bool {
        let mut current = self.phase.get();
        if !current.transition(phase) {
            return false;
        }
        self.phase.set(current);
        true
    }
    pub fn check(self: &Rc<Self>, manual: bool) {
        if self.change(Phase::Checking) {
            self.offer.take();
            self.sync_button();
            let paths = self.paths.clone();
            let task = gtk::gio::spawn_blocking(move || updater::check(&paths.cache));
            let weak = Rc::downgrade(self);
            glib::spawn_future_local(async move {
                let result = task.await.unwrap_or(Err(Error::Network));
                if let Some(ui) = weak.upgrade() {
                    ui.checked(result)
                }
            });
        }
        if manual {
            self.present()
        }
    }
    fn checked(&self, result: Result<Option<Offer>, Error>) {
        let (phase, msg) = match result {
            Ok(Some(o)) => {
                self.offer.replace(Some(Arc::new(o)));
                (Phase::Available, "Update available.".to_owned())
            }
            Ok(None) => (Phase::Current, "You are using the latest version.".into()),
            Err(e) => (Phase::Failed, format!("Unable to check for updates. {e}")),
        };
        eprintln!("Update · {msg}");
        self.change(phase);
        self.sync_button();
        self.render(&msg);
    }
    fn present(self: &Rc<Self>) {
        let Some(owner) = self.parent.upgrade() else {
            return;
        };
        let d = self.dialog.get_or_init(|| self.build_dialog(&owner));
        self.render("");
        d.window.present();
    }
    fn build_dialog(self: &Rc<Self>, owner: &gtk::Window) -> Dialog {
        let window = gtk::Window::builder()
            .title("OctoType")
            .transient_for(owner)
            .modal(true)
            .destroy_with_parent(true)
            .default_width(440)
            .build();
        let panel = gtk::Box::new(gtk::Orientation::Vertical, 14);
        panel.set_margin_top(18);
        panel.set_margin_bottom(18);
        panel.set_margin_start(20);
        panel.set_margin_end(20);
        let detail = text_label();
        let notes = text_label();
        notes.set_selectable(true);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(145)
            .child(&notes)
            .build();
        let progress = gtk::ProgressBar::new();
        let status = text_label();
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_halign(gtk::Align::End);
        let later = gtk::Button::with_label("Later");
        let action = gtk::Button::new();
        action.add_css_class("primary");
        buttons.append(&later);
        buttons.append(&action);
        panel.append(&detail);
        panel.append(&scroll);
        panel.append(&progress);
        panel.append(&status);
        panel.append(&buttons);
        window.set_child(Some(&panel));
        let weak = Rc::downgrade(self);
        action.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                match ui.phase.get() {
                    Phase::RestartRequired => {
                        if let Some(w) = ui.parent.upgrade() {
                            ui.restart.set(true);
                            ui.dismiss();
                            w.close()
                        }
                    }
                    Phase::Failed if ui.offer.borrow().is_none() => ui.check(true),
                    _ => ui.download(),
                }
            }
        });
        let weak = Rc::downgrade(self);
        later.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.dismiss()
            }
        });
        let weak = Rc::downgrade(self);
        window.connect_close_request(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.dismiss()
            }
            glib::Propagation::Stop
        });
        Dialog {
            window,
            detail,
            notes,
            scroll,
            status,
            progress,
            later,
            action,
        }
    }
    fn dismiss(&self) {
        if self.phase.get() == Phase::Installing {
            return;
        }
        if let Some(d) = self.dialog.get() {
            if let Some(job) = self.job.borrow().as_ref() {
                job.cancel();
                d.later.set_sensitive(false);
                d.status.set_text("Cancelling…");
            } else {
                d.window.set_visible(false)
            }
        }
    }
    fn render(&self, message: &str) {
        use Phase::*;
        let Some(d) = self.dialog.get() else { return };
        let phase = self.phase.get();
        let offer = self.offer.borrow();
        let ready = offer.is_some();
        d.window
            .set_title(Some(if ready && phase != RestartRequired {
                "Update available"
            } else {
                "OctoType updates"
            }));
        d.scroll
            .set_visible(ready && matches!(phase, Available | Failed | Cancelled));
        if let Some(o) = offer.as_ref() {
            let size = o
                .size()
                .map(|n| format!("    ·    {:.2} MiB", n as f64 / 1048576.))
                .unwrap_or_default();
            d.detail.set_text(&format!(
                "Current version: {VERSION}\nNew version: {}{size}",
                o.version()
            ));
            d.notes.set_text(&format!(
                "What's new\n{}  ·  {}\n\n{}",
                o.name, o.published, o.notes
            ));
        } else {
            d.detail.set_text(&format!("OctoType {VERSION}"))
        }
        d.progress.set_visible(phase == Downloading);
        if phase == Downloading {
            d.progress.set_fraction(0.);
        }
        d.later.set_label(match phase {
            Downloading => "Cancel",
            Current | Checking | Failed if !ready => "Close",
            _ => "Later",
        });
        d.later
            .set_sensitive(!matches!(phase, Verifying | Installing));
        d.action.set_visible(matches!(
            phase,
            Available | Cancelled | Failed | RestartRequired
        ));
        d.action.set_label(match phase {
            RestartRequired => "Restart",
            Failed | Cancelled => "Retry",
            _ => "Download & Install",
        });
        if phase == Failed && !message.is_empty() {
            self.error.replace(message.to_owned());
        }
        let error = self.error.borrow();
        d.status.set_text(match phase {
            Failed => &error,
            Checking => "Checking for updates...",
            Available => "Update available. PackageKit may ask you to authenticate.",
            Current => "You are using the latest version.",
            Downloading => "Downloading…",
            Verifying => "Verifying package and preparing a database backup…",
            Installing => "Installing with PackageKit…",
            RestartRequired => "Update installed. Restart OctoType to use it.",
            Cancelled => "Download cancelled.",
            _ => message,
        });
    }
    fn download(self: &Rc<Self>) {
        let Some(offer) = self.offer.borrow().clone() else {
            return;
        };
        if !self.change(Phase::Downloading) {
            return;
        }
        let job = Arc::new(Transfer::default());
        self.job.replace(Some(job.clone()));
        self.render("");
        let paths = self.paths.clone();
        let (tx, rx) = mpsc::channel();
        let task = gtk::gio::spawn_blocking(move || {
            updater::install(&offer, &paths, &job, |phase| {
                let _ = tx.send(phase);
            })
        });
        let weak = Rc::downgrade(self);
        let poll = glib::timeout_add_local(Duration::from_millis(100), move || {
            if let Some(ui) = weak.upgrade() {
                for phase in rx.try_iter() {
                    ui.change(phase);
                    ui.render("")
                }
                ui.progress();
            }
            glib::ControlFlow::Continue
        });
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = task.await.unwrap_or(Err(Error::Installation));
            poll.remove();
            if let Some(ui) = weak.upgrade() {
                ui.job.take();
                match result {
                    Ok(()) => {
                        // A fast installer may finish between two UI refreshes.
                        ui.change(Phase::Verifying);
                        ui.change(Phase::Installing);
                        ui.change(Phase::RestartRequired);
                        ui.render("");
                    }
                    Err(Error::Cancelled) => {
                        ui.change(Phase::Cancelled);
                        ui.render("");
                    }
                    Err(e) => {
                        eprintln!("Update · {e}");
                        ui.change(Phase::Failed);
                        ui.render(&e.to_string());
                    }
                }
            }
        });
    }
    fn progress(&self) {
        if self.phase.get() != Phase::Downloading {
            return;
        }
        if let (Some(d), Some(job)) = (self.dialog.get(), self.job.borrow().as_ref()) {
            let bytes = job.bytes();
            let size = format!("{:.2} MiB", bytes as f64 / 1048576.);
            if let Some(total) = self.offer.borrow().as_ref().and_then(|o| o.size()) {
                let fraction = (bytes as f64 / total as f64).min(1.);
                d.progress.set_fraction(fraction);
                d.status.set_text(&format!(
                    "{:.0}%    ·    {size} downloaded",
                    fraction * 100.
                ));
            } else {
                d.progress.pulse();
                d.status.set_text(&format!("{size} downloaded"));
            }
        }
    }
}

#[gtk::test]
#[ignore = "requires GTK with a display"]
fn update_dialog_and_download_controls() {
    use crate::updater::tests::{cancelled, offer, simulated_progress};
    let tmp = tempfile::tempdir().unwrap();
    let win = gtk::Window::new();
    let ui = Updates::new(
        &win,
        Paths {
            cache: tmp.path().into(),
            data: tmp.path().into(),
        },
    );
    let button = ui.button();
    win.set_child(Some(&button));
    win.present();
    assert!(!button.is_visible());
    for result in [Ok(None), Err(Error::Network)] {
        assert!(ui.change(Phase::Checking));
        ui.checked(result);
        assert!(!button.is_visible() && ui.dialog.get().is_none());
    }
    assert!(ui.change(Phase::Checking));
    ui.checked(Ok(Some(offer())));
    assert!(button.is_visible());
    assert_eq!(
        button.tooltip_text().as_deref(),
        Some("Version 1.2.3 is available")
    );
    button.emit_clicked();
    let dialog = ui.dialog.get().unwrap();
    assert!(dialog.window.is_visible());
    assert!(dialog.detail.text().contains(VERSION) && dialog.detail.text().contains("1.2.3"));
    assert!(dialog.notes.text().contains("<b>Untrusted</b>"));
    dialog.later.emit_clicked();
    assert!(!dialog.window.is_visible() && button.is_visible());
    button.emit_clicked();
    // Observe the state before GLib can dispatch the worker's completion.
    dialog.action.emit_clicked();
    let job = ui.job.borrow().clone().unwrap();
    dialog.action.emit_clicked();
    assert!(Arc::ptr_eq(&job, ui.job.borrow().as_ref().unwrap()));
    simulated_progress(&job, 1);
    ui.progress();
    assert!(dialog.progress.is_visible() && dialog.status.text().contains("33%"));
    dialog.later.emit_clicked();
    assert!(cancelled(&job));
    let loop_ = glib::MainContext::default();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while ui.job.borrow().is_some() && std::time::Instant::now() < deadline {
        loop_.iteration(false);
    }
    assert!(ui.job.borrow().is_none());
    win.destroy();
}
