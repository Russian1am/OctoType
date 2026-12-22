use super::*;
use gtk::cairo::{Context, FontSlant, FontWeight, LineCap};

fn color(cr: &Context, c: gdk::RGBA, alpha: f64) {
    cr.set_source_rgba(c.red().into(), c.green().into(), c.blue().into(), alpha);
}
// A row stores indices into Session::typed, not copies of its glyphs. A
// phrase separator is either a line break or a single empty display cell.
#[derive(Debug, PartialEq)]
struct Span {
    row: usize,
    col: usize,
    chars: std::ops::Range<usize>,
}
fn layout(
    lengths: impl Iterator<Item = usize>,
    style: usize,
    cols: usize,
    spans: &mut Vec<Span>,
) -> (usize, usize) {
    spans.clear();
    let mut row = 0;
    let mut col = 0;
    let mut at = 0;
    let limit = if style == 1 { usize::MAX } else { cols };
    for (i, len) in lengths.enumerate() {
        if i > 0 {
            if style == 0 {
                row += 1;
                col = 0;
            } else {
                col += 1;
            }
        }
        let end = at + len;
        while at < end {
            if col >= limit {
                row += 1;
                col = 0;
            }
            let n = (end - at).min(limit - col);
            spans.push(Span {
                row,
                col,
                chars: at..at + n,
            });
            col += n;
            at += n;
        }
    }
    if col >= limit {
        row += 1;
        col = 0;
    }
    (row, col)
}

impl Audio {
    pub(super) fn paint(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.view.wave.set_draw_func(move |w, cr, width, height| {
            let Some(a) = weak.upgrade() else { return };
            let c = a.channel().borrow();
            let busy = c.preparing || c.generating || c.phase == Phase::Loading;
            let col = w.style_context().color();
            let phase = a.us() as f64 / 180000.;
            let n = (width / 7).min(95);
            cr.set_line_cap(LineCap::Round);
            cr.set_line_width(3.2);
            let amp = a.view.amplitude.get();
            let wave = a.view.history.borrow();
            for i in 0..n {
                let t = (i - n / 2) as f64;
                let x = width as f64 / 2. + 7. * t;
                let y = height as f64 / 2.;
                let envelope = (1. - (t * 2. / n as f64).powi(2)).max(0.);
                // During playback the bars are the recent measured RMS envelope.
                let level = if c.playing || amp > 0.01 {
                    wave.get(t.abs() as usize).copied().unwrap_or(0.)
                } else if busy {
                    0.25 + 0.5 * (phase + t * 0.25).sin().powi(2)
                } else {
                    0.045
                };
                let h = 0.8 + level * envelope * (y - 3.);
                color(cr, col, 0.18 + 0.8 * envelope);
                cr.move_to(x, y - h);
                cr.line_to(x, y + h);
                let _ = cr.stroke();
            }
        });
        self.view.wave.add_css_class("tag");
        let weak = Rc::downgrade(self);
        let spans = RefCell::new(Vec::new());
        self.view.editor.set_draw_func(move |w, cr, width, height| {
            let Some(a) = weak.upgrade() else { return };
            let colors = a.view.colors.borrow();
            let c = a.channel().borrow();
            let (width, height) = (width as f64, height as f64);
            let Some(r) = &c.round else {
                cr.select_font_face("Sans", FontSlant::Normal, FontWeight::Normal);
                cr.set_font_size(22.);
                color(cr, colors[2], 1.);
                let text = match c.phase {
                    Phase::Missing => "Choose a voice to get started",
                    Phase::Loading | Phase::Checking => "Preparing local speech",
                    Phase::Failed => "Voice unavailable",
                    Phase::Ready => "Listen and type",
                    _ => "Audio practice",
                };
                let tw = cr.text_extents(text).map_or(0., |t| t.width());
                cr.move_to((width - tw) / 2., height / 2. + 5.);
                let _ = cr.show_text(text);
                return;
            };
            if r.done() {
                return;
            }
            let style = a.opts.get().style;
            let code = style == 0;
            let single = style == 1;
            cr.select_font_face("monospace", FontSlant::Normal, FontWeight::Normal);
            cr.set_font_size(if single { 32. } else { 24. });
            let step = cr.text_extents("m").map_or(15., |e| e.x_advance());
            let left = if code { 68. } else { 16. };
            let cols = (((width - left - 20.) / step) as usize).max(1);
            let s = &r.session;
            let mut spans = spans.borrow_mut();
            let lengths = r.phrases[..=r.at]
                .iter()
                .map(|p| p.chars.end.min(s.m.pos) - p.chars.start);
            let (last, column) = layout(lengths, style, cols, &mut spans);
            let line = 43.;
            let caret = column as f64 * step;
            let target = if single {
                (caret - width * 0.62).max(0.)
            } else {
                0.
            };
            a.view.target.set(target);
            let offset = if single {
                a.view
                    .scroll
                    .get()
                    .clamp((caret - width + 45.).max(0.), caret)
            } else {
                0.
            };
            let visible = ((height / line) as usize).max(1);
            let first = (last + 1).saturating_sub(visible);
            let baseline = |row: usize| {
                if single {
                    height / 2. + 9.
                } else {
                    (row - first) as f64 * line + 30.
                }
            };
            if code {
                for row in first..=last {
                    let y = baseline(row);
                    if row == last {
                        color(cr, colors[5], 0.07);
                        cr.rectangle(0., y - 29., width, line - 2.);
                        let _ = cr.fill();
                    }
                    color(cr, colors[2], 0.7);
                    cr.move_to(6., y);
                    let _ = cr.show_text(&format!("{:>2}", row + 1));
                }
            }
            let start_col = ((offset - left) / step - 1.).ceil().max(0.) as usize;
            for span in spans.iter().filter(|span| span.row >= first) {
                let y = baseline(span.row);
                let skip = start_col.saturating_sub(span.col);
                for (i, j) in span.chars.clone().enumerate().skip(skip) {
                    let x = left + step * (span.col + i) as f64 - offset;
                    if x > width {
                        break;
                    }
                    let ch = s.typed[j];
                    let good = ch == s.target[j];
                    color(cr, colors[if good { 9 } else { 10 }], 1.);
                    cr.move_to(x, y);
                    let mut buf = [0; 4];
                    let _ = cr.show_text(if ch == ' ' && !good {
                        "_"
                    } else {
                        ch.encode_utf8(&mut buf)
                    });
                }
            }
            color(cr, colors[11], if w.has_focus() { 1. } else { 0.65 });
            cr.rectangle(left + caret - offset, baseline(last) - 24., 2.5, 31.);
            let _ = cr.fill();
        });
    }
    pub(in crate::dictation) fn animate(&self) {
        let c = self.channel().borrow();
        let v = &self.view;
        let old = v.amplitude.get();
        if c.playing || old > 0.01 || c.preparing || c.generating || c.phase == Phase::Loading {
            let level = if c.playing { c.level } else { 0. };
            let smoothed = old + (level - old) * 0.45;
            v.amplitude.set(smoothed);
            let mut wave = v.history.borrow_mut();
            wave.push_front(smoothed);
            wave.truncate(48);
            v.wave.queue_draw();
        }
        let delta = v.target.get() - v.scroll.get();
        if delta.abs() > 0.1 {
            v.scroll.set(v.scroll.get() + delta * 0.32);
            v.editor.queue_draw()
        }
    }
}

#[test]
fn editor_positions_match_wrapping_and_clip_boundaries() {
    let mut spans = Vec::new();
    for style in 0..3 {
        for cols in 1..13 {
            for lengths in [[4, 7, 0], [1, 1, 1], [9, 27, 6]] {
                let cursor = layout(lengths.into_iter(), style, cols, &mut spans);
                let cells: Vec<_> = spans
                    .iter()
                    .flat_map(|span| {
                        span.chars
                            .clone()
                            .enumerate()
                            .map(|(i, j)| (span.row, span.col + i, j))
                    })
                    .collect();
                let mut expected = Vec::new();
                let (mut row, mut col) = (0, 0);
                for (i, len) in lengths.into_iter().enumerate() {
                    if i > 0 {
                        if style == 0 {
                            row += 1;
                            col = 0;
                        } else {
                            col += 1;
                        }
                    }
                    for _ in 0..len {
                        if style != 1 && col >= cols {
                            row += 1;
                            col = 0;
                        }
                        expected.push((row, col, expected.len()));
                        col += 1;
                    }
                }
                if style != 1 && col >= cols {
                    row += 1;
                    col = 0;
                }
                assert_eq!(cursor, (row, col));
                assert_eq!(cells, expected);
            }
        }
    }
}
