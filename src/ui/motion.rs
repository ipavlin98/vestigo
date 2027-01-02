use super::widgets::snapped;
use crate::platform;
use crate::theme::{device_pixels, pixels};
use gpui::{
    App, Bounds, ElementId, Hsla, IntoElement, Pixels, Rgba, SharedString, Styled, Window, canvas, ease_out_quint,
    fill, point, px,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const REST_EPSILON: f32 = 0.02;
const LONGEST_FRAME: Duration = Duration::from_millis(24);
const CHANNEL: f32 = u8::MAX as f32;
const HALO_DEVICE: f32 = 2.0;
const TURN: Duration = Duration::from_millis(160);
const GLIDE: Pace = Pace { lead: 28.0, trail: 22.0, tint: 20.0 };
pub(super) const FLIP: Pace = Pace { lead: 32.0, trail: 32.0, tint: 42.0 };

#[derive(Clone, Copy)]
pub(super) struct Pace {
    lead: f32,
    trail: f32,
    pub(super) tint: f32,
}

struct Spring {
    position: f32,
    velocity: f32,
    target: f32,
    frequency: f32,
}

impl Spring {
    fn new(position: f32, frequency: f32) -> Self {
        Self { position, velocity: 0.0, target: position, frequency }
    }

    fn moving(&self) -> bool {
        self.position != self.target || self.velocity != 0.0
    }

    fn advance(&mut self, dt: f32) {
        if !self.moving() {
            return;
        }
        let offset = self.position - self.target;
        let slope = self.velocity + self.frequency * offset;
        let decay = (-self.frequency * dt).exp();
        self.position = self.target + decay * (offset + slope * dt);
        self.velocity = decay * (self.velocity - self.frequency * slope * dt);
        let still = self.velocity.abs() <= REST_EPSILON * self.frequency / 2.0;
        if still && (self.position - self.target).abs() <= REST_EPSILON {
            (self.position, self.velocity) = (self.target, 0.0);
        }
    }
}

fn step(last: &mut Instant, now: Instant) -> f32 {
    now.saturating_duration_since(std::mem::replace(last, now)).min(LONGEST_FRAME).as_secs_f32()
}

struct Stretch {
    left: Spring,
    right: Spring,
    last: Instant,
}

impl Stretch {
    fn follow(&mut self, (left, right): (f32, f32), pace: Pace, now: Instant) -> bool {
        let dt = step(&mut self.last, now);
        self.left.advance(dt);
        self.right.advance(dt);
        if (left, right) != (self.left.target, self.right.target) {
            let forward = left + right >= self.left.position + self.right.position;
            self.left.frequency = if forward { pace.trail } else { pace.lead };
            self.right.frequency = if forward { pace.lead } else { pace.trail };
            self.left.target = left;
            self.right.target = right;
        }
        self.left.moving() || self.right.moving()
    }
}

struct Tint {
    channels: [Spring; 4],
    last: Instant,
}

fn channels(color: Hsla) -> [f32; 4] {
    let Rgba { r, g, b, a } = color.to_rgb();
    [r, g, b, a].map(|channel| channel * CHANNEL)
}

impl Tint {
    fn follow(&mut self, color: Hsla, now: Instant) -> bool {
        let dt = step(&mut self.last, now);
        let mut moving = false;
        for (channel, target) in self.channels.iter_mut().zip(channels(color)) {
            channel.advance(dt);
            channel.target = target;
            moving |= channel.moving();
        }
        moving
    }

    fn color(&self) -> Hsla {
        let [r, g, b, a] = self.channels.each_ref().map(|channel| (channel.position / CHANNEL).clamp(0.0, 1.0));
        Rgba { r, g, b, a }.into()
    }
}

pub(super) fn stretched(
    key: impl Into<ElementId>,
    span: (f32, f32),
    pace: Pace,
    window: &mut Window,
    cx: &mut App,
) -> (f32, f32) {
    if platform::motion_reduced() {
        return span;
    }
    let now = Instant::now();
    let state = window.use_keyed_state(key, cx, |_, _| Stretch {
        left: Spring::new(span.0, pace.lead),
        right: Spring::new(span.1, pace.lead),
        last: now,
    });
    state.update(cx, |stretch, _| {
        if stretch.follow(span, pace, now) {
            window.request_animation_frame();
        }
        (stretch.left.position, stretch.right.position)
    })
}

pub(super) fn tinted(key: impl Into<ElementId>, color: Hsla, speed: f32, window: &mut Window, cx: &mut App) -> Hsla {
    if platform::motion_reduced() {
        return color;
    }
    let now = Instant::now();
    let state = window.use_keyed_state(key, cx, |_, _| Tint {
        channels: channels(color).map(|channel| Spring::new(channel, speed)),
        last: now,
    });
    state.update(cx, |tint, _| {
        if tint.follow(color, now) {
            window.request_animation_frame();
            tint.color()
        } else {
            color
        }
    })
}

struct Turn {
    open: bool,
    from: f32,
    since: Instant,
}

impl Turn {
    fn level(&self, now: Instant) -> f32 {
        let target = f32::from(u8::from(self.open));
        let progress = now.saturating_duration_since(self.since).div_duration_f32(TURN).min(1.0);
        self.from + (target - self.from) * ease_out_quint()(progress)
    }

    fn follow(&mut self, open: bool, now: Instant) -> (f32, bool) {
        let level = self.level(now);
        if open != self.open {
            *self = Self { open, from: level, since: now };
        }
        (level, now.saturating_duration_since(self.since) < TURN)
    }
}

pub(super) fn turned(key: impl Into<ElementId>, open: bool, window: &mut Window, cx: &mut App) -> f32 {
    let target = f32::from(u8::from(open));
    if platform::motion_reduced() {
        return target;
    }
    let now = Instant::now();
    let state = window.use_keyed_state(key, cx, |_, _| Turn { open, from: target, since: now });
    state.update(cx, |turn, _| {
        let (level, moving) = turn.follow(open, now);
        if moving && level != target {
            window.request_animation_frame();
        }
        level
    })
}

#[derive(Clone, Copy)]
struct Spot {
    bounds: Bounds<Pixels>,
    radius: Pixels,
    color: Hsla,
}

#[derive(Clone)]
pub(crate) struct Halo {
    id: SharedString,
    spot: Rc<Cell<Option<Spot>>>,
}

impl Halo {
    pub(crate) fn new(id: impl Into<SharedString>) -> Self {
        Self { id: id.into(), spot: Rc::default() }
    }

    pub(super) fn spot(&self, radius: f32, color: Hsla) -> impl IntoElement + use<> {
        let spot = self.spot.clone();
        canvas(
            move |bounds, window, _| {
                let scale = window.scale_factor();
                let outset = device_pixels((HALO_DEVICE * scale).round(), scale);
                let bounds = snapped(bounds, window).dilate(outset);
                spot.set(Some(Spot { bounds, radius: pixels(radius, window) + outset, color }));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    pub(crate) fn layer(&self) -> impl IntoElement + use<> {
        let Self { id, spot } = self.clone();
        canvas(
            |_, _, _| {},
            move |area, _, window, cx| {
                let Some(Spot { bounds, radius, color }) = spot.get() else { return };
                let edge = area.right();
                let span = (f32::from(bounds.left() - edge), f32::from(bounds.right() - edge));
                let ((left, right), color) = window.with_id(id, |window| {
                    (stretched("span", span, GLIDE, window, cx), tinted("tint", color, GLIDE.tint, window, cx))
                });
                let shape = Bounds::from_corners(
                    point(edge + px(left), bounds.top()),
                    point(edge + px(right.max(left)), bounds.bottom()),
                );
                window.paint_smooth_quad(fill(shape, color).corner_radii(radius));
            },
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(8);

    #[test]
    fn a_moved_shape_stretches_forward_never_overshoots_and_comes_to_rest() {
        let mut now = Instant::now();
        let mut stretch = Stretch { left: Spring::new(0.0, 1.0), right: Spring::new(16.0, 1.0), last: now };
        let mut widest = 16.0_f32;
        assert!(stretch.follow((100.0, 116.0), GLIDE, now));
        for _ in 0..200 {
            now += FRAME;
            stretch.follow((100.0, 116.0), GLIDE, now);
            assert!(stretch.left.position <= 100.0 && stretch.right.position <= 116.0);
            widest = widest.max(stretch.right.position - stretch.left.position);
        }
        assert!(widest > 20.0, "the front edge leads");
        assert!(!stretch.follow((100.0, 116.0), GLIDE, now));
        assert_eq!((stretch.left.position, stretch.right.position), (100.0, 116.0));
    }
    #[test]
    fn a_turn_reversed_halfway_goes_back_from_where_it_was() {
        let start = Instant::now();
        let mut turn = Turn { open: false, from: 0.0, since: start };
        assert_eq!(turn.follow(true, start), (0.0, true));
        let halfway = start + TURN / 4;
        let (level, _) = turn.follow(false, halfway);
        assert!(level > 0.0 && level < 1.0);
        assert_eq!(turn.level(halfway), level);
        assert_eq!(turn.follow(false, halfway + TURN), (0.0, false));
    }
}
