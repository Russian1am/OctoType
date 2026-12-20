//! Course pages have their own input and checkpoints. Regular practice stays paused.
use super::*;
use course::{Course, Location, Outcome, Progress, Purpose, Role, Task};
use gtk::{Align, StackTransitionType as Motion};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
mod celebrate;
mod drill;
mod pages;
use drill::Drill;

fn load(ru: bool) -> Course {
    serde_json::from_str(if ru {
        include_str!("touch_typing_ru.json")
    } else {
        include_str!("touch_typing_en.json")
    })
    .expect("validated embedded course")
}
fn today() -> i32 {
    let d = glib::DateTime::now_local().unwrap();
    // Use the local calendar date, independent of DST or timezone offset.
    (glib::DateTime::from_utc(d.year(), d.month(), d.day_of_month(), 0, 0, 0.)
        .unwrap()
        .to_unix()
        / 86400) as i32
}
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Level(usize),
    Guide,
    Typing(Location),
    Summary(Location),
}
pub struct Hero {
    owner: std::rc::Weak<Practice>,
    pub visible: Cell<bool>,
    ru: Cell<bool>,
    books: [OnceCell<Course>; 2],
    stack: gtk::Stack,
    page: Cell<Page>,
    drill: RefCell<Option<Drill>>,
    held: RefCell<HashSet<u32>>,
    failures: RefCell<HashMap<String, u8>>,
    action: RefCell<Option<gtk::Button>>,
}
impl Practice {
    pub(super) fn flush_courses(&self) {
        for (i, dirty) in self.dirty_courses.iter().enumerate() {
            if dirty.get()
                && self
                    .worker
                    .borrow()
                    .as_ref()
                    .is_some_and(|w| w.save_course(i as u8, &self.courses.borrow()[i]))
            {
                dirty.set(false)
            }
        }
    }
    pub(super) fn open_course(self: &Rc<Self>) {
        self.close_panel();
        self.exit_audio();
        let h = self.hero.get_or_init(|| Hero::new(self));
        h.visible.set(true);
        h.failures.borrow_mut().clear();
        h.held.borrow_mut().clear();
        h.home();
        self.stack
            .set_transition_duration(if self.config.borrow().smooth { 360 } else { 0 });
        self.stack.set_visible_child_full("hero", Motion::SlideUp);
        self.sync_gate();
    }
}
impl Hero {
    fn new(p: &Rc<Practice>) -> Rc<Self> {
        let stack = gtk::Stack::new();
        stack.set_hhomogeneous(false);
        stack.set_vhomogeneous(false);
        p.stack.add_named(&stack, Some("hero"));
        let h = Rc::new(Self {
            owner: Rc::downgrade(p),
            visible: Cell::new(false),
            ru: Cell::new(p.rules.get().ru),
            books: Default::default(),
            stack,
            page: Cell::new(Page::Home),
            drill: Default::default(),
            held: Default::default(),
            failures: Default::default(),
            action: Default::default(),
        });
        let weak = Rc::downgrade(&h);
        p.win.upgrade().unwrap().connect_is_active_notify(move |w| {
            if !w.is_active()
                && let Some(h) = weak.upgrade()
                && h.visible.get()
            {
                h.held.borrow_mut().clear();
                if let Some(d) = h.drill.borrow_mut().as_mut() {
                    d.interrupt(&h)
                }
            }
        });
        h
    }
    fn book(&self) -> &Course {
        let ru = self.ru.get();
        self.books[ru as usize].get_or_init(|| load(ru))
    }
    fn t<'a>(&self, ru: &'a str, en: &'a str) -> &'a str {
        if self.ru.get() { ru } else { en }
    }
    fn progress<R>(&self, f: impl FnOnce(&Progress) -> R) -> R {
        let p = self.owner.upgrade().unwrap();
        f(&p.courses.borrow()[self.ru.get() as usize])
    }
    fn change<R>(&self, f: impl FnOnce(&mut Progress) -> R) -> R {
        let p = self.owner.upgrade().unwrap();
        let i = self.ru.get() as usize;
        let result = f(&mut p.courses.borrow_mut()[i]);
        p.dirty_courses[i].set(true);
        p.flush_courses();
        result
    }
    fn back(self: &Rc<Self>) {
        match self.page.get() {
            Page::Home => {
                let Some(p) = self.owner.upgrade() else {
                    return;
                };
                self.visible.set(false);
                p.stack
                    .set_visible_child_full("practice", Motion::SlideDown);
                p.area.grab_focus();
                p.sync_gate();
            }
            Page::Guide | Page::Level(_) => self.home(),
            Page::Typing((i, _)) | Page::Summary((i, _)) => self.level(i),
        }
    }
    fn show(&self, page: Page, content: &Panel) {
        let Some(p) = self.owner.upgrade() else {
            return;
        };
        let smooth = p.config.borrow().smooth;
        let old = self.page.replace(page);
        let motion = if page == old || matches!(page, Page::Summary(_)) {
            Motion::Crossfade
        } else if page == Page::Home
            || matches!(old, Page::Typing(_) | Page::Summary(_)) && matches!(page, Page::Level(_))
        {
            Motion::SlideRight
        } else {
            Motion::SlideLeft
        };
        let scroll = gtk::ScrolledWindow::builder()
            .child(content)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        self.stack.set_transition_type(motion);
        self.stack
            .set_transition_duration(if smooth { 260 } else { 0 });
        let previous = self.stack.visible_child();
        self.stack.add_child(&scroll);
        self.stack.set_visible_child(&scroll);
        content.set_focusable(true);
        content.grab_focus();
        if smooth {
            fade(content);
        }
        if let Some(previous) = previous {
            let stack = self.stack.downgrade();
            glib::timeout_add_local_once(Duration::from_millis(340), move || {
                if let Some(stack) = stack.upgrade() {
                    stack.remove(&previous)
                }
            });
        }
    }
    fn connect(self: &Rc<Self>, b: &gtk::Button, f: impl Fn(&Rc<Self>) + 'static) {
        let weak = Rc::downgrade(self);
        b.set_focus_on_click(false);
        b.connect_clicked(move |_| {
            if let Some(h) = weak.upgrade()
                && h.visible.get()
            {
                f(&h)
            }
        });
    }
    fn primary(self: &Rc<Self>, text: &str, f: impl Fn(&Rc<Self>) + 'static) -> gtk::Button {
        let b = button(text);
        b.add_css_class("primary");
        b.set_valign(Align::Center);
        self.connect(&b, f);
        self.action.replace(Some(b.clone()));
        b
    }
    pub fn release(&self, id: u32) {
        self.held.borrow_mut().remove(&id);
    }
    pub fn key(
        self: &Rc<Self>,
        k: gdk::Key,
        id: u32,
        mods: gdk::ModifierType,
    ) -> glib::Propagation {
        use glib::Propagation::*;
        if k == gdk::Key::Escape {
            self.back();
            return Stop;
        }
        if k == gdk::Key::F11 {
            if let Some(p) = self.owner.upgrade() {
                p.fullscreen()
            }
            return Stop;
        }
        if !matches!(self.page.get(), Page::Typing(_)) {
            let action = self.action.borrow().clone();
            if matches!(k, gdk::Key::Return | gdk::Key::KP_Enter)
                && let Some(b) = action
                && !self
                    .stack
                    .root()
                    .and_then(|r| r.focus())
                    .is_some_and(|w| w.is::<gtk::Button>())
            {
                b.emit_clicked();
                return Stop;
            }
            return Proceed;
        }
        if !self.held.borrow_mut().insert(id) {
            return Stop;
        }
        if k == gdk::Key::F1 {
            if let Some(d) = self.drill.borrow_mut().as_mut() {
                d.toggle(self);
            }
        } else if !mods.intersects(
            gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::ALT_MASK
                | gdk::ModifierType::SUPER_MASK,
        ) && let Some(ch) = k.to_unicode().filter(|c| !c.is_control())
        {
            self.type_char(ch);
        }
        Stop
    }
}

#[cfg(test)]
mod tests;
