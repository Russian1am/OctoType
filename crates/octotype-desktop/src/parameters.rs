//! The second toolbar follows the active exercise. Popovers are only for
//! precise values, so ordinary changes take a single click.
use super::*;

fn action(
    p: &Rc<Practice>,
    name: &str,
    active: bool,
    edit: impl Fn(&mut Config) + 'static,
) -> gtk::Button {
    let b = button(name);
    b.add_css_class("tool");
    b.set_focus_on_click(false);
    if active {
        b.add_css_class("selected");
    }
    let weak = Rc::downgrade(p);
    b.connect_clicked(move |b| {
        let Some(p) = weak.upgrade() else { return };
        if let Some(pop) = b
            .ancestor(gtk::Popover::static_type())
            .and_downcast::<gtk::Popover>()
        {
            pop.popdown();
        }
        let mut cfg = p.config.borrow().clone();
        edit(&mut cfg);
        p.close_panel();
        p.update(cfg);
    });
    b
}

fn menu(p: &Rc<Practice>, title: &str) -> (gtk::MenuButton, Panel) {
    let b = gtk::MenuButton::new();
    b.add_css_class("parameter");
    b.set_tooltip_text(Some(title));
    let pop = gtk::Popover::new();
    let body = Panel::new(Vertical, 10);
    body.set_margin_start(6);
    body.set_margin_end(6);
    body.set_margin_top(6);
    body.set_margin_bottom(6);
    pop.set_child(Some(&body));
    b.set_popover(Some(&pop));
    toolbar::restore_focus(p, &pop);
    (b, body)
}

// Closing a popover without Apply discards unconfirmed edits.
fn reset_on_open(body: &Panel, input: &gtk::SpinButton) {
    let value = input.value();
    let input = input.clone();
    body.connect_map(move |_| input.set_value(value));
}

fn separator(row: &Panel) {
    let sep = gtk::Separator::new(Vertical);
    sep.set_margin_top(5);
    sep.set_margin_bottom(5);
    row.append(&sep);
}

fn blind_options(p: &Rc<Practice>, c: &Config) -> gtk::MenuButton {
    let (b, body) = menu(p, "Blind Mode settings");
    b.set_icon_name("pan-down-symbolic");
    let visible = options::number(
        &body,
        "Visible characters",
        1,
        100,
        c.display.visible.into(),
    );
    let pixels = options::number(&body, "Blind pixel size", 3, 12, c.display.pixels.into());
    reset_on_open(&body, &visible);
    reset_on_open(&body, &pixels);
    let apply = action(p, "Apply", false, move |cfg| {
        visible.update();
        pixels.update();
        cfg.display.visible = visible.value_as_int() as u8;
        cfg.display.pixels = pixels.value_as_int() as u8;
    });
    apply.remove_css_class("tool");
    apply.add_css_class("primary");
    body.append(&apply);
    b
}

#[derive(Clone, Copy)]
enum Number {
    Dictionary,
    Words,
    Seconds,
    Opponent,
}
impl Number {
    fn set(self, cfg: &mut Config, value: usize) {
        match self {
            Self::Dictionary => cfg.vocabulary = value,
            Self::Words => cfg.words = value,
            Self::Opponent => cfg.opponent_wpm = value as u32,
            Self::Seconds => cfg.seconds = value as u32,
        }
    }

    fn presets(self) -> &'static [usize] {
        match self {
            Self::Dictionary => &[200, 1000, 5000, 10000, 25000],
            Self::Words => &[10, 15, 25, 50, 100, 200],
            Self::Opponent => &[20, 40, 60, 80, 100, 120],
            Self::Seconds => &[15, 30, 60, 120, 180, 300],
        }
    }

    fn choices(self, p: &Rc<Practice>, current: usize) -> Panel {
        let choices = Panel::new(Horizontal, 2);
        for &value in self.presets() {
            choices.append(&action(p, &short(value), value == current, move |cfg| {
                self.set(cfg, value)
            }));
        }
        choices
    }

    fn menu(self, p: &Rc<Practice>, current: usize) -> gtk::MenuButton {
        let (title, min, max) = match self {
            Self::Dictionary => ("Dictionary size", 200, 25000),
            Self::Words => ("Word count", 1, 300),
            Self::Opponent => ("Opponent WPM", race::MIN_WPM as i32, race::MAX_WPM as i32),
            Self::Seconds => ("Seconds", 1, 300),
        };
        let (b, body) = menu(p, title);
        body.append(&self.choices(p, current));
        let input = options::number(&body, title, min, max, current as i32);
        reset_on_open(&body, &input);
        let apply = action(p, "Apply", false, move |cfg| {
            input.update();
            self.set(cfg, input.value_as_int() as usize);
        });
        apply.remove_css_class("tool");
        apply.add_css_class("primary");
        body.append(&apply);
        b
    }
}

fn short(n: usize) -> String {
    if n.is_multiple_of(1000) {
        format!("{}k", n / 1000)
    } else {
        n.to_string()
    }
}

fn training(row: &Panel, p: &Rc<Practice>, c: &Config) {
    let en = action(p, "English", !c.ru, |cfg| cfg.ru = false);
    let ru = action(p, "Russian", c.ru, |cfg| cfg.ru = true);
    en.set_tooltip_text(Some("English · QWERTY"));
    ru.set_tooltip_text(Some("Russian · JCUKEN"));
    row.append(&en);
    row.append(&ru);
    separator(row);
    let punct = action(p, "Punctuation", c.punctuation, |cfg| {
        cfg.punctuation = !cfg.punctuation
    });
    let caps = action(p, "Capitals", c.capitals, |cfg| {
        cfg.capitals = !cfg.capitals
    });
    // Keep the button mounted through rapid clicks, even during a reveal.
    let keys = button("Keyboard");
    keys.add_css_class("tool");
    keys.set_focus_on_click(false);
    if c.keyboard {
        keys.add_css_class("selected");
    }
    let weak = Rc::downgrade(p);
    keys.connect_clicked(move |b| {
        let Some(p) = weak.upgrade() else { return };
        let enabled = !p.config.borrow().keyboard;
        p.config.borrow_mut().keyboard = enabled;
        if enabled {
            b.add_css_class("selected");
        } else {
            b.remove_css_class("selected");
        }
        p.area.grab_focus();
        p.sync_keyboard();
        p.refresh();
        p.persist();
    });
    let blind = action(p, "Blind Mode", c.display.half, |cfg| {
        cfg.display.half = !cfg.display.half
    });
    for (b, tip) in [
        (&punct, "Punctuation"),
        (&caps, "Capital letters"),
        (&keys, "Keyboard hints"),
        (&blind, "Blind Mode"),
    ] {
        b.set_tooltip_text(Some(tip));
        row.append(b);
    }
    row.append(&blind_options(p, c));
    use adaptive::Digits;
    let (digits, list) = menu(p, "Digits");
    digits.set_label(match c.digits {
        Digits::Off => "Digits",
        Digits::Mixed => "+ Digits",
        Digits::Only => "Digits only",
    });
    if c.digits != Digits::Off {
        digits.add_css_class("selected");
    }
    for (name, value) in [
        ("Words", Digits::Off),
        ("Words + digits", Digits::Mixed),
        ("Digits only", Digits::Only),
    ] {
        list.append(&action(p, name, c.digits == value, move |cfg| {
            cfg.digits = value
        }));
    }
    punct.set_sensitive(c.digits != Digits::Only);
    caps.set_sensitive(c.digits != Digits::Only);
    row.append(&digits);
    let count = matches!(p.mode(), Mode::Weak | Mode::Rhythm | Mode::Race)
        .then(|| Number::Words.menu(p, c.words));
    let race_mode = p.mode() == Mode::Race;
    if race_mode {
        let opponent = Number::Opponent.menu(p, c.opponent_wpm as usize);
        opponent.set_label(&format!("{} WPM", c.opponent_wpm));
        row.append(&opponent);
    }
    let words = c.words;
    if let Some(menu) = &count {
        separator(row);
        row.append(menu);
    }
    toolbar::on_width(p, row, move |width| {
        let small = width < if race_mode { 1190 } else { 950 };
        en.set_label(if small { "EN" } else { "English" });
        ru.set_label(if small { "RU" } else { "Russian" });
        punct.set_label(if small { "!?" } else { "Punctuation" });
        caps.set_label(if small { "Aa" } else { "Capitals" });
        keys.set_label(if small { "Keys" } else { "Keyboard" });
        blind.set_label(if small { "Blind" } else { "Blind Mode" });
        if let Some(menu) = &count {
            menu.set_label(&format!(
                "{words}{}",
                if small {
                    "w"
                } else if words == 1 {
                    " word"
                } else {
                    " words"
                }
            ));
        }
    });
}

fn exam(row: &Panel, p: &Rc<Practice>, c: &Config) {
    let timed = c.timed();
    row.append(&action(p, "Time", timed, |cfg| {
        if cfg.seconds == 0 {
            cfg.seconds = 60;
        }
    }));
    row.append(&action(p, "Words", !timed, |cfg| cfg.seconds = 0));
    separator(row);
    let (kind, value) = if timed {
        (Number::Seconds, c.seconds as usize)
    } else {
        (Number::Words, c.words)
    };
    let choices = kind.choices(p, value);
    row.append(&choices);
    let custom = kind.menu(p, value);
    row.append(&custom);
    let preset = kind.presets().contains(&value);
    let value = format!(
        "{value} {}",
        if timed {
            "s"
        } else if value == 1 {
            "word"
        } else {
            "words"
        }
    );
    toolbar::on_width(p, row, move |width| {
        choices.set_visible(width >= 630);
        custom.set_label(if preset && width >= 630 {
            "Custom"
        } else {
            &value
        });
    });
}

pub fn strip(p: &Rc<Practice>, c: &Config) -> Panel {
    let row = toolbar::strip();
    if p.mode() == Mode::Exam {
        exam(&row, p, c);
    } else {
        training(&row, p, c);
    }
    separator(&row);
    let dictionary = Number::Dictionary.menu(p, c.vocabulary);
    dictionary.set_sensitive(c.digits != adaptive::Digits::Only);
    row.append(&dictionary);
    let size = short(c.vocabulary);
    let race = p.mode() == Mode::Race;
    toolbar::on_width(p, &row, move |width| {
        dictionary.set_label(&format!(
            "{}{size}",
            if width < 740 || race && width < 900 {
                ""
            } else if width < 1030 || race && width < 1190 {
                "Dict.  "
            } else {
                "Dictionary  "
            }
        ));
    });
    row
}
