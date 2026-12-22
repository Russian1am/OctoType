use crate::config::{DisplayOptions, Scroll};
use gtk::{
    gdk::RGBA,
    glib,
    graphene::{Point, Rect},
    pango,
    prelude::*,
    subclass::prelude::*,
};
use octotype_core::segments::segments;
use octotype_core::typing::Session;
use std::{
    cell::{Cell, RefCell},
    time::Instant,
};
// The shaped text and typed runs stay still while the caret animates.
// keys also changes on Backspace and on Rhythm retries at the same position.
#[derive(PartialEq)]
struct PaintedRange {
    keys: u32,
    start: usize,
    end: usize,
    y: f32,
    height: f32,
}
struct Geometry {
    width: i32,
    height: i32,
    prefix: usize,
    range: std::ops::Range<usize>,
    scroll: Scroll,
    layout: pango::Layout,
    boxes: Vec<Rect>,
    offsets: Vec<i32>,
    // Maximum bottom up to each row and its exclusive character end.
    rows: Vec<(f32, usize)>,
    layers: [Option<gtk::gsk::RenderNode>; 5],
    typed: Option<(PaintedRange, gtk::gsk::RenderNode)>,
    size: (i32, i32),
    // At most seven visible lines, plus a clipped line at either edge.
    numbers: Vec<(usize, pango::Layout, i32, i32)>,
}
impl Geometry {
    fn new(obj: &TypingArea, session: &Session, width: i32, font: &str) -> Self {
        let scroll = obj.imp().options.get().scroll;
        let range = if scroll == Scroll::Sentence {
            let mut index = obj.imp().sentences.borrow_mut();
            let parts = index.get_or_insert_with(|| segments(&session.target));
            let pos = session.cursor().min(session.target.len().saturating_sub(1));
            let part = parts.partition_point(|r| r.end <= pos);
            parts.get(part).cloned().unwrap_or(0..0)
        } else {
            0..session.target.len()
        };
        let past = obj.imp().past.borrow();
        let prefix = if matches!(scroll, Scroll::Code | Scroll::Line) {
            past.len()
        } else {
            0
        };
        let count = range.len() + prefix;
        let letters = past[..prefix]
            .iter()
            .map(|(ch, _)| *ch)
            .chain(session.target[range.clone()].iter().copied());
        let mut text = String::with_capacity(count * if session.ru { 2 } else { 1 });
        if scroll == Scroll::Code {
            let mut lines: Vec<_> = letters.collect();
            let mut start = 0;
            // Make block boundaries independent of wrapping in the previous block.
            while start < lines.len() {
                let end = if obj.imp().continuous.get() {
                    lines[start..]
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| **c == ' ')
                        .nth(29)
                        .map_or(lines.len(), |(i, _)| start + i + 1)
                } else {
                    lines.len()
                };
                for segment in segments(&lines[start..end]) {
                    if start + segment.end < lines.len() {
                        lines[start + segment.end - 1] = '\n';
                    }
                }
                start = end;
            }
            text.extend(lines);
        } else {
            text.extend(letters);
        }
        let layout = obj.create_pango_layout(Some(&text));
        layout.set_font_description(Some(&pango::FontDescription::from_string(font)));
        layout.set_wrap(pango::WrapMode::WordChar);
        if scroll != Scroll::Line {
            layout.set_width(width * pango::SCALE);
        }
        let height = obj.height();
        let spacing = if scroll == Scroll::Code {
            let row = layout.index_to_pos(0).height() / pango::SCALE;
            ((height - 7 * row) / 6).clamp(0, 12)
        } else {
            22
        };
        let spacing = if obj.imp().opponent.get().is_some() {
            spacing.max(7)
        } else {
            spacing
        };
        layout.set_spacing(spacing * pango::SCALE);
        let px = |v: i32| v as f32 / pango::SCALE as f32;
        let mut offsets = Vec::with_capacity(count + 1);
        offsets.extend(
            text.char_indices()
                .map(|(i, _)| i as i32)
                .chain([text.len() as i32]),
        );
        // Pango iterates in visual order. For complex clusters or reordered
        // runs retain the logical cursor positions supplied by index_to_pos.
        let mut iter = layout.iter();
        let mut sequential = text.chars().all(|c| {
            c.is_ascii()
                || ('А'..='я').contains(&c)
                || matches!(c, 'ё' | 'Ё' | '«' | '»' | '—' | '–' | '…' | '“' | '”' | '’')
        });
        let mut boxes = Vec::with_capacity(count);
        for pair in offsets.windows(2) {
            let at = pair[0];
            let b = if !sequential || iter.index() != at {
                layout.index_to_pos(at)
            } else if text.as_bytes()[at as usize] == b'\n'
                || text.as_bytes().get(pair[1] as usize) == Some(&b'\n')
            {
                // next_cluster skips paragraph separators, next_char visits them.
                let b = iter.char_extents();
                sequential = iter.next_char();
                b
            } else {
                let b = iter.cluster_extents().1;
                sequential = iter.next_cluster();
                let next = if sequential {
                    iter.index()
                } else {
                    text.len() as i32
                };
                if next == pair[1] {
                    b
                } else {
                    layout.index_to_pos(at)
                }
            };
            boxes.push(Rect::new(
                px(b.x()),
                px(b.y()),
                px(b.width()).max(2.),
                px(b.height()),
            ));
        }

        let mut rows = Vec::new();
        let mut bottom = 0_f32;
        let mut end = 0;
        for row in boxes.chunk_by(|a, b| a.y() == b.y()) {
            for b in row {
                bottom = bottom.max(b.y() + b.height());
            }
            end += row.len();
            rows.push((bottom, end));
        }
        Self {
            width,
            height,
            prefix,
            range,
            scroll,
            size: layout.pixel_size(),
            layout,
            boxes,
            offsets,
            rows,
            layers: Default::default(),
            typed: None,
            numbers: Vec::new(),
        }
    }

    fn paint_typed(
        &mut self,
        destination: &gtk::Snapshot,
        palette: &[RGBA],
        s: &Session,
        past: &[(char, bool)],
        region: PaintedRange,
    ) {
        if let Some((cached, node)) = &self.typed
            && *cached == region
        {
            destination.append_node(node);
            return;
        }
        let snap = gtk::Snapshot::new();
        let mut i = region.start;
        let typed = &s.typed[self.range.start..];
        let target = &s.target[self.range.clone()];

        let prefix = self.prefix;
        let matched = |i: usize| {
            if i < prefix {
                past[i].1
            } else {
                typed[i - prefix] == target[i - prefix]
            }
        };
        while i < region.end {
            let b = self.boxes[i];
            let ok = matched(i);
            let mut j = i + 1;
            while j < region.end && self.boxes[j].y() == b.y() && matched(j) == ok {
                j += 1
            }
            let end = self.boxes[j - 1];
            let w = end.x() + end.width() - b.x();
            if b.y() + region.y + b.height() > 0. && b.y() + region.y < region.height {
                snap.push_clip(&Rect::new(b.x(), b.y(), w, b.height()));
                self.paint(&snap, palette, if ok { 1 } else { 2 });
                if !ok {
                    snap.append_color(
                        &palette[2],
                        &Rect::new(b.x(), b.y() + b.height() - 2., w, 2.),
                    )
                }
                snap.pop()
            }
            i = j;
        }
        self.typed = snap.to_node().map(|node| {
            destination.append_node(&node);
            (region, node)
        });
    }

    fn half_blind(
        &mut self,
        snap: &gtk::Snapshot,
        palette: &[RGBA],
        end: usize,
        pixel: u8,
        view: Rect,
    ) {
        // Keep the original Pango shaping. Only expose ranges before the scalar boundary.
        let cutoff = self.offsets[end];
        let first = self.first_visible(-view.y());
        let mut start = first;
        while start < self.boxes.len() {
            let b = self.boxes[start];
            if b.y() >= view.y() + view.height() {
                break;
            }
            let stop = if self.scroll == Scroll::Line {
                self.boxes.len()
            } else {
                start + self.boxes[start..].partition_point(|other| other.y() == b.y())
            };
            let (line_no, _) = self.layout.index_to_line_x(self.offsets[start], false);
            if let Some(line) = self.layout.line_readonly(line_no) {
                let left = self.offsets[start];
                let right = self.offsets[stop];
                for (from, to, hidden) in [
                    (left, cutoff.min(right), false),
                    (left.max(cutoff), right, true),
                ] {
                    if from >= to {
                        continue;
                    }
                    for range in line.x_ranges(from, to).as_chunks::<2>().0 {
                        let x = range[0] as f32 / pango::SCALE as f32;
                        let w = (range[1] - range[0]) as f32 / pango::SCALE as f32;
                        if w <= 0. {
                            continue;
                        }
                        let Some(rect) = Rect::new(x, b.y(), w, b.height()).intersection(&view)
                        else {
                            continue;
                        };
                        if hidden {
                            mosaic(snap, rect, palette[0], pixel);
                        } else {
                            snap.push_clip(&rect);
                            self.paint(snap, palette, 0);
                            snap.pop();
                        }
                    }
                }
            }
            start = stop;
        }
    }
    fn first_visible(&self, offset: f32) -> usize {
        let hidden = self
            .rows
            .partition_point(|(bottom, _)| *bottom + offset <= 0.);
        if hidden == 0 {
            0
        } else {
            self.rows[hidden - 1].1
        }
    }

    // One immutable node per used text colour. Clips share its glyph runs.
    fn paint(&mut self, snap: &gtk::Snapshot, palette: &[RGBA], index: usize) {
        let layer = &mut self.layers[index];
        if layer.is_none() {
            let buffer = gtk::Snapshot::new();
            buffer.append_layout(&self.layout, &palette[index]);
            *layer = buffer.to_node();
        }
        if let Some(node) = layer {
            snap.append_node(node);
        }
    }
}

// A stable pixel mask independent of glyph outlines prevents reading small or narrow letters.
fn mosaic(snap: &gtk::Snapshot, rect: Rect, color: RGBA, pixel: u8) {
    let cr = snap.append_cairo(&rect);
    let step = f64::from(pixel);
    let mut x = (f64::from(rect.x()) / step).floor() * step;
    let top = f64::from(rect.y() + rect.height() * 0.22);
    let end = f64::from(rect.x() + rect.width());
    while x < end {
        let mut y = top;
        while y < top + f64::from(rect.height()) * 0.52 {
            let hash = (x as u32).wrapping_mul(2654435761) ^ (y as u32).wrapping_mul(2246822519);
            let alpha = 0.15 + f64::from(hash >> 28) * 0.035;
            cr.set_source_rgba(
                color.red().into(),
                color.green().into(),
                color.blue().into(),
                alpha,
            );
            cr.rectangle(x, y, step, step);
            let _ = cr.fill();
            y += step;
        }
        x += step;
    }
}

fn draw_cursor(snap: &gtk::Snapshot, mut color: RGBA, b: Rect, x: f32, style: DisplayOptions) {
    let (y, w, h) = (b.y(), b.width(), b.height());
    let t = f32::from(style.thickness).min(w).min(h);
    color.set_alpha(f32::from(style.opacity) / 100.);
    let fill =
        |left, top, width, height| snap.append_color(&color, &Rect::new(left, top, width, height));
    match style.shape {
        1 => fill(x, y + h - t, w, t),
        2 => fill(x, y, w, h),
        3 => {
            fill(x, y, w, t);
            fill(x, y + h - t, w, t);
            fill(x, y, t, h);
            fill(x + w - t, y, t, h);
        }
        _ => fill(x - t / 2., y, t, h),
    }
}
#[derive(Default, Clone, Copy)]
struct Motion {
    start: f32,
    end: f32,
    since: Option<Instant>,
    duration: f32,
}
impl Motion {
    fn sample(&self, now: Instant) -> f32 {
        let Some(t) = self.since else { return self.end };
        let fraction = (now.saturating_duration_since(t).as_secs_f32() / self.duration).min(1.);
        self.end + (self.start - self.end) * (1. - fraction).powi(3)
    }
    fn update(&mut self, to: f32, duration: f32, animate: bool) -> f32 {
        let now = Instant::now();
        if !animate {
            *self = Self {
                end: to,
                ..Self::default()
            };
        } else if self.end != to {
            *self = Self {
                start: self.sample(now),
                end: to,
                since: Some(now),
                duration,
            };
        }
        let value = self.sample(now);
        if (value - to).abs() < 0.1 {
            self.since = None;
            to
        } else {
            value
        }
    }
}
mod imp {
    use super::*;
    #[derive(Default)]
    pub struct Area {
        pub surface: glib::WeakRef<gtk::Overlay>,
        pub deck: glib::WeakRef<gtk::Box>,
        pub session: RefCell<Option<Session>>,
        pub(super) cache: RefCell<Option<Geometry>>,
        pub(super) sentences: RefCell<Option<Vec<std::ops::Range<usize>>>>,
        pub font: RefCell<String>,
        pub colors: RefCell<Vec<RGBA>>,
        pub first: Cell<Option<Instant>>,
        pub options: Cell<DisplayOptions>,
        pub hidden: Cell<bool>,
        pub blink: RefCell<Option<glib::SourceId>>,
        pub animated: Cell<bool>,
        pub(super) pan: RefCell<Motion>,
        pub(super) caret: RefCell<Motion>,
        pub tick: Cell<bool>,
        pub continuous: Cell<bool>,
        pub opponent: Cell<Option<usize>>,
        pub past: RefCell<Vec<(char, bool)>>,
        pub blocked: Cell<bool>,
        pub(super) blur: RefCell<Motion>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Area {
        const NAME: &'static str = "OctoTypeTypingArea";
        type Type = super::TypingArea;
        type ParentType = gtk::Widget;
    }
    impl ObjectImpl for Area {
        fn dispose(&self) {
            if let Some(source) = self.blink.take() {
                source.remove();
            }
        }
    }
    impl WidgetImpl for Area {
        fn snapshot(&self, snap: &gtk::Snapshot) {
            let obj = self.obj();
            let binding = self.session.borrow();
            let Some(s) = binding.as_ref() else { return };
            let options = self.options.get();
            let scroll = options.scroll;
            let block = obj.block_width();
            let gutter = if scroll == Scroll::Code { 60 } else { 0 };
            let width = block - gutter;
            if width < 1 {
                return;
            }
            let mut cache = self.cache.borrow_mut();
            let fresh = cache.as_ref().is_none_or(|g| {
                g.width != width
                    || (scroll == Scroll::Code && g.height != obj.height())
                    || g.scroll != scroll
                    || !g
                        .range
                        .contains(&s.cursor().min(s.target.len().saturating_sub(1)))
            });
            if fresh {
                let sentence_change = scroll == Scroll::Sentence
                    && cache
                        .as_ref()
                        .is_some_and(|g| g.scroll == scroll && g.width == width);
                *cache = Some(Geometry::new(&obj, s, width, &self.font.borrow()));
                if sentence_change {
                    crate::ui::fade(&*obj);
                }
            }
            let g = cache.as_mut().unwrap();
            if g.boxes.is_empty() {
                return;
            }
            let typed_end = s.m.pos - g.range.start + g.prefix;
            let pos = s.cursor() - g.range.start + g.prefix;
            let palette = self.colors.borrow();
            let cur = g.boxes[pos.min(g.boxes.len() - 1)];
            let reserve = if self.opponent.get().is_some() {
                7.
            } else {
                0.
            };
            let h = (obj.height() as f32 - reserve).max(0.);
            let total = g.size.1 as f32;
            // The stack slides the whole practice page. Window coordinates
            // during that transition would leave a displaced cached snapshot.
            let center = self
                .surface
                .upgrade()
                .and_then(|surface| {
                    obj.compute_point(&surface, &Point::new(0., 0.))
                        .map(|p| surface.height() as f32 / 2. - p.y())
                })
                .unwrap_or(h / 2.);
            let step = cur.height() + g.layout.spacing() as f32 / pango::SCALE as f32;
            let max_rows = if scroll == Scroll::Code { 7 } else { 3 };
            let symmetric = 2. * center.min(h - center);
            let budget = if scroll != Scroll::Code && symmetric >= cur.height() + step {
                symmetric
            } else {
                h
            };
            let rows = (((budget - cur.height()) / step).floor() as i32 + 1).clamp(1, max_rows);
            let edge = if scroll == Scroll::Code && rows >= 3 {
                step
            } else {
                0.
            };
            let viewport = (total + 2. * edge)
                .min(h)
                .min(cur.height() + step * (rows - 1) as f32);
            let top = (center - viewport / 2.).clamp(0., (h - viewport).max(0.));
            let left = (obj.width() - block) as f32 / 2.;
            let mut x = left + gutter as f32;
            let animate = !fresh && obj.settings().is_gtk_enable_animations();
            let mut y = top;
            let line = scroll == Scroll::Line;
            let mut caret = cur.x();
            if line {
                let shift = self.pan.borrow_mut().update(cur.x(), 0.14, animate);
                x = obj.width() as f32 / 2. - cur.width() / 2. - shift;
                caret = shift;
            } else {
                let target = (cur.y() - step * ((rows - 1) / 2) as f32)
                    .clamp(-edge, (total - viewport + edge).max(-edge));
                y -= self.pan.borrow_mut().update(
                    target,
                    0.16,
                    animate && viewport >= 2. * cur.height(),
                );
                if scroll != Scroll::Code {
                    x += ((width - g.size.0).max(0) / 2) as f32;
                }
            }
            let blur = self.blur.borrow_mut().update(
                if self.blocked.get() { 16. } else { 0. },
                0.14,
                animate,
            );
            if blur > 0. {
                snap.push_blur(blur.into());
            }
            let bounds = Rect::new(left - 5., top, block as f32 + 10., viewport);
            snap.push_clip(&bounds);
            if scroll == Scroll::Code {
                let mut tint = palette[3];
                tint.set_alpha(0.11);
                snap.append_color(
                    &tint,
                    &Rect::new(left, cur.y() + y, block as f32, cur.height()),
                );
                let first = g.rows.partition_point(|(bottom, _)| bottom + y < top);
                g.numbers
                    .retain(|(row, ..)| *row >= first && *row < first + 10);
                for (idx, (_, end)) in g.rows.iter().enumerate().skip(first) {
                    let b = g.boxes[end - 1];
                    if b.y() + y + b.height() < top {
                        continue;
                    }
                    if b.y() + y > top + viewport {
                        break;
                    }
                    let slot = g
                        .numbers
                        .iter()
                        .position(|(row, ..)| *row == idx)
                        .unwrap_or_else(|| {
                            let label = obj.create_pango_layout(Some(&(idx + 1).to_string()));
                            label.set_font_description(Some(&pango::FontDescription::from_string(
                                "Monospace 13",
                            )));
                            let (w, h) = label.pixel_size();
                            g.numbers.push((idx, label, w, h));
                            g.numbers.len() - 1
                        });
                    let (_, ref number, nw, nh) = g.numbers[slot];
                    snap.save();
                    snap.translate(&Point::new(
                        x - 18. - nw as f32,
                        y + b.y() + (b.height() - nh as f32) / 2.,
                    ));
                    snap.append_layout(
                        number,
                        if cur.y() == b.y() {
                            &palette[3]
                        } else {
                            &palette[0]
                        },
                    );
                    snap.restore();
                }
            }
            snap.save();
            snap.translate(&Point::new(x, y));
            let cutoff = pos + options.visible as usize;
            let view = Rect::new(left - x - 5., top - y, block as f32 + 10., viewport);
            if options.half && cutoff < g.boxes.len() {
                g.half_blind(snap, &palette, cutoff, options.pixels, view);
            } else {
                g.paint(snap, &palette, 0);
            }
            let start = if line {
                g.boxes.partition_point(|b| b.x() + b.width() < view.x())
            } else {
                g.first_visible(y - top)
            };
            if start < typed_end {
                let region = PaintedRange {
                    keys: s.m.keys,
                    start,
                    end: typed_end,
                    y,
                    height: h,
                };
                g.paint_typed(snap, &palette, s, &self.past.borrow(), region);
            }
            if s.complete() {
                self.caret.borrow_mut().since = None;
                self.pan.borrow_mut().since = None;
            } else {
                let forward = self.caret.borrow().end <= caret;
                let caret = self.caret.borrow_mut().update(
                    caret,
                    0.21 - f32::from(options.speed) * 0.01,
                    animate && !line && self.animated.get() && forward,
                );
                if (self.pan.borrow().since.is_some() || self.caret.borrow().since.is_some())
                    && !self.tick.replace(true)
                {
                    obj.add_tick_callback(|area, _| {
                        let a = area.imp();
                        if a.pan.borrow().since.is_none() && a.caret.borrow().since.is_none() {
                            a.tick.set(false);
                            return glib::ControlFlow::Break;
                        }
                        area.queue_draw();
                        glib::ControlFlow::Continue
                    });
                }
                if !self.hidden.get() {
                    draw_cursor(snap, palette[3], cur, caret, options);
                    if options.shape == 2 && (!options.half || caret <= cur.x()) {
                        snap.push_clip(&Rect::new(caret, cur.y(), cur.width(), cur.height()));
                        g.paint(snap, &palette, 4);
                        snap.pop();
                    }
                }
            }
            snap.restore();
            // Fade to the actual theme background over just the outer cells.
            if edge > 0. || line {
                let color = palette[5];
                let mut clear = color;
                clear.set_alpha(0.);
                let stops = [
                    gtk::gsk::ColorStop::new(0., color),
                    gtk::gsk::ColorStop::new(1., clear),
                ];
                for side in [0., 1.] {
                    let dir = 1. - 2. * side;
                    let (x0, y0) = (bounds.x() + side * bounds.width(), top + side * viewport);
                    let (start, end) = if line {
                        let at = g.boxes.partition_point(|b| x + b.x() + b.width() < x0);
                        let cell = g.boxes[at.min(g.boxes.len() - 1)].width();
                        (Point::new(x0, 0.), Point::new(x0 + dir * cell, 0.))
                    } else {
                        (Point::new(0., y0), Point::new(0., y0 + dir * cur.height()))
                    };
                    snap.append_linear_gradient(&bounds, &start, &end, &stops);
                }
            }
            snap.pop();
            if let Some(at) = self.opponent.get()
                && !self.blocked.get()
            {
                // Place the rival under the next cell. Off-screen positions
                // stay at the corresponding viewport edge, never scroll the user.
                let cell =
                    g.boxes[at.saturating_sub(g.range.start).min(g.range.len() - 1) + g.prefix];
                let first = at < g.range.start
                    || y + cell.y() + cell.height() <= top
                    || x + cell.x() + cell.width() <= left;
                let last = at >= g.range.end
                    || y + cell.y() >= top + viewport
                    || x + cell.x() >= left + block as f32;
                let (cx, cy) = if first {
                    (left + 7., top + cur.height())
                } else if last {
                    (left + block as f32 - 7., top + viewport)
                } else {
                    (
                        x + cell.x() + cell.width() / 2.,
                        y + cell.y() + cell.height(),
                    )
                };
                let ink = RGBA::new(0.23, 0.78, 0.77, 1.);
                let cx = cx.clamp(left + 6., left + block as f32 - 6.);
                let cy = (cy + 2.).min(h + reserve - 5.);
                for (offset, width) in [(0., 4.), (1., 8.), (2., 12.)] {
                    snap.append_color(&ink, &Rect::new(cx - width / 2., cy + offset, width, 2.));
                }
            }
            if blur > 0. {
                snap.pop();
            }
            if self.first.get().is_none() {
                self.first.set(Some(Instant::now()))
            }
        }
    }
}
glib::wrapper! {pub struct TypingArea(ObjectSubclass<imp::Area>) @extends gtk::Widget,@implements gtk::Accessible,gtk::Buildable,gtk::ConstraintTarget;}
impl TypingArea {
    pub fn set_opponent(&self, position: Option<usize>) {
        if self.imp().opponent.replace(position) != position {
            self.queue_draw();
        }
    }
    pub fn block_width(&self) -> i32 {
        let deck = self
            .imp()
            .deck
            .upgrade()
            .map(|d| d.width())
            .filter(|w| *w > 0)
            .unwrap_or(850);
        (deck * 6 / 5).min(self.width() - 16)
    }
    pub fn configure(&self, options: DisplayOptions, smooth: bool) {
        let imp = self.imp();
        imp.options.set(options);
        imp.animated.set(smooth);
        imp.hidden.set(false);
        if options.blink && imp.blink.borrow().is_none() {
            let weak = self.downgrade();
            imp.blink.replace(Some(glib::timeout_add_local(
                std::time::Duration::from_millis(530),
                move || {
                    let Some(area) = weak.upgrade() else {
                        return glib::ControlFlow::Break;
                    };
                    if area.has_focus() && !area.imp().blocked.get() {
                        let state = area.imp();
                        state.hidden.set(!state.hidden.get());
                        area.queue_draw();
                    }
                    glib::ControlFlow::Continue
                },
            )));
        } else if !options.blink
            && let Some(source) = imp.blink.take()
        {
            source.remove();
        }
        self.queue_draw();
    }
    pub fn set_style(&self, colors: &[RGBA], font: &str, animated: bool) {
        let imp = self.imp();
        let mut cache = imp.cache.borrow_mut();
        if *imp.font.borrow() != font {
            imp.font.replace(font.to_owned());
            *cache = None;
        }
        if *imp.colors.borrow() != colors {
            imp.colors.replace(colors.to_vec());
            if let Some(g) = cache.as_mut() {
                g.layers = Default::default();
                g.typed = None;
            }
        }
        imp.animated.set(animated);
        self.queue_draw();
    }
    pub fn set_blur(&self, blocked: bool) {
        let imp = self.imp();
        if imp.blocked.replace(blocked) == blocked {
            return;
        }
        if blocked {
            self.update_property(&[gtk::accessible::Property::Label("Typing unavailable")]);
        } else if let Some(s) = imp.session.borrow().as_ref() {
            self.update_property(&[gtk::accessible::Property::Label(
                &s.target.iter().collect::<String>(),
            )]);
        }
        self.queue_draw();
        imp.blur.borrow_mut().update(
            if blocked { 16. } else { 0. },
            0.14,
            self.settings().is_gtk_enable_animations(),
        );
        self.add_tick_callback(|area, _| {
            area.queue_draw();
            if area.imp().blur.borrow().since.is_some() {
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });
    }
    pub fn append_block(&self, additional: &str, slide: bool) {
        let mut state = self.imp().session.borrow_mut();
        let s = state.as_mut().unwrap();
        if slide {
            let end = s
                .target
                .iter()
                .enumerate()
                .filter(|(_, ch)| **ch == ' ')
                .nth(29)
                .unwrap()
                .0
                + 1;
            let mut past = self.imp().past.borrow_mut();
            past.clear();
            past.extend(
                s.target[..end]
                    .iter()
                    .zip(&s.typed)
                    .map(|(&a, &b)| (a, a == b)),
            );
            s.slide(additional);
        } else {
            s.target.push(' ');
            s.target.extend(additional.chars());
        }
        self.imp().sentences.take();
        self.imp().cache.replace(None);
        self.update_property(&[gtk::accessible::Property::Label(
            &s.target.iter().collect::<String>(),
        )]);
        self.queue_draw();
    }
    pub fn set(&self, s: Session) {
        self.imp().past.borrow_mut().clear();
        let text: String = if self.imp().blocked.get() {
            "Typing unavailable".into()
        } else {
            s.target.iter().collect()
        };
        self.update_property(&[gtk::accessible::Property::Label(&text)]);
        self.imp().session.replace(Some(s));
        self.imp().sentences.take();
        self.imp().cache.replace(None);
        self.queue_draw()
    }
}

#[gtk::test]
#[ignore = "requires GTK with a display, run separately under Xvfb"]
fn render_profiles_and_carets() {
    use crate::{config::Config, palette};
    let area: TypingArea = glib::Object::new();
    let win = gtk::Window::builder()
        .child(&area)
        .default_width(540)
        .default_height(420)
        .build();
    let mut c = Config::default();
    let css = palette::theme(&c, &area);
    let errors = std::rc::Rc::new(Cell::new(0));
    let count = errors.clone();
    css.connect_parsing_error(move |_, _, _| count.set(count.get() + 1));
    let text = "ёжик ёлка 🙂 типографика abc ".repeat(6);
    area.set(Session::new(&text, true, Default::default()));
    win.present();
    let context = glib::MainContext::default();
    while context.pending() {
        context.iteration(false);
    }
    assert!(area.width() > 0);
    let mut rows = None;
    for theme in 0..9 {
        c.theme = theme;
        for shape in 0..4 {
            c.display.shape = shape;
            for visible in [1, 5, 100] {
                c.display.half = true;
                c.display.visible = visible;
                palette::apply(&c, &area, &css);
                let snap = gtk::Snapshot::new();
                area.imp().snapshot(&snap);
                assert!(snap.to_node().is_some());
                let cache = area.imp().cache.borrow();
                let g = cache.as_ref().unwrap();
                assert_eq!(g.offsets.len(), text.chars().count() + 1);
                assert_eq!(
                    g.offsets[visible as usize] as usize,
                    text.chars()
                        .take(visible as usize)
                        .map(char::len_utf8)
                        .sum::<usize>()
                );
                assert_eq!(rows.get_or_insert_with(|| g.rows.clone()), &g.rows);
            }
        }
    }
    // Walk into a second sentence and back across the boundary with an error.
    let settings = area.settings();
    let enabled = settings.is_gtk_enable_animations();
    settings.set_gtk_enable_animations(false);
    for mode in crate::config::SCROLLS {
        c.display.scroll = mode;
        area.configure(c.display, false);
        for sample in [
            "Ёж. дома! for office if fi fl",
            "а\nб\nтест",
            "«Ёж» — “ёж”…",
            "ab\n\ncd\n",
            "اَلْعَرَبِيَّةُ",
            "e\u{301} 🚀 abc",
        ] {
            area.set(Session::new(sample, true, Default::default()));
            let state = area.imp().session.borrow();
            for font in ["Monospace 24", "Sans 19"] {
                let g = Geometry::new(&area, state.as_ref().unwrap(), 114, font);
                for (&at, b) in g.offsets.iter().zip(&g.boxes) {
                    let old = g.layout.index_to_pos(at);
                    let scale = pango::SCALE as f32;
                    assert_eq!(
                        [b.x(), b.y(), b.width(), b.height()],
                        [
                            old.x() as f32 / scale,
                            old.y() as f32 / scale,
                            (old.width() as f32 / scale).max(2.),
                            old.height() as f32 / scale
                        ],
                        "{sample:?} at {at} {mode:?} {font}"
                    );
                }
            }
        }
        for blind in [false, true] {
            c.display.scroll = mode;
            c.display.half = blind;
            c.display.visible = 1;
            palette::apply(&c, &area, &css);
            area.set(Session::new("Ёж. Кот! Сад.", true, Default::default()));
            let mut last = None;
            for (i, key) in ['Ё', 'ш', '.', ' ', '\x08', ' ', 'К']
                .into_iter()
                .enumerate()
            {
                {
                    let mut state = area.imp().session.borrow_mut();
                    let session = state.as_mut().unwrap();
                    session.input(
                        octotype_core::typing::Key {
                            us: i as u64 * 100_000,
                            physical: i as u32,
                            ch: Some(key),
                            ..Default::default()
                        },
                        10,
                    );
                    last = Some(session.m);
                }
                let snap = gtk::Snapshot::new();
                area.imp().snapshot(&snap);
                assert!(snap.to_node().is_some());
                let cache = area.imp().cache.borrow();
                let g = cache.as_ref().unwrap();
                let pos = last.unwrap().pos;
                match mode {
                    Scroll::Sentence => assert_eq!(g.range.start, if pos >= 4 { 4 } else { 0 }),
                    Scroll::Code => assert_eq!(g.rows.len(), 3),
                    Scroll::Line => {
                        assert_eq!(g.rows.len(), 1);
                        assert_eq!(area.imp().pan.borrow().end, g.boxes[pos].x());
                    }
                    Scroll::Static => assert_eq!(g.range.start, 0),
                }
                assert!(area.imp().pan.borrow().since.is_none());
            }
            let m = last.unwrap();
            assert_eq!((m.pos, m.correct, m.fixes, m.elapsed), (5, 4, 1, 600_000));
        }
    }
    // A retry repaints the same cell. A frame without input reuses the node.
    c.display.scroll = Scroll::Static;
    c.display.half = false;
    palette::apply(&c, &area, &css);
    let mut session = Session::new("abc", false, Default::default());
    session.strict = true;
    area.set(session);
    let press = |ch, physical| {
        let mut state = area.imp().session.borrow_mut();
        let s = state.as_mut().unwrap();
        assert!(s.input(
            octotype_core::typing::Key {
                physical,
                ch: Some(ch),
                ..Default::default()
            },
            10
        ));
        assert_eq!(s.m.pos, 1);
    };
    let frame = || {
        let snap = gtk::Snapshot::new();
        area.imp().snapshot(&snap);
        assert!(snap.to_node().is_some());
        let cache = area.imp().cache.borrow();
        cache.as_ref().unwrap().typed.as_ref().unwrap().1.clone()
    };
    press('z', 1);
    let wrong = frame();
    assert_eq!(wrong.as_ptr(), frame().as_ptr());
    press('a', 2);
    let correct = frame();
    assert_ne!(wrong.as_ptr(), correct.as_ptr());
    c.theme = 0;
    palette::apply(&c, &area, &css);
    assert_ne!(correct.as_ptr(), frame().as_ptr());
    settings.set_gtk_enable_animations(enabled);
    assert_eq!(errors.get(), 0);
    win.destroy();
}
