mod joint;

use super::floating::Floating;
use super::shadow::{Piece, Union};
use super::{REGION, Shape, bring_to_front, cursor, on_screen, ours, outer, physical, prompt, scale, work_area};
use crate::theme::{Chrome, zoom_at};
use gpui::Hsla;
use joint::{Group, Member, arrange};
use parking_lot::Mutex;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint, MonitorFromRect};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindowVisible, SetForegroundWindow};

pub(super) use joint::Notch;

const AIM_TRAIL: Duration = Duration::from_millis(100);
const AIM_ARRIVAL: Duration = Duration::from_millis(600);
const AIM_MARGIN: f32 = 16.0;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MenuSpot {
    pub(crate) width: f32,
    pub(crate) heights: Vec<f32>,
    pub(crate) zoom: f32,
    pub(crate) chrome: Chrome,
    pub(crate) fill: Hsla,
    pub(crate) at: MenuAt,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MenuAt {
    Cursor,
    Search { button: usize, strip: [f32; 2], top: f32, bottom: f32, upward: bool },
    Beside { panel: usize, top: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointerMove {
    Still,
    Free,
    Aiming,
}

struct Spot {
    rect: RECT,
    ratio: f32,
    hanging: Option<Hanging>,
    leftward: bool,
}

struct Hanging {
    shade: Member,
    strip: RECT,
}

struct Panel {
    floating: Floating,
    rect: RECT,
    ratio: f32,
    chrome: Chrome,
    fill: Hsla,
    shade: Option<Member>,
    leftward: bool,
    radii: [i32; 4],
}

impl Panel {
    fn member(&self) -> Member {
        let own = Shape::new(self.rect, self.chrome.corners, self.ratio);
        self.shade.unwrap_or(Member { shape: own, held: [false; 4] })
    }

    fn outlined(&self, member: &Member) -> Shape {
        let Shape { rect, mut radii } = Shape::new(self.rect, self.chrome.corners, self.ratio);
        for (own, (joined, held)) in radii.iter_mut().zip(member.shape.radii.into_iter().zip(member.held)) {
            if !held {
                *own = joined;
            }
        }
        Shape { rect, radii }
    }
}

thread_local! {
    static PANELS: RefCell<Vec<Option<Panel>>> = const { RefCell::new(Vec::new()) };
    static CORNERS: RefCell<Vec<[i32; 4]>> = const { RefCell::new(Vec::new()) };
    static ANCHOR: Cell<Option<POINT>> = const { Cell::new(None) };
    static STRIP: Cell<Option<RECT>> = const { Cell::new(None) };
    static PREVIOUS: Cell<Option<HWND>> = const { Cell::new(None) };
    static TRAIL: RefCell<Trail> = const { RefCell::new(Trail(Vec::new())) };
}

static WINDOWS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

pub(crate) fn attach_menu(window: &gpui::Window, panel: usize, activates: bool, cx: &mut gpui::App) {
    let Some(floating) = Floating::attach(window, activates, "menu", cx) else { return };
    WINDOWS.lock().push(floating.hwnd().0 as isize);
    PANELS.with_borrow_mut(|panels| {
        if panels.len() <= panel {
            panels.resize_with(panel + 1, || None);
        }
        if let Some(slot) = panels.get_mut(panel) {
            *slot = Some(Panel {
                floating,
                rect: RECT::default(),
                ratio: 1.0,
                chrome: Chrome::default(),
                fill: Hsla::default(),
                shade: None,
                leftward: false,
                radii: [0; 4],
            });
        }
    });
}

pub(super) fn is_menu(hwnd: HWND) -> bool {
    WINDOWS.lock().contains(&(hwnd.0 as isize))
}

pub(crate) fn place_menu(panel: usize, spot: MenuSpot, chain: &[usize]) -> bool {
    prompt::placed();
    let Some(Spot { rect, ratio, hanging, leftward }) = spot_rect(&spot) else { return false };
    let root = match spot.at {
        MenuAt::Cursor | MenuAt::Search { .. } => true,
        MenuAt::Beside { .. } => false,
    };
    if root {
        STRIP.set(hanging.as_ref().map(|hanging| hanging.strip));
    }
    let mut placed = None;
    PANELS.with_borrow_mut(|panels| {
        let Some(Some(target)) = panels.get_mut(panel) else { return };
        let first = root && !target.floating.visible();
        if first {
            PREVIOUS.set(Some(unsafe { GetForegroundWindow() }));
        }
        (target.rect, target.ratio, target.leftward) = (rect, ratio, leftward);
        (target.chrome, target.fill) = (spot.chrome, spot.fill);
        target.shade = hanging.map(|hanging| hanging.shade);
        placed = Some((target.floating.hwnd(), first));
        let layout = Layout::of(panels, chain);
        layout.publish(panels);
        layout.prepare(panels);
        if let Some(Some(target)) = panels.get_mut(panel) {
            let shape = layout.outline(panel, target);
            target.floating.stand(shape, ratio, &target.chrome);
            target.radii = shape.radii;
        }
        layout.reshape(panels);
        if let Some(Some(target)) = panels.get(panel) {
            target.floating.reveal();
        }
        layout.finish(panels);
    });
    match placed {
        Some((hwnd, true)) => bring_to_front(hwnd),
        Some((_, false)) => true,
        None => false,
    }
}

struct Layout {
    chain: Vec<usize>,
    members: Vec<Member>,
    groups: Vec<Group>,
}

impl Layout {
    fn of(panels: &[Option<Panel>], chain: &[usize]) -> Self {
        let placed = chain.iter().filter_map(|&index| Some((index, panels.get(index)?.as_ref()?.member())));
        let (chain, mut members): (Vec<usize>, Vec<Member>) = placed.unzip();
        let groups = arrange(&mut members);
        Self { chain, members, groups }
    }

    fn outline(&self, index: usize, panel: &Panel) -> Shape {
        let place = self.chain.iter().position(|&at| at == index);
        let member = place.and_then(|place| self.members.get(place)).copied();
        panel.outlined(&member.unwrap_or_else(|| panel.member()))
    }

    fn publish(&self, panels: &[Option<Panel>]) {
        CORNERS.with_borrow_mut(|corners| {
            corners.resize(panels.len(), [0; 4]);
            for &index in &self.chain {
                if let (Some(corners), Some(Some(panel))) = (corners.get_mut(index), panels.get(index)) {
                    *corners = self.outline(index, panel).radii;
                }
            }
        });
    }

    fn leader(&self, group: &Group) -> Option<usize> {
        self.chain.get(*group.members.first()?).copied()
    }

    fn prepare(&self, panels: &mut [Option<Panel>]) {
        for group in &self.groups {
            let union = self.union(group, panels);
            let leader = self.leader(group).and_then(|index| panels.get_mut(index));
            if let (Some(union), Some(Some(panel))) = (union, leader) {
                panel.floating.prepare_shadow(union, panel.ratio);
            }
        }
    }

    fn reshape(&self, panels: &mut [Option<Panel>]) {
        for &index in &self.chain {
            let Some(Some(panel)) = panels.get_mut(index) else { continue };
            let shape = self.outline(index, panel);
            if panel.radii != shape.radii {
                panel.radii = shape.radii;
                panel.floating.reshape(shape, panel.chrome.frost() * panel.ratio);
            }
        }
    }

    fn finish(&self, panels: &mut [Option<Panel>]) {
        let leaders: Vec<usize> = self.groups.iter().filter_map(|group| self.leader(group)).collect();
        for (index, panel) in panels.iter_mut().enumerate() {
            let Some(panel) = panel else { continue };
            if leaders.contains(&index) {
                panel.floating.show_shadow();
            } else if self.chain.contains(&index) {
                panel.floating.drop_shadow();
            } else if panel.floating.visible() {
                panel.floating.hide();
            }
        }
    }

    fn union(&self, group: &Group, panels: &[Option<Panel>]) -> Option<Union> {
        let held = group.members.iter().filter_map(|&member| {
            let panel = panels.get(*self.chain.get(member)?)?.as_ref()?;
            Some((panel, self.members.get(member)?.shape))
        });
        let held: Vec<(&Panel, Shape)> = held.collect();
        let (first, _) = held.first()?;
        let shadows = held.iter().map(|(panel, _)| &panel.chrome.shadow);
        Some(Union {
            layers: shadows.into_iter().find(|layers| !layers.is_empty()).cloned().unwrap_or_default(),
            pieces: held
                .iter()
                .map(|&(panel, shape)| Piece { shape, casts: !panel.chrome.shadow.is_empty() })
                .collect(),
            notches: group.notches.clone(),
            ink: first.fill.opacity(first.chrome.opacity),
        })
    }
}

pub(crate) fn menu_corners(panel: usize) -> Option<[i32; 4]> {
    CORNERS.with_borrow(|corners| corners.get(panel).copied())
}

pub(crate) fn keep_menus(chain: &[usize]) {
    PANELS.with_borrow_mut(|panels| {
        let layout = Layout::of(panels, chain);
        layout.publish(panels);
        layout.prepare(panels);
        layout.reshape(panels);
        layout.finish(panels);
    });
}

pub(crate) fn skip_placing() {
    prompt::placed();
}

pub(crate) fn close_menu(restore: bool) {
    ANCHOR.set(None);
    STRIP.set(None);
    TRAIL.with_borrow_mut(|trail| trail.0.clear());
    let previous = PREVIOUS.take().filter(|previous| !previous.is_invalid());
    if let Some(previous) = previous.filter(|&previous| restore && unsafe { IsWindowVisible(previous) }.as_bool()) {
        let _ = unsafe { SetForegroundWindow(previous) };
    }
    PANELS.with_borrow(|panels| {
        for panel in panels.iter().rev().flatten() {
            panel.floating.hide();
        }
    });
}

pub(crate) fn pointer_move(submenu: Option<usize>) -> PointerMove {
    let target = submenu.and_then(|panel| {
        PANELS.with_borrow(|panels| {
            let panel = panels.get(panel)?.as_ref().filter(|panel| panel.floating.visible())?;
            let margin = physical(AIM_MARGIN, panel.ratio);
            Some(RECT { top: panel.rect.top - margin, bottom: panel.rect.bottom + margin, ..panel.rect })
        })
    });
    TRAIL.with_borrow_mut(|trail| trail.step(Instant::now(), cursor(), target))
}

struct Trail(Vec<(Instant, POINT)>);

impl Trail {
    fn step(&mut self, at: Instant, now: POINT, submenu: Option<RECT>) -> PointerMove {
        let last = self.0.last().map(|&(_, last)| last);
        if last == Some(now) {
            return PointerMove::Still;
        }
        let old = self.0.iter().take_while(|(seen, _)| at.saturating_duration_since(*seen) >= AIM_TRAIL).count();
        self.0.drain(..old.saturating_sub(1));
        let from = self.0.first().map(|&(_, from)| from);
        self.0.push((at, now));
        let moving = self.0.get(1).map_or(Duration::ZERO, |(since, _)| at.saturating_duration_since(*since));
        match (from, submenu) {
            (None, _) => PointerMove::Still,
            (Some(from), Some(rect)) if heading_into(from, now, rect) && arrives_soon(from, now, rect, moving) => {
                PointerMove::Aiming
            }
            (Some(_), _) => PointerMove::Free,
        }
    }
}

pub(crate) fn pointer_on_panel(panel: usize) -> bool {
    let at = cursor();
    PANELS.with_borrow(|panels| {
        panels
            .get(panel)
            .and_then(Option::as_ref)
            .is_some_and(|panel| panel.floating.visible() && holds(panel.rect, at))
    })
}

pub(super) fn press_stays_in_menu() -> bool {
    STRIP.get().is_some_and(|strip| holds(strip, cursor()))
}

fn holds(rect: RECT, point: POINT) -> bool {
    (rect.left..rect.right).contains(&point.x) && (rect.top..rect.bottom).contains(&point.y)
}

pub(super) fn shown() -> bool {
    PANELS.with_borrow(|panels| panels.iter().flatten().any(|panel| panel.floating.visible()))
}

fn near_edge(from: POINT, rect: RECT) -> i32 {
    if rect.left >= from.x { rect.left } else { rect.right }
}

fn arrives_soon(from: POINT, to: POINT, rect: RECT, moving: Duration) -> bool {
    let left = (near_edge(from, rect) - to.x).abs() as f32;
    let passed = (to.x - from.x).abs() as f32;
    left * moving.as_secs_f32() <= passed * AIM_ARRIVAL.as_secs_f32()
}

fn heading_into(from: POINT, to: POINT, rect: RECT) -> bool {
    let edge = near_edge(from, rect);
    let corners = [from, POINT { x: edge, y: rect.top }, POINT { x: edge, y: rect.bottom }];
    let side = |a: POINT, b: POINT| {
        i64::from(b.x - a.x) * i64::from(to.y - a.y) - i64::from(b.y - a.y) * i64::from(to.x - a.x)
    };
    let sides = [side(corners[0], corners[1]), side(corners[1], corners[2]), side(corners[2], corners[0])];
    sides.iter().all(|side| *side >= 0) || sides.iter().all(|side| *side <= 0)
}

fn spot_rect(spot: &MenuSpot) -> Option<Spot> {
    match spot.at {
        MenuAt::Cursor => {
            let point = match ANCHOR.get() {
                Some(point) => point,
                None => {
                    let point = cursor();
                    ANCHOR.set(Some(point));
                    point
                }
            };
            let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
            let ratio = ratio(scale(monitor), spot.zoom);
            let work = work_area(monitor);
            Some(Spot { rect: at_point(point, work, size(spot, ratio, work)), ratio, hanging: None, leftward: false })
        }
        MenuAt::Search { strip: [left, right], top, bottom, upward, .. } => {
            let search = ours()?;
            let window = outer(search);
            let region = REGION.get()?;
            let monitor = unsafe { MonitorFromRect(&window, MONITOR_DEFAULTTONEAREST) };
            let ratio = ratio(scale(monitor), spot.zoom);
            let span = [window.top + physical(top, ratio), window.top + physical(bottom, ratio)];
            let panel = on_screen(search, region);
            let work = work_area(monitor);
            let room = if upward { span[0] - work.top } else { work.bottom - span[1] };
            let rect = hanging(span, panel, upward, work, fitting(&spot.heights, ratio, room));
            let own = Shape::new(rect, spot.chrome.corners, ratio).radii;
            let shape = joined(panel, region.radii, rect, own, upward);
            let shade = Member { shape, held: [!upward, !upward, upward, upward] };
            let strip = RECT {
                left: window.left + physical(left, ratio),
                top: span[0],
                right: window.left + physical(right, ratio),
                bottom: span[1],
            };
            Some(Spot { rect, ratio, hanging: Some(Hanging { shade, strip }), leftward: false })
        }
        MenuAt::Beside { panel, top } => {
            let (parent, parent_ratio, onward) = PANELS.with_borrow(|panels| {
                panels.get(panel)?.as_ref().map(|panel| (panel.rect, panel.ratio, panel.leftward))
            })?;
            let monitor = unsafe { MonitorFromRect(&parent, MONITOR_DEFAULTTONEAREST) };
            let ratio = ratio(scale(monitor), spot.zoom);
            let row = parent.top + physical(top, parent_ratio);
            let work = work_area(monitor);
            let rect = beside(parent, row, work, size(spot, ratio, work), onward);
            Some(Spot { rect, ratio, hanging: None, leftward: rect.left < parent.left })
        }
    }
}

fn ratio(scale: f32, zoom: f32) -> f32 {
    scale * zoom_at(zoom, scale)
}

fn size(spot: &MenuSpot, ratio: f32, work: RECT) -> [i32; 2] {
    [physical(spot.width, ratio), fitting(&spot.heights, ratio, work.bottom - work.top)]
}

fn fitting(heights: &[f32], ratio: f32, room: i32) -> i32 {
    heights.iter().rev().map(|&height| physical(height, ratio)).find(|&height| height <= room).unwrap_or(room)
}

fn at_point(point: POINT, work: RECT, [width, height]: [i32; 2]) -> RECT {
    let x = if point.x + width <= work.right { point.x } else { point.x - width };
    let y = if point.y + height <= work.bottom { point.y } else { point.y - height };
    fitted(x, y, work, [width, height])
}

fn hanging([top, bottom]: [i32; 2], panel: RECT, upward: bool, work: RECT, height: i32) -> RECT {
    if upward {
        let height = height.min(top - work.top);
        RECT { left: panel.left, top: top - height, right: panel.right, bottom: top }
    } else {
        let height = height.min(work.bottom - bottom);
        RECT { left: panel.left, top: bottom, right: panel.right, bottom: bottom + height }
    }
}

fn joined(
    panel: RECT,
    [top_left, top_right, bottom_right, bottom_left]: [i32; 4],
    rect: RECT,
    own: [i32; 4],
    upward: bool,
) -> Shape {
    let [own_top_left, own_top_right, own_bottom_right, own_bottom_left] = own;
    if upward {
        Shape { rect: RECT { top: rect.top, ..panel }, radii: [own_top_left, own_top_right, bottom_right, bottom_left] }
    } else {
        Shape {
            rect: RECT { bottom: rect.bottom, ..panel },
            radii: [top_left, top_right, own_bottom_right, own_bottom_left],
        }
    }
}

fn beside(parent: RECT, top: i32, work: RECT, [width, height]: [i32; 2], leftward: bool) -> RECT {
    let right = parent.right;
    let left = parent.left - width;
    let (fits_right, fits_left) = (right + width <= work.right, left >= work.left);
    let goes_left = if leftward { fits_left || !fits_right } else { fits_left && !fits_right };
    let x = if goes_left { left } else { right };
    fitted(x, top, work, [width, height])
}

fn fitted(x: i32, y: i32, work: RECT, [width, height]: [i32; 2]) -> RECT {
    let x = x.min(work.right - width).max(work.left);
    let y = y.min(work.bottom - height).max(work.top);
    RECT { left: x, top: y, right: x + width, bottom: y + height }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT { left: 0, top: 0, right: 1000, bottom: 800 };

    const SUBMENU: RECT = RECT { left: 400, top: 100, right: 600, bottom: 500 };

    #[test]
    fn moving_toward_a_submenu_is_aiming_at_it() {
        assert!(heading_into(POINT { x: 300, y: 300 }, POINT { x: 310, y: 290 }, SUBMENU));
        assert!(heading_into(POINT { x: 300, y: 300 }, POINT { x: 310, y: 312 }, SUBMENU));
    }

    #[test]
    fn moving_along_the_parent_or_away_is_not_aiming() {
        assert!(!heading_into(POINT { x: 300, y: 300 }, POINT { x: 300, y: 330 }, SUBMENU));
        assert!(!heading_into(POINT { x: 300, y: 300 }, POINT { x: 290, y: 300 }, SUBMENU));
    }

    fn walk(steps: &[(u64, i32, i32)], submenu: Option<RECT>) -> PointerMove {
        let start = Instant::now();
        let mut trail = Trail(Vec::new());
        let moves =
            steps.iter().map(|&(at, x, y)| trail.step(start + Duration::from_millis(at), POINT { x, y }, submenu));
        moves.last().unwrap()
    }

    #[test]
    fn a_message_without_a_new_position_is_not_a_pointer_move() {
        let repeated = walk(&[(0, 300, 300), (10, 300, 300)], Some(SUBMENU));
        assert_eq!(repeated, PointerMove::Still, "Windows repeats it when a window hides");
        assert_eq!(walk(&[(0, 300, 300)], None), PointerMove::Still, "the first sighting after opening");
        assert_eq!(walk(&[(0, 300, 300), (10, 300, 330)], None), PointerMove::Free);
        assert_eq!(walk(&[(0, 300, 300), (10, 300, 330)], Some(SUBMENU)), PointerMove::Free);
        assert_eq!(walk(&[(0, 300, 300), (10, 310, 290)], Some(SUBMENU)), PointerMove::Aiming);
    }

    #[test]
    fn a_vertical_step_of_a_diagonal_move_keeps_the_aim() {
        let diagonal = [(0, 300, 300), (8, 304, 304), (16, 308, 308), (24, 308, 309)];
        assert_eq!(walk(&diagonal, Some(SUBMENU)), PointerMove::Aiming);
    }

    #[test]
    fn drifting_sideways_on_the_way_down_the_menu_is_not_aiming() {
        let tall = RECT { bottom: 1000, ..SUBMENU };
        let path = |right: i32, down: i32| {
            (0..=15).map(|step| (step as u64 * 10, 300 + right * step, 300 + down * step)).collect::<Vec<_>>()
        };
        assert_eq!(walk(&path(1, 4), Some(tall)), PointerMove::Free, "0.9 s away from the submenu at this speed");
        assert_eq!(walk(&path(4, 4), Some(tall)), PointerMove::Aiming, "0.1 s away");
    }

    #[test]
    fn a_move_that_starts_after_a_pause_aims_at_once() {
        let started = [(0, 290, 300), (900, 300, 300), (2000, 303, 302), (2010, 307, 306)];
        assert_eq!(walk(&started, Some(SUBMENU)), PointerMove::Aiming, "the pause doesn't count as slowness");
    }

    #[test]
    fn a_pause_or_a_turn_down_the_menu_drops_the_aim() {
        let paused = [(0, 300, 300), (10, 340, 300), (900, 340, 304)];
        assert_eq!(walk(&paused, Some(SUBMENU)), PointerMove::Free);
        let turned = [(0, 300, 300), (10, 340, 300), (60, 340, 330), (120, 340, 360)];
        assert_eq!(walk(&turned, Some(SUBMENU)), PointerMove::Free);
    }

    #[test]
    fn a_submenu_on_the_left_is_aimed_at_leftward() {
        let left = RECT { left: 0, top: 100, right: 200, bottom: 500 };
        assert!(heading_into(POINT { x: 300, y: 300 }, POINT { x: 290, y: 305 }, left));
        assert!(!heading_into(POINT { x: 300, y: 300 }, POINT { x: 310, y: 300 }, left));
    }

    #[test]
    fn a_menu_opens_down_and_right_of_the_cursor() {
        let rect = at_point(POINT { x: 100, y: 200 }, WORK, [300, 400]);
        assert_eq!(rect, RECT { left: 100, top: 200, right: 400, bottom: 600 });
    }

    #[test]
    fn a_menu_near_the_corner_opens_up_and_left_of_the_cursor() {
        let rect = at_point(POINT { x: 900, y: 700 }, WORK, [300, 400]);
        assert_eq!(rect, RECT { left: 600, top: 300, right: 900, bottom: 700 });
    }

    #[test]
    fn a_menu_taller_than_the_screen_stays_inside_it() {
        let rect = at_point(POINT { x: 100, y: 500 }, WORK, [300, 900]);
        assert_eq!((rect.top, rect.bottom), (0, 900));
    }

    #[test]
    fn a_menu_takes_the_tallest_height_that_fits_on_the_screen() {
        let heights = [40.0, 76.0, 112.0];
        assert_eq!(fitting(&heights, 1.0, 800), 112);
        assert_eq!(fitting(&heights, 1.0, 100), 76);
        assert_eq!(fitting(&heights, 2.0, 200), 152);
    }

    const BAR: [i32; 2] = [100, 140];

    #[test]
    fn a_bar_menu_hangs_flush_from_the_bar_at_its_full_width() {
        let panel = RECT { left: 200, top: 100, right: 760, bottom: 140 };
        assert_eq!(hanging(BAR, panel, false, WORK, 300), RECT { left: 200, top: 140, right: 760, bottom: 440 });
        let panel = RECT { left: 200, top: 400, right: 760, bottom: 440 };
        assert_eq!(hanging([400, 440], panel, true, WORK, 300), RECT { left: 200, top: 100, right: 760, bottom: 400 });
    }

    #[test]
    fn a_bar_menu_is_as_tall_as_its_items_whatever_the_bar_showed_before() {
        let panel = RECT { left: 200, top: 100, right: 760, bottom: 500 };
        assert_eq!(hanging(BAR, panel, false, WORK, 120).bottom, 260);
        assert_eq!(hanging([460, 500], panel, true, WORK, 120).top, 340);
    }

    #[test]
    fn a_bar_menu_shrinks_to_the_screen_instead_of_leaving_the_bar() {
        let panel = RECT { left: 200, top: 600, right: 760, bottom: 640 };
        assert_eq!(hanging([600, 640], panel, false, WORK, 300), RECT { left: 200, top: 640, right: 760, bottom: 800 });
    }

    #[test]
    fn only_the_strip_itself_holds_a_press() {
        let strip = RECT { left: 700, top: 100, right: 760, bottom: 140 };
        assert!(holds(strip, POINT { x: 700, y: 100 }));
        assert!(holds(strip, POINT { x: 759, y: 139 }));
        assert!(!holds(strip, POINT { x: 699, y: 120 }), "the query field beside the buttons");
        assert!(!holds(strip, POINT { x: 760, y: 120 }));
        assert!(!holds(strip, POINT { x: 720, y: 140 }));
    }

    #[test]
    fn a_bar_and_its_menu_cast_one_shadow_rounded_at_their_far_ends() {
        let panel = RECT { left: 200, top: 100, right: 760, bottom: 140 };
        let menu = RECT { left: 200, top: 140, right: 760, bottom: 440 };
        let shade = joined(panel, [2, 3, 8, 8], menu, [0, 0, 6, 7], false);
        assert_eq!((shade.rect, shade.radii), (RECT { left: 200, top: 100, right: 760, bottom: 440 }, [2, 3, 6, 7]));
        let panel = RECT { left: 200, top: 400, right: 760, bottom: 440 };
        let menu = RECT { left: 200, top: 100, right: 760, bottom: 400 };
        let shade = joined(panel, [8, 8, 2, 3], menu, [6, 7, 0, 0], true);
        assert_eq!((shade.rect, shade.radii), (RECT { left: 200, top: 100, right: 760, bottom: 440 }, [6, 7, 2, 3]));
    }

    #[test]
    fn a_submenu_lines_up_with_its_row_right_of_the_parent() {
        let parent = RECT { left: 100, top: 100, right: 400, bottom: 500 };
        assert_eq!(beside(parent, 180, WORK, [200, 300], false), RECT { left: 400, top: 180, right: 600, bottom: 480 });
    }

    #[test]
    fn a_submenu_flips_left_and_rises_when_the_screen_ends() {
        let parent = RECT { left: 600, top: 100, right: 900, bottom: 700 };
        assert_eq!(beside(parent, 600, WORK, [200, 300], false), RECT { left: 400, top: 500, right: 600, bottom: 800 });
    }
    #[test]
    fn submenus_keep_going_the_way_the_first_one_went() {
        let parent = RECT { left: 400, top: 100, right: 600, bottom: 500 };
        let onward = |leftward: bool| beside(parent, 180, WORK, [200, 300], leftward).left;
        assert_eq!((onward(true), onward(false)), (200, 600));
        let near_left = RECT { left: 100, top: 100, right: 300, bottom: 500 };
        assert_eq!(beside(near_left, 180, WORK, [200, 300], true).left, 300, "no room left: back to the right");
    }
}
