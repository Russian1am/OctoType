//! Three short bursts behind the result. The frame clock stops after the last piece.
use super::*;

pub(super) fn confetti() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_can_target(false);
    let animated = area.settings().is_gtk_enable_animations();
    let start = Rc::new(OnceCell::<Instant>::new());
    let clock = start.clone();
    area.set_draw_func(move |_, cr, w, h| {
        // A slow page switch must not consume the effect before the first frame.
        let elapsed = if animated {
            clock.get_or_init(Instant::now).elapsed().as_secs_f64()
        } else {
            1.15
        };
        let colors = [
            (0.65, 0.42, 1.),
            (1., 0.66, 0.16),
            (0.14, 0.82, 0.75),
            (0.99, 0.38, 0.57),
            (0.32, 0.67, 1.),
        ];
        for i in 0..258 {
            let t = elapsed - 0.28 - (i % 13) as f64 * 0.016 - (i / 86) as f64 * 0.7;
            if !(0.0..2.9).contains(&t) {
                continue;
            }
            let side = if i % 2 == 0 { 1. } else { -1. };
            let phase = i as f64 * 2.39996;
            let x = (0.5 + side * (-0.41 + t * (0.17 + 0.16 * phase.cos()))) * w as f64
                + 13. * (phase + t * 6.).sin();
            let y = h as f64 * (0.88 - (1.42 + 0.47 * phase.sin()) * t + 0.79 * t * t);
            if y > h as f64 + 12. {
                continue;
            }
            let (r, g, b) = colors[i % colors.len()];
            let _ = cr.save();
            cr.translate(x, y);
            cr.rotate(phase + t * (3. + phase.cos() * 5.));
            cr.set_source_rgba(r, g, b, (2.9 - t).min(0.9));
            cr.rectangle(-4., -2., 9., 1. + 4. * (phase + 9. * t).sin().abs());
            let _ = cr.fill();
            let _ = cr.restore();
        }
    });
    if animated {
        area.add_tick_callback(move |w, _| {
            w.queue_draw();
            if start.get().is_some_and(|t| t.elapsed().as_secs_f64() > 4.9) {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }
    area
}
