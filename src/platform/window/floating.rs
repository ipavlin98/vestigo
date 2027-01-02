use super::backdrop::Backdrop;
use super::shadow::{Look, Shadow, Union};
use super::{Shape, cloak, drop_frame, glass, handle, outer, paint_now, prompt, set_attribute};
use crate::theme::Chrome;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY, DWMWA_TRANSITIONS_FORCEDISABLED,
};
use windows::Win32::UI::Shell::SetWindowSubclass;
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, IsWindowVisible, MA_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetWindowPos, ShowWindow,
    WM_MOUSEACTIVATE, WM_NCCALCSIZE, WS_EX_NOACTIVATE, WS_EX_TOPMOST,
};
use windows::core::BOOL;

const FLOATING: usize = 4;
const QUIET: usize = 0;
const ACTIVATES: usize = 1;

pub(super) struct Floating {
    hwnd: HWND,
    what: &'static str,
    region: Option<Shape>,
    opacity: Option<f32>,
    shadow: Option<Shadow>,
    backdrop: Option<Backdrop>,
}

impl Floating {
    pub(super) fn attach(
        window: &gpui::Window,
        activates: bool,
        what: &'static str,
        cx: &mut gpui::App,
    ) -> Option<Self> {
        let hwnd = handle(window)?;
        unsafe {
            set_attribute(hwnd, DWMWA_NCRENDERING_POLICY, &DWMNCRP_DISABLED);
            set_attribute(hwnd, DWMWA_BORDER_COLOR, &DWMWA_COLOR_NONE);
            set_attribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &BOOL::from(true));
            if !activates {
                glass::restyle(hwnd, glass::styles(hwnd) | WS_EX_NOACTIVATE);
            }
            let data = if activates { ACTIVATES } else { QUIET };
            if !SetWindowSubclass(hwnd, Some(floating), FLOATING, data).as_bool() {
                log::warn!("Couldn't remove the frame of the {what}");
            }
        }
        drop_frame(hwnd, cx);
        let shadow =
            Shadow::create(WS_EX_TOPMOST).inspect_err(|error| log::warn!("The {what} has no shadow: {error:#}")).ok();
        Some(Self { hwnd, what, region: None, opacity: None, shadow, backdrop: None })
    }

    pub(super) fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub(super) fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }

    pub(super) fn place(&mut self, rect: RECT, ratio: f32, chrome: &Chrome) {
        let shape = Shape::new(rect, chrome.corners, ratio);
        self.stand(shape, ratio, chrome);
        self.reveal();
        let look = Look { layers: chrome.shadow.clone(), radii: shape.radii.map(|radius| radius as f32) };
        if let Some(shadow) = self.shadow.as_mut() {
            shadow.place(self.hwnd, rect, ratio, &look);
            shadow.show(self.hwnd);
        }
    }

    pub(super) fn prepare_shadow(&mut self, union: Union, ratio: f32) {
        if let Some(shadow) = self.shadow.as_mut() {
            shadow.prepare_union(ratio, union);
        }
    }

    pub(super) fn show_shadow(&mut self) {
        if let Some(shadow) = self.shadow.as_mut() {
            shadow.show_union(self.hwnd);
        }
    }

    pub(super) fn drop_shadow(&self) {
        if let Some(shadow) = self.shadow.as_ref() {
            shadow.hide();
        }
    }

    pub(super) fn reveal(&self) {
        cloak(self.hwnd, false);
    }

    pub(super) fn reshape(&mut self, Shape { rect, radii }: Shape, frost: f32) {
        let region = Shape { rect: local(rect), radii };
        self.set_region(region);
        paint_now(self.hwnd);
        self.sync_backdrop(frost, rect, region);
    }

    pub(super) fn stand(&mut self, Shape { rect, radii }: Shape, ratio: f32, chrome: &Chrome) {
        let hwnd = self.hwnd;
        let bounds = local(rect);
        let region = Shape { rect: bounds, radii };
        let hidden = !self.visible();
        if hidden {
            cloak(hwnd, true);
        }
        if self.opacity.replace(chrome.opacity) != Some(chrome.opacity) {
            glass::opacity(hwnd, chrome.opacity);
        }
        let size_and_raise = || unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                rect.left,
                rect.top,
                bounds.right,
                bounds.bottom,
                SWP_NOACTIVATE,
            );
        };
        size_and_raise();
        if outer(hwnd) != rect {
            size_and_raise();
        }
        self.set_region(region);
        if hidden {
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
        paint_now(hwnd);
        self.sync_backdrop(chrome.frost() * ratio, rect, region);
    }

    pub(super) fn hide(&self) {
        if let Some(shadow) = self.shadow.as_ref() {
            shadow.hide();
        }
        if let Some(backdrop) = self.backdrop.as_ref() {
            backdrop.hide();
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn set_region(&mut self, region: Shape) {
        if self.region == Some(region) {
            return;
        }
        if !region.apply(self.hwnd) {
            log::warn!("Couldn't round the {}", self.what);
            return;
        }
        self.region = Some(region);
    }

    fn sync_backdrop(&mut self, blur: f32, rect: RECT, region: Shape) {
        if blur <= 0.0 {
            if let Some(backdrop) = self.backdrop.as_ref() {
                backdrop.hide();
            }
            return;
        }
        if let Some(backdrop) = Backdrop::ensure(&mut self.backdrop, WS_EX_TOPMOST, self.what) {
            backdrop.place(self.hwnd, rect, region, blur, 1.0);
        }
    }
}

fn local(rect: RECT) -> RECT {
    RECT { left: 0, top: 0, right: rect.right - rect.left, bottom: rect.bottom - rect.top }
}

unsafe extern "system" fn floating(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    match message {
        WM_NCCALCSIZE if wparam.0 != 0 => return LRESULT(0),
        WM_MOUSEACTIVATE if data == QUIET => return LRESULT(MA_NOACTIVATE as _),
        _ => {}
    }
    prompt::forward(hwnd, message, wparam, lparam)
}
