use super::{SHELL_CLASSES, class_name_in};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongPtrW, GetWindowRect, WINDOW_STYLE, WS_CAPTION, WS_MAXIMIZE,
};

pub(in crate::platform) fn fullscreen(hwnd: HWND) -> bool {
    if hwnd.is_invalid() || class_name_in(hwnd, &SHELL_CLASSES) {
        return false;
    }
    if maximized(WINDOW_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32)) {
        return false;
    }
    let mut rect = RECT::default();
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        if GetWindowRect(hwnd, &mut rect).is_err()
            || !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool()
        {
            return false;
        }
    }
    let screen = info.rcMonitor;
    rect.left <= screen.left && rect.top <= screen.top && rect.right >= screen.right && rect.bottom >= screen.bottom
}

fn maximized(style: WINDOW_STYLE) -> bool {
    style.contains(WS_MAXIMIZE | WS_CAPTION)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        WS_BORDER, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_THICKFRAME, WS_VISIBLE,
    };

    #[test]
    fn only_a_maximized_window_with_a_title_bar_is_an_ordinary_one() {
        assert!(maximized(WS_VISIBLE | WS_OVERLAPPEDWINDOW | WS_MAXIMIZE));
        let browser_page_on_the_whole_screen = WS_OVERLAPPEDWINDOW & !(WS_CAPTION | WS_THICKFRAME);
        assert!(!maximized(WS_VISIBLE | browser_page_on_the_whole_screen | WS_MAXIMIZE));
        assert!(!maximized(WS_VISIBLE | WS_POPUP));
        assert!(!maximized(WS_VISIBLE | WS_POPUP | WS_BORDER | WS_MAXIMIZE));
        assert!(!maximized(WS_VISIBLE | WS_OVERLAPPEDWINDOW), "a game may stretch its framed window over the screen");
    }
}
