use crate::{
    area::TypingArea,
    config::Config,
    ui::{button, label},
};
use gtk::{
    Box as Panel,
    Orientation::Horizontal,
    gdk::{self, RGBA},
    prelude::*,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const PRESETS: [&str; 9] = [
    "Dark Gray",
    "White",
    "Black",
    "Dark Blue",
    "Black High Contrast",
    "Octopus Purple",
    "Sand",
    "White High Contrast",
    "Light Gray",
];
const ROLES: &[(&str, &str, &str, [&str; 9])] = &[
    (
        "background",
        "Фон",
        "Background",
        [
            "#303031", "#ffffff", "#000000", "#101a2d", "#000000", "#191624", "#f6ecd6", "#ffffff",
            "#e9eaee",
        ],
    ),
    (
        "foreground",
        "Интерфейс",
        "Interface",
        [
            "#d7d6db", "#282830", "#eeeeee", "#d7e7ff", "#ffffff", "#ece7fa", "#413728", "#000000",
            "#25262c",
        ],
    ),
    (
        "muted",
        "Подписи",
        "Labels",
        [
            "#b0aeb6", "#676671", "#a6a6af", "#9aafca", "#eeeeee", "#b8aecb", "#74644d", "#171717",
            "#565b67",
        ],
    ),
    (
        "panel",
        "Панель",
        "Panel",
        [
            "#383839", "#f1f0ed", "#151517", "#172642", "#000000", "#241f34", "#fbf4e4", "#ffffff",
            "#f6f7fa",
        ],
    ),
    (
        "border",
        "Границы",
        "Borders",
        [
            "#555458", "#d9d7d2", "#303037", "#334a69", "#ffffff", "#463d60", "#d5c2a0", "#000000",
            "#c1c5ce",
        ],
    ),
    (
        "accent",
        "Акцент",
        "Accent",
        [
            "#ffce17", "#a86500", "#69dfc4", "#72baff", "#ffff00", "#bda1ff", "#975016", "#001fc8",
            "#534ab2",
        ],
    ),
    (
        "selection",
        "Выбор",
        "Selected",
        [
            "#50482e", "#fff1d2", "#17302b", "#244574", "#393500", "#433361", "#efddbb", "#cddaff",
            "#dedbf7",
        ],
    ),
    (
        "on_accent",
        "На акценте",
        "On accent",
        [
            "#29282d", "#ffffff", "#091c19", "#0b182e", "#000000", "#211536", "#ffffff", "#ffffff",
            "#ffffff",
        ],
    ),
    (
        "target",
        "Задание",
        "Target",
        [
            "#807e86", "#8a8993", "#85858f", "#8196b5", "#bbbbbb", "#988bad", "#988772", "#595959",
            "#818390",
        ],
    ),
    (
        "correct",
        "Верно",
        "Correct",
        [
            "#e2e1e6", "#252431", "#fafafa", "#e3efff", "#ffffff", "#f4efff", "#382812", "#000000",
            "#1a1b22",
        ],
    ),
    (
        "error",
        "Ошибка",
        "Error",
        [
            "#ff707c", "#b32646", "#ff637b", "#ff818e", "#ff7575", "#ff859e", "#b12139", "#b00000",
            "#b01838",
        ],
    ),
    (
        "caret",
        "Курсор",
        "Caret",
        [
            "#ffce17", "#a86500", "#69dfc4", "#8dcdff", "#ffff00", "#c4a5ff", "#aa5500", "#001fc8",
            "#5547bb",
        ],
    ),
    (
        "metrics",
        "Метрики",
        "Metrics",
        [
            "#ffce17", "#996000", "#69dfc4", "#72baff", "#ffff00", "#c4a5ff", "#975016", "#001fc8",
            "#534ab2",
        ],
    ),
    (
        "progress",
        "Прогресс",
        "Progress",
        [
            "#ffce17", "#996000", "#69dfc4", "#72baff", "#ffff00", "#b396fc", "#975016", "#001fc8",
            "#534ab2",
        ],
    ),
    (
        "key",
        "Клавиши",
        "Keys",
        [
            "#39393d", "#edecf0", "#151517", "#213653", "#000000", "#302941", "#e9dabc", "#ffffff",
            "#e2e4eb",
        ],
    ),
    (
        "active_key",
        "Подсветка",
        "Active key",
        [
            "#ffce17", "#a86500", "#69dfc4", "#72baff", "#ffff00", "#c4a5ff", "#975016", "#001fc8",
            "#534ab2",
        ],
    ),
    (
        "pinky",
        "Мизинец",
        "Little finger",
        [
            "#d79ae9", "#73458b", "#d294ec", "#e7a0eb", "#ff9fff", "#e6a5ff", "#923777", "#880066",
            "#914194",
        ],
    ),
    (
        "ring",
        "Безымянный",
        "Ring finger",
        [
            "#92a8eb", "#4360a5", "#91aff3", "#99b4ff", "#aaaaff", "#a6b3ff", "#574b90", "#332299",
            "#384a9e",
        ],
    ),
    (
        "middle",
        "Средний",
        "Middle finger",
        [
            "#73c3b4", "#23766b", "#73c3b4", "#69d7f0", "#00ffff", "#7ed7df", "#17636a", "#005555",
            "#056771",
        ],
    ),
    (
        "index",
        "Указательный",
        "Index finger",
        [
            "#eba677", "#a65924", "#eba677", "#fcc985", "#ffff00", "#f3bb89", "#854816", "#803300",
            "#915012",
        ],
    ),
    (
        "heat_low",
        "Освоено",
        "Learned",
        [
            "#72c6aa", "#007758", "#72c6aa", "#72dfb0", "#00ff99", "#72dfb5", "#12643d", "#005511",
            "#136740",
        ],
    ),
    (
        "heat_high",
        "Повторить",
        "Review",
        [
            "#ff707c", "#b32646", "#ff637b", "#ff818e", "#ff7575", "#ff859e", "#b12139", "#b00000",
            "#b01838",
        ],
    ),
    (
        "inset",
        "Второй фон",
        "Secondary background",
        [
            "#28282b", "#e6e5e3", "#0b0b0d", "#0b1424", "#111111", "#15111e", "#ebddc2", "#eeeeee",
            "#dcdfe6",
        ],
    ),
    (
        "button",
        "Кнопки",
        "Buttons",
        [
            "#383839", "#f1f0ed", "#151517", "#203653", "#000000", "#302942", "#f8efd9", "#ffffff",
            "#ebeef3",
        ],
    ),
    (
        "heat_medium",
        "Средняя",
        "Heat · moderate",
        [
            "#e4c052", "#977300", "#f3d248", "#ffda53", "#ffec00", "#f5d465", "#996e00", "#836600",
            "#8a6b00",
        ],
    ),
    (
        "heat_raised",
        "Повышенная",
        "Heat · elevated",
        [
            "#f89648", "#aa5400", "#ff9437", "#ff9540", "#ff9900", "#ff9948", "#af5500", "#ae4500",
            "#ae4c00",
        ],
    ),
];
fn parse(s: &str) -> Option<RGBA> {
    RGBA::parse(s).ok().filter(|v| v.alpha() == 1.)
}
pub fn hex(c: RGBA) -> String {
    let byte = |x: f32| (x * 255.).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        byte(c.red()),
        byte(c.green()),
        byte(c.blue())
    )
}
pub fn resolved(c: &Config) -> Vec<RGBA> {
    ROLES
        .iter()
        .map(|(key, _, _, defaults)| {
            let legacy = match *key {
                "correct" => &c.good,
                "error" => &c.bad,
                _ => "",
            };
            c.colors
                .get(*key)
                .and_then(|v| parse(v))
                .or_else(|| parse(legacy))
                .unwrap_or_else(|| parse(defaults[c.theme]).unwrap())
        })
        .collect()
}
fn stylesheet(colors: &[RGBA]) -> String {
    let theme = include_str!("theme.css");
    let values: std::collections::BTreeMap<_, _> = ROLES
        .iter()
        .zip(colors)
        .map(|((key, _, _, _), color)| (*key, hex(*color)))
        .collect();
    let mut css = String::with_capacity(theme.len());
    // The bundled template alternates literal CSS and @role@ placeholders.
    for (i, part) in theme.split('@').enumerate() {
        css.push_str(if i % 2 == 0 { part } else { &values[part] });
    }
    css
}
pub fn apply(c: &Config, area: &TypingArea, provider: &gtk::CssProvider) {
    let colors = resolved(c);
    let css = stylesheet(&colors);
    area.configure(c.display, c.smooth);
    area.set_style(
        &[
            colors[8], colors[9], colors[10], colors[11], colors[7], colors[0],
        ],
        &c.font,
        c.smooth,
    );
    provider.load_from_data(&css);
}
pub fn theme(c: &Config, area: &TypingArea) -> gtk::CssProvider {
    let provider = gtk::CssProvider::new();
    apply(c, area, &provider);
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().unwrap(),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    provider
}
fn snapshot_colors(c: &Config) -> crate::config::Colors {
    ROLES
        .iter()
        .zip(resolved(c))
        .map(|((key, _, _, _), v)| ((*key).to_owned(), hex(v)))
        .collect()
}
fn choose(cfg: &mut Config, index: usize) {
    cfg.good.clear();
    cfg.bad.clear();
    cfg.active = index.checked_sub(PRESETS.len());
    if let Some(i) = cfg.active {
        cfg.colors = cfg.profiles[i].colors.clone();
        cfg.theme = cfg.profiles[i].theme;
    } else {
        cfg.theme = index;
        cfg.colors.clear();
    }
}

// Use the popup list's factory only. Hovering the collapsed dropdown or
// recycling a row must never mutate the draft or write to disk.
fn preview_list(
    owner: &Rc<crate::Practice>,
    draft: Rc<RefCell<Config>>,
) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    let weak = Rc::downgrade(owner);
    factory.connect_setup(move |_, item| {
        let text = gtk::Label::new(None);
        text.set_xalign(0.);
        text.set_hexpand(true);
        let motion = gtk::EventControllerMotion::new();
        let row = item.downgrade();
        let d = draft.clone();
        let p = weak.clone();
        motion.connect_enter(move |_, _, _| {
            let (Some(row), Some(p)) = (row.upgrade(), p.upgrade()) else {
                return;
            };
            let index = row.position() as usize;
            let mut cfg = d.borrow().clone();
            if index < PRESETS.len() + cfg.profiles.len() {
                choose(&mut cfg, index);
                apply(&cfg, &p.area, &p.provider);
            }
        });
        let p = weak.clone();
        let d = draft.clone();
        let hovered = Rc::new(Cell::new(false));
        let entered = hovered.clone();
        motion.connect_enter(move |_, _, _| entered.set(true));
        let restore = Rc::new(move || {
            if hovered.replace(false)
                && let Some(p) = p.upgrade()
                && p.flow.panel.get() == Some(crate::Drawer::Themes)
            {
                apply(&d.borrow(), &p.area, &p.provider);
            }
        });
        let leave = restore.clone();
        motion.connect_leave(move |_| leave());
        text.connect_unmap(move |_| restore());
        text.add_controller(motion);
        item.set_child(Some(&text));
    });
    factory.connect_bind(|_, item| {
        if let Some(text) = item.child().and_downcast::<gtk::Label>()
            && let Some(name) = item.item().and_downcast::<gtk::StringObject>()
        {
            text.set_text(&name.string());
        }
    });
    factory
}
pub fn editor(
    owner: &Rc<crate::Practice>,
    v: &Panel,
    area: &TypingArea,
    provider: &gtk::CssProvider,
    c: &Config,
    save: impl Fn(Config) + 'static,
) {
    let draft = Rc::new(RefCell::new(c.clone()));
    let grid = gtk::Grid::builder()
        .column_spacing(22)
        .row_spacing(6)
        .build();
    let reset = button(c.t("Сбросить цвета", "Reset colors"));
    let names = gtk::StringList::new(&PRESETS);
    for profile in &c.profiles {
        names.append(&profile.name);
    }
    let presets = gtk::DropDown::new(Some(names.clone()), None::<gtk::Expression>);
    presets.set_selected(c.active.map_or(c.theme, |i| PRESETS.len() + i) as u32);
    presets.set_list_factory(Some(&preview_list(owner, draft.clone())));
    let name = gtk::Entry::new();
    name.set_max_length(48);
    name.set_placeholder_text(Some(c.t("Имя нового профиля", "New profile name")));
    if let Some(i) = c.active {
        name.set_text(&c.profiles[i].name);
    }
    let new = button(c.t("Создать", "New"));
    let copy = button(c.t("Дублировать", "Duplicate"));
    let delete = button(c.t("Удалить", "Delete"));
    delete.set_sensitive(c.active.is_some());
    let manage = Panel::new(Horizontal, 8);
    v.append(&name);
    name.set_hexpand(true);
    for w in [
        new.upcast_ref::<gtk::Widget>(),
        copy.upcast_ref(),
        delete.upcast_ref(),
    ] {
        manage.append(w);
    }
    let tools = Panel::new(Horizontal, 12);
    presets.set_hexpand(true);
    tools.append(&presets);
    tools.append(&reset);
    v.prepend(&tools);
    v.append(&manage);
    let accept = button(c.t("Сохранить", "Save"));
    accept.add_css_class("primary");
    let mut fields = Vec::new();
    let invalid = Rc::new(Cell::new(0i32));
    let changing = Rc::new(Cell::new(false));
    for (i, (&(key, ru, en, _), color)) in ROLES.iter().zip(resolved(c)).enumerate() {
        let row = Panel::new(Horizontal, 8);
        let caption = label(c.t(ru, en), "dim");
        caption.set_xalign(0.);
        caption.set_hexpand(true);
        let chip = gtk::MenuButton::new();
        let swatch = gtk::DrawingArea::new();
        swatch.set_size_request(28, 20);
        row.append(&swatch);
        let pop = gtk::Popover::new();
        let sliders = Panel::new(gtk::Orientation::Vertical, 6);
        let rgb = [color.red(), color.green(), color.blue()].map(|v| {
            let scale = gtk::Scale::with_range(Horizontal, 0., 255., 1.);
            scale.set_value((v * 255.).round().into());
            scale.set_width_request(180);
            sliders.append(&scale);
            scale
        });
        pop.set_child(Some(&sliders));
        chip.set_popover(Some(&pop));
        let input = gtk::Entry::new();
        input.set_width_chars(8);
        input.set_max_length(7);
        input.set_text(&hex(color));
        input.add_css_class("hex");
        input.set_tooltip_text(Some(c.t(ru, en)));
        let weak = input.downgrade();
        swatch.set_draw_func(move |_, cr, _, _| {
            if let Some(w) = weak.upgrade()
                && let Some(c) = parse(&w.text())
            {
                cr.set_source_rgb(c.red().into(), c.green().into(), c.blue().into());
                let _ = cr.paint();
            }
        });
        let updating = Rc::new(Cell::new(false));
        for (channel, name) in rgb.iter().zip(["Red", "Green", "Blue"]) {
            channel.set_tooltip_text(Some(name));
            let weak = input.downgrade();
            let busy = updating.clone();
            let scales = rgb.each_ref().map(|s| s.downgrade());
            channel.connect_value_changed(move |_| {
                if !busy.get()
                    && let Some(input) = weak.upgrade()
                {
                    let [r, g, b] = scales
                        .each_ref()
                        .map(|w| w.upgrade().map_or(0, |v| v.value().round() as u8));
                    input.set_text(&format!("#{r:02x}{g:02x}{b:02x}"));
                }
            });
        }
        let (draft, area, provider, btn, bad, changing) = (
            draft.clone(),
            area.clone(),
            provider.clone(),
            accept.clone(),
            invalid.clone(),
            changing.clone(),
        );
        row.append(&caption);
        row.append(&chip);
        row.append(&input);
        grid.attach(&row, 0, i as i32, 1, 1);
        input.connect_changed(move |w| {
            let text = w.text();
            let color = parse(&text).filter(|_| text.len() == 7 && text.starts_with('#'));
            if w.has_css_class("invalid") != color.is_none() {
                bad.set(bad.get() + if color.is_none() { 1 } else { -1 });
                if color.is_none() {
                    w.add_css_class("invalid")
                } else {
                    w.remove_css_class("invalid")
                }
                btn.set_sensitive(bad.get() == 0);
            }
            if let Some(value) = color {
                swatch.queue_draw();
                updating.set(true);
                for (s, v) in rgb.iter().zip([value.red(), value.green(), value.blue()]) {
                    s.set_value((v * 255.).round().into());
                }
                updating.set(false);
                if !changing.get() {
                    let mut cfg = draft.borrow_mut();
                    cfg.colors.insert(key.into(), hex(value));
                    apply(&cfg, &area, &provider);
                }
            }
        });
        fields.push(input);
    }
    v.append(&accept);
    v.append(&grid);
    let d = draft.clone();
    let a = area.clone();
    let css = provider.clone();
    let reload = Rc::new(move || {
        let cfg = d.borrow();
        changing.set(true);
        for (f, color) in fields.iter().zip(resolved(&cfg)) {
            f.set_text(&hex(color));
        }
        changing.set(false);
        apply(&cfg, &a, &css)
    });
    let d = draft.clone();
    let r = reload.clone();
    reset.connect_clicked(move |_| {
        let mut cfg = d.borrow_mut();
        cfg.colors.clear();
        cfg.good.clear();
        cfg.bad.clear();
        drop(cfg);
        r()
    });
    let d = draft.clone();
    let field = name.clone();
    let del = delete.downgrade();
    let programmatic = Rc::new(Cell::new(false));
    let editing = programmatic.clone();
    let owner = Rc::downgrade(owner);
    presets.connect_selected_notify(move |w| {
        let index = w.selected() as usize;
        let mut cfg = d.borrow_mut();
        if index >= PRESETS.len() + cfg.profiles.len() {
            return;
        }
        if let Some(i) = cfg.active {
            cfg.profiles[i].colors = snapshot_colors(&cfg);
        }
        choose(&mut cfg, index);
        field.set_text(cfg.active.map_or("", |i| cfg.profiles[i].name.as_str()));
        if !editing.get()
            && let Some(p) = owner.upgrade()
        {
            let mut saved = p.config.borrow_mut();
            let saved_index = if let Some(i) = cfg.active {
                saved
                    .profiles
                    .iter()
                    .position(|v| v.name == cfg.profiles[i].name)
                    .map(|pos| PRESETS.len() + pos)
            } else {
                Some(index)
            };
            if let Some(idx) = saved_index {
                choose(&mut saved, idx);
                drop(saved);
                p.persist();
            }
        }
        if let Some(btn) = del.upgrade() {
            btn.set_sensitive(cfg.active.is_some());
        }
        drop(cfg);
        reload()
    });
    for (button, duplicate) in [(new, false), (copy, true)] {
        let d = draft.clone();
        let list = names.clone();
        let editing = programmatic.clone();
        let dropdown = presets.clone();
        let field = name.clone();
        button.connect_clicked(move |_| {
            let mut cfg = d.borrow_mut();
            let base = if duplicate {
                cfg.active
                    .map_or(PRESETS[cfg.theme], |i| cfg.profiles[i].name.as_str())
            } else {
                cfg.t("Профиль", "Profile")
            };
            let mut n = 1;
            let mut title = format!("{base} {n}");
            if !duplicate
                && cfg.active.is_none()
                && !field.text().trim().is_empty()
                && !PRESETS.contains(&field.text().trim())
            {
                title = field.text().trim().to_owned();
            }
            let taken: std::collections::HashSet<_> =
                cfg.profiles.iter().map(|p| p.name.as_str()).collect();
            while taken.contains(title.as_str()) {
                n += 1;
                title = format!("{base} {n}");
            }
            let colors = snapshot_colors(&cfg);
            let theme = cfg.theme;
            cfg.profiles.push(crate::config::Profile {
                name: title.clone(),
                theme,
                colors,
            });
            let index = PRESETS.len() + cfg.profiles.len() - 1;
            drop(cfg);
            list.append(&title);
            editing.set(true);
            dropdown.set_selected(index as u32);
            editing.set(false);
            field.grab_focus();
            field.select_region(0, -1);
        });
    }
    let d = draft.clone();
    delete.connect_clicked(move |_| {
        let Some(i) = d.borrow().active else { return };
        let theme = d.borrow().theme;
        programmatic.set(true);
        presets.set_selected(theme as u32);
        programmatic.set(false);
        d.borrow_mut().profiles.remove(i);
        names.remove((PRESETS.len() + i) as u32);
    });
    let error = label("", "invalid");
    error.set_wrap(true);
    v.insert_child_after(&error, Some(&accept));
    accept.connect_clicked(move |_| {
        let mut cfg = draft.borrow().clone();
        let mut title = name.text().trim().to_owned();
        if cfg.active.is_some() || !title.is_empty() || !cfg.colors.is_empty() {
            if title.is_empty() && cfg.active.is_none() {
                title = format!("{} {}", cfg.t("Профиль", "Profile"), cfg.profiles.len() + 1);
            }
            if title.is_empty()
                || PRESETS.contains(&title.as_str())
                || cfg
                    .profiles
                    .iter()
                    .enumerate()
                    .any(|(i, p)| Some(i) != cfg.active && p.name == title)
            {
                error.set_text(cfg.t(
                    "Введите уникальное имя профиля",
                    "Choose a unique profile name",
                ));
                return;
            }
            let profile = crate::config::Profile {
                name: title,
                theme: cfg.theme,
                colors: snapshot_colors(&cfg),
            };
            if let Some(i) = cfg.active {
                cfg.profiles[i] = profile;
            } else {
                cfg.active = Some(cfg.profiles.len());
                cfg.profiles.push(profile);
            }
        }
        save(cfg);
    });
}

#[test]
fn palettes_and_legacy_settings() {
    let mut c: Config = toml::from_str("good = '#abcdef'\nbad = '#010203'").unwrap();
    for i in 0..PRESETS.len() {
        c.theme = i;
        let a = resolved(&c);
        assert_eq!(hex(a[9]), "#abcdef");
        assert_eq!(hex(a[10]), "#010203");
        assert_eq!(a.len(), ROLES.len());
        let mut expected = include_str!("theme.css").to_owned();
        for ((key, _, _, _), color) in ROLES.iter().zip(&a) {
            expected = expected.replace(&format!("@{key}@"), &hex(*color));
        }
        assert_eq!(stylesheet(&a), expected);
        for (key, _, _, _) in ROLES {
            assert!(
                include_str!("theme.css").contains(&format!("@{key}@"))
                    || matches!(*key, "target" | "correct" | "error" | "caret")
            );
        }
    }
    c.theme = 2;
    c.colors.insert("background".into(), "not a color".into());
    c.colors.insert("correct".into(), "#012345".into());
    let cfg: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
    assert_eq!(hex(resolved(&cfg)[0]), "#000000");
    assert_eq!(hex(resolved(&cfg)[9]), "#012345");
}
