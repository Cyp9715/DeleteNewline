use super::*;
use std::cell::Cell;

#[derive(Clone, Copy)]
struct Track {
    thumb: Bounds<Pixels>,
    start: Pixels,
    travel: Pixels,
    max: Pixels,
}

impl Track {
    fn new(bounds: Bounds<Pixels>, max: Pixels, offset: Pixels) -> Option<Self> {
        // Leave the native bottom corner exposed. No inset on the right.
        let start = bounds.top() + px(6.);
        let height = bounds.size.height - px(12.);
        if max <= px(0.) || height <= px(1.) {
            return None;
        }
        let length = (height * (bounds.size.height / (bounds.size.height + max)))
            .max(px(40.))
            .min(height - px(1.));
        let travel = height - length;
        let top = start + travel * (-offset / max).clamp(0., 1.);
        let thumb = Bounds::new(point(bounds.right() - px(8.), top), size(px(8.), length));
        Some(Self {
            thumb,
            start,
            travel,
            max,
        })
    }

    fn offset(self, mouse: Pixels, grab: Pixels) -> Pixels {
        -self.max * ((mouse - self.start - grab) / self.travel).clamp(0., 1.)
    }
}

// Overlay the track in the existing margin. Painting and native hit-testing
// use the very same rectangle, including on scaled displays.
pub(super) fn scrollbar(id: &'static str, handle: &ScrollHandle, edge: bool) -> impl IntoElement {
    let scroll = handle.clone();
    canvas(
        move |bounds, w, cx| {
            let track = Track::new(bounds, scroll.max_offset().height, scroll.offset().y);
            if edge {
                platform::track_thumb(w, track.map(|t| t.thumb));
            }
            let track = track?;
            let hit = w.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll);
            let grab = w.use_keyed_state(id, cx, |_, _| Cell::new(None::<Pixels>));
            Some((track, hit, grab, scroll))
        },
        |_, state, w, cx| {
            let Some((track, hit, grab, scroll)) = state else {
                return;
            };
            let color = if grab.read(cx).get().is_some() || hit.is_hovered(w) {
                cx.theme().scrollbar_thumb_hover
            } else {
                cx.theme().scrollbar_thumb
            };
            w.paint_quad(fill(track.thumb, color).corner_radii(Corners {
                top_left: px(4.),
                bottom_left: px(4.),
                ..Default::default()
            }));
            let jump = move |mouse, grip, w: &mut Window| {
                let offset = track.offset(mouse, grip);
                if scroll.offset().y != offset {
                    scroll.set_offset(point(scroll.offset().x, offset));
                    w.refresh();
                }
            };
            w.on_mouse_event({
                let grab = grab.clone();
                let jump = jump.clone();
                move |e: &MouseDownEvent, phase, w, cx| {
                    if phase.bubble() && e.button == MouseButton::Left && hit.is_hovered(w) {
                        let grip = if e.position.y >= track.thumb.top()
                            && e.position.y < track.thumb.bottom()
                        {
                            e.position.y - track.thumb.top()
                        } else {
                            let center = track.thumb.size.height * 0.5;
                            jump(e.position.y, center, w);
                            center
                        };
                        grab.read(cx).set(Some(grip));
                        w.refresh();
                        cx.stop_propagation();
                    }
                }
            });
            w.on_mouse_event({
                let grab = grab.clone();
                let jump = jump.clone();
                move |e: &MouseMoveEvent, phase, w, cx| {
                    if phase.capture()
                        && let Some(grip) = grab.read(cx).get()
                    {
                        if e.dragging() {
                            jump(e.position.y, grip, w);
                            cx.stop_propagation();
                        } else {
                            grab.read(cx).set(None);
                        }
                    }
                }
            });
            w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                if phase.capture()
                    && e.button == MouseButton::Left
                    && let Some(grip) = grab.read(cx).take()
                {
                    jump(e.position.y, grip, w);
                    w.refresh();
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .top_0()
    .right_0()
    .w(px(13.))
    .h_full()
}

#[cfg(test)]
mod tests {
    use super::{Bounds, Track, point, px, size};

    #[test]
    fn thumb_is_flush_and_drag_maps_to_both_ends() {
        let bounds = Bounds::new(point(px(671.), px(64.)), size(px(13.), px(476.)));
        assert!(Track::new(bounds, px(0.), px(0.)).is_none());
        for max in [px(1.), px(225.), px(100000.)] {
            let top = Track::new(bounds, max, px(0.)).unwrap();
            let end = Track::new(bounds, max, -max).unwrap();
            assert_eq!(top.thumb.right(), px(684.));
            assert_eq!(end.thumb.bottom(), px(534.));
            assert_eq!(top.offset(px(0.), px(5.)), px(0.));
            assert_eq!(top.offset(px(540.), px(5.)), -max);
        }
    }
}
