use super::{Panel, REACH, band, sigma};
use crate::platform::window::Shape;
use crate::platform::window::menu::Notch;
use crate::theme::ShadowLayer;
use gpui::{Hsla, Rgba};
use rayon::prelude::*;
use std::f32::consts::{PI, SQRT_2};
use windows::Win32::Foundation::{POINT, RECT};

const ROWS_AT_ONCE: usize = 16;
const CURVE_EDGE: usize = 1;
const FAINT: f32 = 1e-4;
const FAINTEST_STEP: f32 = 0.25;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::platform::window) struct Piece {
    pub(in crate::platform::window) shape: Shape,
    pub(in crate::platform::window) casts: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::platform::window) struct Union {
    pub(in crate::platform::window) layers: Vec<ShadowLayer>,
    pub(in crate::platform::window) pieces: Vec<Piece>,
    pub(in crate::platform::window) notches: Vec<Notch>,
    pub(in crate::platform::window) ink: Hsla,
}

impl Union {
    pub(super) fn from(mut self, origin: POINT) -> Self {
        for piece in &mut self.pieces {
            let RECT { left, top, right, bottom } = piece.shape.rect;
            piece.shape.rect =
                RECT { left: left - origin.x, top: top - origin.y, right: right - origin.x, bottom: bottom - origin.y };
        }
        for notch in &mut self.notches {
            notch.corner = POINT { x: notch.corner.x - origin.x, y: notch.corner.y - origin.y };
        }
        self
    }
}

struct Cast {
    layer: [f32; 3],
    strength: f32,
    bands: Vec<(Vec<f32>, Vec<f32>)>,
    bites: Vec<Bite>,
}

struct Bite {
    left: usize,
    top: usize,
    width: usize,
    values: Vec<f32>,
}

pub(super) fn draw_union(
    target: &mut [u32],
    stride: usize,
    width: usize,
    height: usize,
    margin: f32,
    scale: f32,
    union: &Union,
) {
    if width == 0 || width > stride || target.len() < stride * height {
        return;
    }
    let panel = |piece: &Piece| {
        let RECT { left, top, right, bottom } = piece.shape.rect;
        let [left, top, right, bottom] = [left, top, right, bottom].map(|side| side as f32 + margin);
        Panel::new(left, right, top, bottom, piece.shape.radii.map(|radius| radius as f32))
    };
    let panels: Vec<Panel> = union.pieces.iter().map(panel).collect();
    let casting: Vec<Panel> = union.pieces.iter().filter(|piece| piece.casts).map(panel).collect();
    let casts: Vec<Cast> =
        union.layers.iter().rev().map(|layer| Cast::new(layer, &casting, scale, width, height)).collect();
    target.par_chunks_mut(stride).take(height).enumerate().with_min_len(ROWS_AT_ONCE).for_each_init(
        || vec![[0.0f32; 4]; width],
        |shade, (y, out)| {
            let Some(out) = out.get_mut(..width) else { return };
            out.fill(0);
            let middle = y as f32 + 0.5;
            for (start, end) in open_spans(&panels, middle, width) {
                let (Some(shade), Some(out)) = (shade.get_mut(start..end), out.get_mut(start..end)) else { continue };
                shade.fill([0.0; 4]);
                for cast in &casts {
                    cast.shade(shade, start, y);
                }
                finish(shade, start as f32 + 0.5, middle, &panels, union, margin);
                for (out, [r, g, b, a]) in out.iter_mut().zip(shade.iter()) {
                    let channel = |value: f32, shift: u32| ((value * f32::from(u8::MAX) + 0.5) as u32) << shift;
                    *out = channel(*a, 24) | channel(*r, 16) | channel(*g, 8) | channel(*b, 0);
                }
            }
        },
    );
}

fn open_spans(panels: &[Panel], middle: f32, width: usize) -> Vec<(usize, usize)> {
    let mut covered: Vec<(usize, usize)> = panels
        .iter()
        .filter(|panel| middle > panel.top && middle < panel.bottom)
        .map(|panel| {
            let (left, right) = panel.insets(middle);
            ((panel.left + left).ceil() as usize, (panel.right - right).floor() as usize)
        })
        .collect();
    covered.sort_unstable();
    let mut spans = Vec::with_capacity(covered.len() + 1);
    let mut from = 0;
    for (start, end) in covered {
        let start = start.min(width).saturating_add(CURVE_EDGE);
        let end = end.min(width).saturating_sub(CURVE_EDGE);
        if start >= end {
            continue;
        }
        if start > from {
            spans.push((from, start));
        }
        from = from.max(end);
    }
    if from < width {
        spans.push((from, width));
    }
    spans
}

fn finish(shade: &mut [[f32; 4]], first: f32, middle: f32, panels: &[Panel], union: &Union, margin: f32) {
    let last = first + shade.len() as f32;
    let reach = |from: f32, to: f32| (((from - first).max(0.0)) as usize, ((to - first + 1.0).max(0.0)) as usize);
    for panel in panels.iter().filter(|panel| middle > panel.top && middle < panel.bottom) {
        if panel.right < first || panel.left > last {
            continue;
        }
        let (start, end) = reach(panel.left, panel.right);
        for (at, pixel) in shade.iter_mut().enumerate().take(end).skip(start) {
            let clear = 1.0 - panel.coverage(first + at as f32, middle);
            *pixel = pixel.map(|channel| channel * clear);
        }
    }
    for notch in &union.notches {
        let radius = notch.radius as f32;
        let [across, down] = notch.toward.map(|side| side as f32);
        let (x, y) = (notch.corner.x as f32 + margin, notch.corner.y as f32 + margin);
        let (center_x, center_y) = (x + across * radius, y + down * radius);
        if middle < y.min(center_y) || middle > y.max(center_y) {
            continue;
        }
        let (left, right) = (x.min(center_x), x.max(center_x));
        let Rgba { r, g, b, a } = Rgba::from(union.ink);
        let (start, end) = reach(left, right);
        for (at, pixel) in shade.iter_mut().enumerate().take(end).skip(start) {
            let x = first + at as f32;
            if x > left && x < right {
                let filled = ((x - center_x).hypot(middle - center_y) - radius + 0.5).clamp(0.0, 1.0);
                over(pixel, [r, g, b], a * filled);
            }
        }
    }
}

impl Cast {
    fn new(layer: &ShadowLayer, panels: &[Panel], scale: f32, width: usize, height: usize) -> Self {
        let spread = (sigma(layer, scale) * SQRT_2).max(f32::EPSILON);
        let Rgba { r, g, b, a } = Rgba::from(layer.color);
        let strength = a * layer.opacity;
        let moved = |panel: &Panel| panel.cast(layer.x * scale, layer.y * scale, layer.spread * scale);
        let centers = |length: usize| (0..length).map(|index| index as f32 + 0.5);
        let panels: Vec<Panel> = panels.iter().map(moved).collect();
        let bands = panels.iter().map(|panel| {
            let across = centers(width).map(|x| band(x, panel.left, panel.right, spread)).collect();
            let down = centers(height).map(|y| band(y, panel.top, panel.bottom, spread)).collect();
            (across, down)
        });
        let bites = panels.iter().flat_map(|panel| bites(panel, spread, strength, width, height));
        Self { layer: [r, g, b], strength, bands: bands.collect(), bites: bites.collect() }
    }

    fn shade(&self, shade: &mut [[f32; 4]], start: usize, y: usize) {
        let mut cover = vec![0.0f32; shade.len()];
        for (across, down) in &self.bands {
            let down = down.get(y).copied().unwrap_or(0.0);
            if down > FAINT {
                let across = across.get(start..).unwrap_or_default();
                cover.iter_mut().zip(across).for_each(|(cover, across)| *cover += across * down);
            }
        }
        for bite in &self.bites {
            let Some(row) = y.checked_sub(bite.top).and_then(|row| bite.values.get(row * bite.width..)) else {
                continue;
            };
            let row = row.get(..bite.width).unwrap_or_default();
            let (skipped, ahead) = (start.saturating_sub(bite.left), bite.left.saturating_sub(start));
            let taken = row.get(skipped..).unwrap_or_default();
            for (cover, value) in cover.iter_mut().skip(ahead).zip(taken) {
                *cover = (*cover - value).max(0.0);
            }
        }
        for (pixel, cover) in shade.iter_mut().zip(cover) {
            over(pixel, self.layer, self.strength * cover.min(1.0));
        }
    }
}

fn bites(panel: &Panel, spread: f32, strength: f32, width: usize, height: usize) -> Vec<Bite> {
    let [top_left, top_right, bottom_right, bottom_left] = panel.radii;
    let corners = [
        (panel.left, panel.top, top_left, 1.0, 1.0),
        (panel.right, panel.top, top_right, -1.0, 1.0),
        (panel.right, panel.bottom, bottom_right, -1.0, -1.0),
        (panel.left, panel.bottom, bottom_left, 1.0, -1.0),
    ];
    let reach = REACH * spread;
    let seen = |radius: f32| {
        let missing = radius * radius * (1.0 - PI / 4.0);
        missing / (PI * spread * spread) * strength * f32::from(u8::MAX) > FAINTEST_STEP
    };
    let bite = |(x, y, radius, across, down): (f32, f32, f32, f32, f32)| {
        let clipped = |from: f32, to: f32, length: usize| {
            let (from, to) = (from.min(to) - reach, from.max(to) + reach);
            (from.max(0.0) as usize, (to.ceil().max(0.0) as usize).min(length))
        };
        let (left, right) = clipped(x, x + across * radius, width);
        let (top, bottom) = clipped(y, y + down * radius, height);
        let (wide, tall) = (right.saturating_sub(left), bottom.saturating_sub(top));
        let mut values = vec![0.0f32; wide * tall];
        for slice in 0..radius.ceil() as usize {
            let rise = (radius - slice as f32 - 0.5).max(0.0);
            let inset = radius - (radius * radius - rise * rise).max(0.0).sqrt();
            let (near, far) = (y + down * slice as f32, y + down * (slice as f32 + 1.0));
            let (start, end) = (x.min(x + across * inset), x.max(x + across * inset));
            let shares: Vec<f32> = (left..right).map(|x| band(x as f32 + 0.5, start, end, spread)).collect();
            for (row, values) in values.chunks_mut(wide.max(1)).enumerate() {
                let weight = band((top + row) as f32 + 0.5, near.min(far), near.max(far), spread);
                values.iter_mut().zip(&shares).for_each(|(value, share)| *value += share * weight);
            }
        }
        Bite { left, top, width: wide, values }
    };
    corners.into_iter().filter(|&(_, _, radius, _, _)| radius > 0.0 && seen(radius)).map(bite).collect()
}

fn over(pixel: &mut [f32; 4], [r, g, b]: [f32; 3], alpha: f32) {
    let rest = 1.0 - alpha;
    *pixel = [
        r * alpha + pixel[0] * rest,
        g * alpha + pixel[1] * rest,
        b * alpha + pixel[2] * rest,
        alpha + pixel[3] * rest,
    ];
}
