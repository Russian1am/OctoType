use super::*;
pub fn icon(name: &str, title: &str) -> gtk::Button {
    let b = gtk::Button::from_icon_name(name);
    b.add_css_class("tool");
    b.add_css_class("symbol");
    b.set_tooltip_text(Some(title));
    b.update_property(&[gtk::accessible::Property::Label(title)]);
    b.set_valign(gtk::Align::Center);
    if name == "document-open-recent-symbolic" {
        // History arrow and clock, using the same stroke and theme color as Zen.
        let clock = gtk::DrawingArea::new();
        clock.set_size_request(20, 20);
        clock.set_draw_func(|w, cr, _, _| {
            let col = w.style_context().color();
            cr.set_source_rgb(col.red().into(), col.green().into(), col.blue().into());
            cr.set_line_width(1.8);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            cr.set_line_join(gtk::cairo::LineJoin::Round);
            cr.arc(10.2, 10., 7.9, 3.54, 8.85);
            cr.move_to(1.6, 3.);
            cr.line_to(2.4, 7.6);
            cr.line_to(6.7, 6.6);
            cr.move_to(10.2, 5.7);
            cr.line_to(10.2, 10.);
            cr.line_to(13.4, 12.2);
            let _ = cr.stroke();
        });
        b.set_child(Some(&clock));
    }
    if name == "view-statistics-symbolic" {
        let graph = gtk::DrawingArea::new();
        graph.set_size_request(20, 20);
        graph.set_draw_func(|w, cr, _, _| {
            let col = w.style_context().color();
            cr.set_source_rgb(col.red() as f64, col.green() as f64, col.blue() as f64);
            for (x, y) in [(3., 11.), (9., 3.), (15., 7.)] {
                cr.rectangle(x, y, 2.4, 18. - y)
            }
            let _ = cr.fill();
        });
        b.set_child(Some(&graph));
    }
    if let Some(img) = b.child().and_downcast::<gtk::Image>() {
        img.set_pixel_size(20)
    }
    b
}
pub fn header(
    p: &Rc<Practice>,
    runs: &gtk::Button,
    stat: &gtk::Button,
    pref: &gtk::Button,
) -> Panel {
    let head = Panel::new(Horizontal, 8);
    head.set_halign(gtk::Align::Center);
    let logo = gtk::Image::from_icon_name("io.github.Russian1am.OctoType");
    logo.set_pixel_size(39);
    head.append(&p.badge());
    head.append(&logo);
    head.append(&label("OctoType", "brand"));
    head.append(runs);
    head.append(stat);
    head.append(pref);
    let zen = icon("media-record-symbolic", "Zen mode · F9");
    let focus = gtk::DrawingArea::new();
    focus.set_size_request(20, 20);
    focus.set_draw_func(|w, cr, width, height| {
        let c = w.style_context().color();
        cr.set_source_rgb(c.red().into(), c.green().into(), c.blue().into());
        cr.set_line_width(1.6);
        for r in [8., 3.] {
            cr.arc(
                width as f64 / 2.,
                height as f64 / 2.,
                r,
                0.,
                std::f64::consts::TAU,
            );
            if r > 4. {
                let _ = cr.stroke();
            } else {
                let _ = cr.fill();
            }
        }
    });
    zen.set_child(Some(&focus));
    let weak = Rc::downgrade(p);
    zen.connect_clicked(move |_| {
        if let Some(p) = weak.upgrade() {
            p.toggle_zen()
        }
    });
    head.append(&zen);
    let full = icon("view-fullscreen-symbolic", "Fullscreen · F11");
    let weak = Rc::downgrade(p);
    full.connect_clicked(move |_| {
        if let Some(p) = weak.upgrade() {
            p.fullscreen()
        }
    });
    head.append(&full);
    head
}

fn item(name: &str, mode: Option<Mode>, p: &Rc<Practice>, listening: bool) -> gtk::Button {
    let b = button("");
    b.add_css_class("tool");
    if let Some(mode) = mode {
        b.set_label(name);
        if !listening && p.mode() == mode {
            b.add_css_class("selected");
        }
        let weak = Rc::downgrade(p);
        b.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.exit_audio();
                p.close_panel();
                if p.mode() != mode {
                    let mut c = p.config.borrow().clone();
                    if c.mode == mode as usize {
                        p.advance();
                    } else {
                        c.select_mode(mode);
                        p.update(c);
                    }
                }
            }
        });
    } else if name == "Zero-to-Hero" {
        b.set_label(name);
        let weak = Rc::downgrade(p);
        b.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.open_course()
            }
        });
    } else if name == "Audio" {
        b.set_label(name);
        b.set_tooltip_text(Some("Type by ear"));
        if listening {
            b.add_css_class("selected")
        }
        let weak = Rc::downgrade(p);
        b.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade()
                && !listening
            {
                p.listen()
            }
        });
    } else {
        let content = Panel::new(Horizontal, 5);
        content.append(&label(name, "future"));
        content.append(&label("Soon", "badge"));
        b.set_child(Some(&content));
        b.set_sensitive(false);
    }
    b
}
pub(super) fn restore_focus(p: &Rc<Practice>, pop: &gtk::Popover) {
    let weak = Rc::downgrade(p);
    pop.connect_closed(move |_| {
        // GtkMenuButton restores its own focus after the closed signal.
        let weak = weak.clone();
        glib::idle_add_local_once(move || {
            if let Some(p) = weak.upgrade()
                && p.flow.panel.get().is_none()
                && p.stack.visible_child_name().as_deref() == Some("practice")
            {
                p.area.grab_focus();
            }
        });
    });
}

pub(super) fn strip() -> Panel {
    let deck = Panel::new(Horizontal, 4);
    deck.set_halign(gtk::Align::Center);
    deck.add_css_class("deck");
    deck
}

pub fn deck(p: &Rc<Practice>) -> Panel {
    make_deck(p, false)
}
pub fn make_deck(p: &Rc<Practice>, listening: bool) -> Panel {
    let deck = strip();
    let more = gtk::MenuButton::builder().label("More").build();
    let pop = gtk::Popover::new();
    let list = Panel::new(Vertical, 4);
    pop.set_child(Some(&list));
    more.set_popover(Some(&pop));
    if !listening {
        restore_focus(p, &pop);
    }
    let mut pairs = Vec::new();
    for (name, mode) in [
        ("Free Practice", Some(Mode::Practice)),
        ("Exam", Some(Mode::Exam)),
        ("Weak Keys", Some(Mode::Weak)),
        ("Rhythm", Some(Mode::Rhythm)),
        ("Race", Some(Mode::Race)),
        ("Audio", None),
        ("Zero-to-Hero", None),
    ] {
        let main = item(name, mode, p, listening);
        let overflow = item(name, mode, p, listening);
        let weak = pop.downgrade();
        overflow.connect_clicked(move |_| {
            if let Some(pop) = weak.upgrade() {
                pop.popdown()
            }
        });
        deck.append(&main);
        list.append(&overflow);
        pairs.push((main, overflow));
    }
    deck.append(&more);
    let games = item("Games ▾", None, p, listening);
    deck.append(&games);
    let widths: Vec<_> = pairs
        .iter()
        .map(|(main, _)| main.measure(Horizontal, -1).1 + 4)
        .collect();
    let fixed = games.measure(Horizontal, -1).1 + 84;
    let menu = more.measure(Horizontal, -1).1 + 4;
    let resize = move |width| {
        let mut free = width - fixed;
        let overflow = widths.iter().sum::<i32>() > free;
        if overflow {
            free -= menu;
        }
        more.set_visible(overflow);
        let mut selected = false;
        for ((inline, in_list), width) in pairs.iter().zip(&widths) {
            free -= width;
            inline.set_visible(free >= 0);
            in_list.set_visible(free < 0);
            selected |= free < 0 && inline.has_css_class("selected");
        }
        if selected {
            more.add_css_class("selected")
        } else {
            more.remove_css_class("selected")
        }
    };
    if listening {
        resize(i32::MAX)
    } else {
        on_width(p, &deck, resize)
    }
    deck
}

// Both strips use the available width even if their children request more.
pub(super) fn on_width(p: &Practice, deck: &Panel, resize: impl Fn(i32) + 'static) {
    let scroller = p
        .controls
        .ancestor(gtk::ScrolledWindow::static_type())
        .and_downcast::<gtk::ScrolledWindow>()
        .unwrap();
    let adjustment = scroller.hadjustment();
    let width = Cell::new(adjustment.page_size() as i32);
    resize(width.get());
    let id = RefCell::new(Some(adjustment.connect_changed(move |a| {
        let next = a.page_size() as i32;
        if width.replace(next) != next {
            resize(next);
        }
    })));
    let weak = adjustment.downgrade();
    deck.connect_destroy(move |_| {
        if let (Some(a), Some(id)) = (weak.upgrade(), id.take()) {
            a.disconnect(id);
        }
    });
}
