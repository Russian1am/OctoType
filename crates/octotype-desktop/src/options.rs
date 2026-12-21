use super::*;
fn row(parent: &Panel, name: &str, w: &impl IsA<gtk::Widget>) {
    let row = Panel::new(Horizontal, 10);
    let title = label(name, "dim");
    title.set_xalign(0.);
    title.set_hexpand(true);
    row.append(&title);
    row.append(w);
    parent.append(&row);
}
pub(super) fn number(
    parent: &Panel,
    name: &str,
    min: i32,
    max: i32,
    value: i32,
) -> gtk::SpinButton {
    let s = gtk::SpinButton::with_range(min.into(), max.into(), 1.);
    s.set_value(value.into());
    s.set_numeric(true);
    row(parent, name, &s);
    s
}
fn check(parent: &Panel, name: &str, value: bool) -> gtk::CheckButton {
    let w = gtk::CheckButton::with_label(name);
    w.set_active(value);
    parent.append(&w);
    w
}
fn section(parent: &Panel, name: &str) -> Panel {
    let b = Panel::new(Vertical, 10);
    b.add_css_class("card");
    let l = label(name, "section");
    l.set_xalign(0.);
    b.append(&l);
    parent.append(&b);
    b
}
pub fn settings(p: &Rc<Practice>, body: &Panel) {
    let c = p.config.borrow().clone();
    let general = section(body, "General");
    let live = check(&general, "Live statistics", c.metrics);
    let zen_live = check(&general, "Live statistics in Zen", c.zen_metrics);
    let apply = button("Apply settings");
    apply.add_css_class("primary");
    body.append(&apply);
    let appearance = button("Appearance & Themes    ›    F4");
    let weak = Rc::downgrade(p);
    appearance.connect_clicked(move |_| {
        if let Some(p) = weak.upgrade() {
            p.panel(Drawer::Themes)
        }
    });
    body.append(&appearance);
    let recalibrate = button("Recalibrate   ·   20 words");
    let weak = Rc::downgrade(p);
    if matches!(p.flow.exam.get(), Exam::Running | Exam::Countdown(_))
        || matches!(p.mode(), Mode::Rhythm | Mode::Race)
            && (p.summary.is_visible()
                || p.area
                    .imp()
                    .session
                    .borrow()
                    .as_ref()
                    .is_some_and(|s| s.m.keys > 0))
    {
        recalibrate.set_sensitive(false);
        recalibrate.set_tooltip_text(Some("Finish or restart the current round first"));
    }
    recalibrate.connect_clicked(move |_| {
        if let Some(p) = weak.upgrade() {
            p.close_panel();
            p.calibrate(None);
        }
    });
    body.append(&recalibrate);
    let text = section(body, "Text display");
    let d = c.display;
    let font = gtk::Entry::new();
    font.set_text(&c.font);
    row(&text, "Font", &font);
    let scroll = gtk::DropDown::from_strings(&["Line", "Code", "Static", "Sentence"]);
    scroll.set_selected(d.scroll as u32);
    row(&text, "Text scrolling", &scroll);
    let shapes = gtk::DropDown::from_strings(&["Line", "Underline", "Block", "Outline"]);
    shapes.set_selected(d.shape);
    row(&text, "Cursor", &shapes);
    let thickness = number(&text, "Thickness", 1, 8, d.thickness.into());
    let opacity = number(&text, "Opacity, %", 5, 100, d.opacity.into());
    let speed = number(&text, "Cursor speed", 1, 10, d.speed.into());
    let blink = check(&text, "Blink", d.blink);
    let smooth = check(&text, "Smooth movement", c.smooth);
    let bottom = button("Apply settings");
    bottom.add_css_class("primary");
    body.append(&bottom);
    let weak = apply.downgrade();
    bottom.connect_clicked(move |_| {
        if let Some(b) = weak.upgrade() {
            b.emit_clicked()
        }
    });
    let updates = section(
        body,
        &format!("OctoType {}", octotype_desktop::updater::VERSION),
    );
    let manual = button("Check for updates");
    let ui = p.updates.clone();
    manual.connect_clicked(move |_| ui.check(true));
    updates.append(&manual);
    let data = section(body, "Data & Statistics");
    crate::reset::controls(&data, p);
    let weak = Rc::downgrade(p);
    apply.connect_clicked(move |_| {
        let Some(p) = weak.upgrade() else { return };
        let mut cfg = p.config.borrow().clone();
        cfg.metrics = live.is_active();
        cfg.zen_metrics = zen_live.is_active();
        cfg.smooth = smooth.is_active();
        if !font.text().trim().is_empty() {
            cfg.font = font.text().into();
        }
        cfg.display = config::DisplayOptions {
            scroll: config::SCROLLS[scroll.selected() as usize],
            shape: shapes.selected(),
            thickness: thickness.value_as_int() as u8,
            opacity: opacity.value_as_int() as u8,
            speed: speed.value_as_int() as u8,
            blink: blink.is_active(),
            ..cfg.display
        };
        p.close_panel();
        p.update(cfg);
    });
}
