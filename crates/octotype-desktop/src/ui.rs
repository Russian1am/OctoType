use crate::config::Config;
use gtk::{Box as Panel, Orientation::*, prelude::*};
use octotype_core::{code, decode, learner::Model};
pub fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l
}
pub fn set_changed(label: &gtk::Label, text: &str) {
    if label.text().as_str() != text {
        label.set_text(text);
    }
}
pub fn button(text: &str) -> gtk::Button {
    gtk::Button::with_label(text)
}
pub struct Keyboard {
    pub view: Panel,
    pub ru: bool,
    keys: std::collections::HashMap<u8, gtk::Label>,
}
impl Keyboard {
    pub fn new(ru: bool, heat: Option<(&octotype_storage::Report, bool)>) -> Self {
        let view = Panel::new(Vertical, 6);
        view.set_halign(gtk::Align::Center);
        let mut keys = std::collections::HashMap::with_capacity(34);
        let rows = if ru {
            ["ёйцукенгшщзхъ", "фывапролджэ", "ячсмитьбю"]
        } else {
            ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
        };
        for row in std::iter::once("1234567890").chain(rows) {
            let r = Panel::new(Horizontal, 6);
            r.set_halign(gtk::Align::Center);
            for (i, ch) in row.chars().enumerate() {
                let k = label(&ch.to_uppercase().to_string(), "key");
                if let Some((data, pace)) = heat {
                    crate::statistics::heat_key(&k, ch, data, pace);
                } else {
                    k.add_css_class(
                        [
                            "f0", "f1", "f2", "f3", "f3", "f3", "f3", "f2", "f1", "f0", "f0", "f0",
                        ][i.saturating_sub(usize::from(row.starts_with('ё')))],
                    )
                }
                r.append(&k);
                keys.insert(code(ch), k);
            }
            view.append(&r)
        }
        {
            let space = label("␣", "key");
            space.set_size_request(254, 30);
            space.set_halign(gtk::Align::Center);
            if let Some((data, pace)) = heat {
                crate::statistics::heat_key(&space, ' ', data, pace);
            }
            view.append(&space);
            keys.insert(code(' '), space);
        }
        Self { view, ru, keys }
    }
    pub fn light(&self, old: Option<char>, next: Option<char>) {
        let (old, next) = (old.map(code), next.map(code));
        if old == next {
            return;
        }
        if let Some(k) = old.and_then(|id| self.keys.get(&id)) {
            k.remove_css_class("active")
        }
        if let Some(k) = next.and_then(|id| self.keys.get(&id)) {
            k.add_css_class("active")
        }
    }
}
pub fn weak(m: &Model) -> String {
    (1..=3)
        .filter_map(|k| m.weakest(k, 5).map(decode))
        .collect::<Vec<_>>()
        .join("   ·   ")
}
pub fn modes(_: &Config) -> [&'static str; 19] {
    [
        "Adaptive words",
        "Microdrill",
        "Accuracy",
        "Speed",
        "Smoothness",
        "Spaced review",
        "Text transfer",
        "Programming",
        "Numbers & symbols",
        "Learn the keys",
        "Retraining",
        "Benchmark",
        "Custom text",
        "Full text",
        "Free Practice",
        "Exam",
        "Weak Keys",
        "Rhythm",
        "Race",
    ]
}
/// GTK's frame clock owns transitions. Input and timing never wait on animation.
pub fn fade(widget: &impl IsA<gtk::Widget>) {
    if !widget.settings().is_gtk_enable_animations() {
        return;
    }
    widget.set_opacity(0.3);
    let start = std::time::Instant::now();
    widget.add_tick_callback(move |w, _| {
        let t = (start.elapsed().as_secs_f64() / 0.15).min(1.);
        w.set_opacity(1. - 0.7 * (1. - t).powi(2));
        if t >= 1. {
            gtk::glib::ControlFlow::Break
        } else {
            gtk::glib::ControlFlow::Continue
        }
    });
}

pub fn revealer() -> gtk::Revealer {
    gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .transition_duration(160)
        .build()
}
