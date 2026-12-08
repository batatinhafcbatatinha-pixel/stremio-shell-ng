use std::{cmp, mem};
use winapi::ctypes::c_void;
use winapi::shared::minwindef::DWORD;
use winapi::shared::windef::HWND;
use winapi::um::dwmapi::DwmSetWindowAttribute;
use winapi::um::winuser::{
    GetClientRect, GetDpiForWindow, GetForegroundWindow, GetMonitorInfoA, GetSystemMetrics,
    GetWindowLongA, GetWindowPlacement, GetWindowRect, IsIconic, IsZoomed, MonitorFromWindow,
    SetForegroundWindow, SetWindowLongA, SetWindowPlacement, SetWindowPos, ShowWindow, GWL_EXSTYLE,
    GWL_STYLE, HWND_NOTOPMOST, HWND_TOPMOST, MONITORINFO, MONITOR_DEFAULTTONEAREST, SM_CXSCREEN,
    SM_CYSCREEN, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_RESTORE,
    WINDOWPLACEMENT, WS_CAPTION, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_STATICEDGE,
    WS_EX_TOPMOST, WS_EX_WINDOWEDGE, WS_THICKFRAME,
};

// Picture-in-picture: the video area of the small window (16:9), and its
// distance from the screen's corner, at 100% scale.
pub const PIP_WIDTH: i32 = 480;
pub const PIP_HEIGHT: i32 = 270;
const PIP_MARGIN: i32 = 16;

/// Where the window was before picture-in-picture, to put it back.
#[derive(Clone, Copy)]
pub struct PipSaved {
    placement: WINDOWPLACEMENT,
    topmost: bool,
}

/// The small window's frame for a work area (the screen without the taskbar):
/// a 16:9 video area plus the window's borders, in the bottom right corner.
pub fn pip_frame(
    work: (i32, i32, i32, i32),
    borders: (i32, i32),
    dpi: i32,
) -> (i32, i32, i32, i32) {
    let (left, top, right, bottom) = work;
    let scale = |value: i32| value * dpi / 96;
    let width = cmp::min(scale(PIP_WIDTH) + borders.0, right - left);
    let height = cmp::min(scale(PIP_HEIGHT) + borders.1, bottom - top);
    let x = cmp::max(left, right - width - scale(PIP_MARGIN));
    let y = cmp::max(top, bottom - height - scale(PIP_MARGIN));
    (x, y, width, height)
}

const DWMWA_CAPTION_COLOR: DWORD = 35;
const DWMWA_TEXT_COLOR: DWORD = 36;
const STREMIO_CAPTION_COLOR: DWORD = colorref(0x15, 0x12, 0x2b);
const WHITE_TEXT_COLOR: DWORD = colorref(0xff, 0xff, 0xff);

const fn colorref(red: DWORD, green: DWORD, blue: DWORD) -> DWORD {
    red | (green << 8) | (blue << 16)
}

// https://doc.qt.io/qt-5/qt.html#WindowState-enum
bitflags! {
    struct WindowState: u8 {
        const MINIMIZED = 0x01;
        const MAXIMIZED = 0x02;
        const FULL_SCREEN = 0x04;
        const ACTIVE = 0x08;
    }
}

#[derive(Default, Clone)]
pub struct WindowStyle {
    pub full_screen: bool,
    pub pos: (i32, i32),
    pub size: (i32, i32),
    pub style: i32,
    pub ex_style: i32,
    pub pip: Option<PipSaved>,
}

impl WindowStyle {
    pub fn get_window_state(self, hwnd: HWND) -> u32 {
        let mut state: WindowState = WindowState::empty();
        if 0 != unsafe { IsIconic(hwnd) } {
            state |= WindowState::MINIMIZED;
        }
        if 0 != unsafe { IsZoomed(hwnd) } {
            state |= WindowState::MAXIMIZED;
        }
        if hwnd == unsafe { GetForegroundWindow() } {
            state |= WindowState::ACTIVE
        }
        if self.full_screen {
            state |= WindowState::FULL_SCREEN;
        }
        state.bits() as u32
    }
    pub fn is_window_minimized(&self, hwnd: HWND) -> bool {
        0 != unsafe { IsIconic(hwnd) }
    }
    pub fn show_window_at(&self, hwnd: HWND, pos: HWND) {
        unsafe {
            SetWindowPos(
                hwnd,
                pos,
                self.pos.0,
                self.pos.1,
                self.size.0,
                self.size.1,
                SWP_FRAMECHANGED,
            );
        }
    }
    pub fn center_window(&mut self, hwnd: HWND, min_width: i32, min_height: i32) {
        let monitor_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let monitor_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        let small_side = cmp::min(monitor_w, monitor_h) * 70 / 100;
        self.size = (
            cmp::max(small_side * 16 / 9, min_width),
            cmp::max(small_side, min_height),
        );
        self.pos = ((monitor_w - self.size.0) / 2, (monitor_h - self.size.1) / 2);
        self.show_window_at(hwnd, HWND_NOTOPMOST);
    }
    pub fn restore_window_placement(&mut self, hwnd: HWND, placement: WINDOWPLACEMENT) {
        self.pos = (
            placement.rcNormalPosition.left,
            placement.rcNormalPosition.top,
        );
        self.size = (
            placement.rcNormalPosition.right - placement.rcNormalPosition.left,
            placement.rcNormalPosition.bottom - placement.rcNormalPosition.top,
        );
        unsafe {
            SetWindowPlacement(hwnd, &placement);
        }
    }
    pub fn set_title_bar_color(&self, hwnd: HWND) {
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR,
                &STREMIO_CAPTION_COLOR as *const _ as *const c_void,
                mem::size_of_val(&STREMIO_CAPTION_COLOR) as DWORD,
            );
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_TEXT_COLOR,
                &WHITE_TEXT_COLOR as *const _ as *const c_void,
                mem::size_of_val(&WHITE_TEXT_COLOR) as DWORD,
            );
        }
    }
    pub fn set_full_screen(&mut self, hwnd: HWND, full_screen: bool) {
        if self.full_screen == full_screen {
            return;
        }

        if !full_screen {
            let topmost = if self.ex_style as u32 & WS_EX_TOPMOST == WS_EX_TOPMOST {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            unsafe {
                SetWindowLongA(hwnd, GWL_STYLE, self.style);
                SetWindowLongA(hwnd, GWL_EXSTYLE, self.ex_style);
            }
            self.show_window_at(hwnd, topmost);
            self.full_screen = false;
        } else {
            unsafe {
                let mut rect = mem::zeroed();
                GetWindowRect(hwnd, &mut rect);
                self.pos = (rect.left, rect.top);
                self.size = ((rect.right - rect.left), (rect.bottom - rect.top));
                self.style = GetWindowLongA(hwnd, GWL_STYLE);
                self.ex_style = GetWindowLongA(hwnd, GWL_EXSTYLE);

                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut monitor_info: MONITORINFO = mem::zeroed();
                monitor_info.cbSize = mem::size_of_val(&monitor_info) as u32;
                if GetMonitorInfoA(monitor, &mut monitor_info) == 0 {
                    println!("GetMonitorInfoA failed");
                    return;
                }
                SetWindowLongA(
                    hwnd,
                    GWL_STYLE,
                    self.style & !(WS_CAPTION as i32 | WS_THICKFRAME as i32),
                );
                SetWindowLongA(
                    hwnd,
                    GWL_EXSTYLE,
                    self.ex_style
                        & !(WS_EX_DLGMODALFRAME as i32
                            | WS_EX_WINDOWEDGE as i32
                            | WS_EX_CLIENTEDGE as i32
                            | WS_EX_STATICEDGE as i32),
                );
                SetWindowPos(
                    hwnd,
                    HWND_NOTOPMOST,
                    monitor_info.rcMonitor.left,
                    monitor_info.rcMonitor.top,
                    monitor_info.rcMonitor.right - monitor_info.rcMonitor.left,
                    monitor_info.rcMonitor.bottom - monitor_info.rcMonitor.top,
                    SWP_FRAMECHANGED,
                );
            }
            self.full_screen = true;
        }
    }
    pub fn toggle_topmost(&mut self, hwnd: HWND) {
        let topmost = if unsafe { GetWindowLongA(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST
            == WS_EX_TOPMOST
        {
            HWND_NOTOPMOST
        } else {
            HWND_TOPMOST
        };
        unsafe {
            SetWindowPos(
                hwnd,
                topmost,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
            );
        }
        self.ex_style = unsafe { GetWindowLongA(hwnd, GWL_EXSTYLE) };
    }
    pub fn is_pip(&self) -> bool {
        self.pip.is_some()
    }
    /// Picture-in-picture: the window shrinks to a small one, always on top,
    /// in the bottom right corner of its screen; leaving it puts the window
    /// back where it was (maximized and on top or not, as before).
    pub fn set_pip(&mut self, hwnd: HWND, pip: bool) {
        if pip == self.pip.is_some() {
            return;
        }
        if pip {
            if self.full_screen {
                self.set_full_screen(hwnd, false);
            }
            unsafe {
                let mut placement: WINDOWPLACEMENT = mem::zeroed();
                placement.length = mem::size_of::<WINDOWPLACEMENT>() as u32;
                if GetWindowPlacement(hwnd, &mut placement) == 0 {
                    eprintln!("GetWindowPlacement failed");
                    return;
                }
                let topmost =
                    GetWindowLongA(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == WS_EX_TOPMOST;
                if IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut monitor_info: MONITORINFO = mem::zeroed();
                monitor_info.cbSize = mem::size_of_val(&monitor_info) as u32;
                if GetMonitorInfoA(monitor, &mut monitor_info) == 0 {
                    eprintln!("GetMonitorInfoA failed");
                    return;
                }
                let mut window = mem::zeroed();
                let mut client = mem::zeroed();
                GetWindowRect(hwnd, &mut window);
                GetClientRect(hwnd, &mut client);
                let borders = (
                    (window.right - window.left) - (client.right - client.left),
                    (window.bottom - window.top) - (client.bottom - client.top),
                );
                let work = monitor_info.rcWork;
                let (x, y, width, height) = pip_frame(
                    (work.left, work.top, work.right, work.bottom),
                    borders,
                    GetDpiForWindow(hwnd) as i32,
                );
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    width,
                    height,
                    SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
                self.pip = Some(PipSaved { placement, topmost });
            }
        } else if let Some(saved) = self.pip.take() {
            unsafe {
                SetWindowPlacement(hwnd, &saved.placement);
                SetWindowPos(
                    hwnd,
                    if saved.topmost {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
                );
            }
        }
        self.ex_style = unsafe { GetWindowLongA(hwnd, GWL_EXSTYLE) };
    }
    pub fn set_active(&mut self, hwnd: HWND) {
        unsafe {
            SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pip_frame_sits_in_the_bottom_right_corner() {
        // 1920x1080 with a 48 px taskbar, 16 px of borders and a 39 px title bar.
        let (x, y, width, height) = pip_frame((0, 0, 1920, 1032), (16, 39), 96);
        assert_eq!((width, height), (480 + 16, 270 + 39));
        assert_eq!((x, y), (1920 - 496 - 16, 1032 - 309 - 16));
    }

    #[test]
    fn pip_frame_follows_the_screen_scale() {
        let (_, _, width, height) = pip_frame((0, 0, 3840, 2100), (0, 0), 192);
        assert_eq!((width, height), (960, 540));
    }

    #[test]
    fn pip_frame_stays_inside_a_small_screen() {
        // Second monitor left of the main one, smaller than the window.
        let (x, y, width, height) = pip_frame((-400, 0, 0, 300), (16, 39), 96);
        assert!(x >= -400 && y >= 0);
        assert!(x + width <= 0 && y + height <= 300);
    }
}
