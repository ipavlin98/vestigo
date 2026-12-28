use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW, WINDOW_EX_STYLE,
    WS_EX_LAYERED,
};

pub(super) fn behind(whole: f32, share: f32) -> f32 {
    let clear = 1.0 - whole * share;
    if clear <= 0.0 { 1.0 } else { (share * (1.0 - whole) / clear).clamp(0.0, 1.0) }
}

pub(super) fn styles(hwnd: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32)
}

pub(super) fn restyle(hwnd: HWND, styles: WINDOW_EX_STYLE) {
    unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, styles.0 as _) };
}

pub(super) fn opacity(hwnd: HWND, opacity: f32) {
    let style = styles(hwnd);
    if opacity >= 1.0 {
        if style.contains(WS_EX_LAYERED) {
            restyle(hwnd, style & !WS_EX_LAYERED);
        }
        return;
    }
    alpha(hwnd, opacity);
}

pub(super) fn alpha(hwnd: HWND, opacity: f32) {
    let style = styles(hwnd);
    if !style.contains(WS_EX_LAYERED) {
        restyle(hwnd, style | WS_EX_LAYERED);
    }
    let alpha = (opacity.clamp(0.0, 1.0) * f32::from(u8::MAX)).round() as u8;
    if unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA) }.is_err() {
        log::warn!("Couldn't make the window translucent");
    }
}

#[cfg(test)]
mod tests {
    use super::behind;

    #[test]
    fn a_window_and_its_blur_fade_in_as_one() {
        for whole in [0.3, 0.84, 0.99] {
            for step in 0..=10 {
                let share = step as f32 / 10.0;
                let seen_through = (1.0 - whole * share) * (1.0 - behind(whole, share));
                assert!((seen_through - (1.0 - share)).abs() < 1e-5, "{whole} at {share}: {seen_through}");
            }
        }
        assert_eq!(behind(1.0, 1.0), 1.0);
    }
}
