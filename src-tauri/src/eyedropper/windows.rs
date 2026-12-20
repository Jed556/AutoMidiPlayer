use super::{Frame, Monitor};
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    GetPixel, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT,
    DIB_RGB_COLORS, SRCCOPY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_WINDOWEDGE, WS_OVERLAPPEDWINDOW,
    WS_POPUP,
};

pub(super) struct Reader;

// Tao can restore caption bits while showing a top-level window, even with
// decorations disabled. Keep only the frameless popup on this picker HWND.
pub(super) fn remove_frame(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let hwnd = window.hwnd()?.0;
    // SAFETY: this is the picker's own live window. Both fields are 32-bit
    // style flags. Refresh the non-client area without reordering or resizing.
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let extended = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let popup = (style & !WS_OVERLAPPEDWINDOW) | WS_POPUP;
        let borderless = extended & !WS_EX_WINDOWEDGE;
        if style != popup || extended != borderless {
            SetWindowLongW(hwnd, GWL_STYLE, popup as i32);
            SetWindowLongW(hwnd, GWL_EXSTYLE, borderless as i32);
            if SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            ) == 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
        }
    }
    Ok(())
}

impl Reader {
    pub(super) fn open() -> Result<Self, String> {
        Ok(Self)
    }

    pub(super) fn pixel(&self, x: i32, y: i32) -> Result<[u8; 3], String> {
        // SAFETY: acquire and release the screen DC on the same worker.
        // GetPixel returns a COLORREF (0x00BBGGRR) or CLR_INVALID.
        let color = unsafe {
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return Err("Screen DC unavailable".into());
            }
            let pixel = GetPixel(screen, x, y);
            ReleaseDC(null_mut(), screen);
            pixel
        };
        if color == u32::MAX {
            return Err("Could not read the desktop pixel".into());
        }
        let [r, g, b, _] = color.to_le_bytes();
        Ok([r, g, b])
    }
}

pub(super) fn capture(monitors: &[Monitor]) -> Result<Vec<Frame>, String> {
    monitors.iter().map(capture_monitor).collect()
}

fn capture_monitor(monitor: &Monitor) -> Result<Frame, String> {
    let position = monitor.position();
    let (w, h) = (monitor.size().width, monitor.size().height);
    let len = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .filter(|&n| n != 0)
        .ok_or("Invalid screen dimensions")?;
    let mut bytes = vec![0u8; len as usize];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: GDI handles remain on this thread. Deselect the bitmap before
    // reading its checked, DWORD-aligned rows and release every acquired handle.
    let captured = unsafe {
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return Err("Screen DC unavailable".into());
        }
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w as i32, h as i32);
        let mut success = false;
        if !dc.is_null() && !bitmap.is_null() {
            let previous = SelectObject(dc, bitmap);
            if !previous.is_null() {
                let copied = BitBlt(
                    dc,
                    0,
                    0,
                    w as i32,
                    h as i32,
                    screen,
                    position.x,
                    position.y,
                    SRCCOPY | CAPTUREBLT,
                );
                SelectObject(dc, previous);
                success = copied != 0
                    && GetDIBits(
                        screen,
                        bitmap,
                        0,
                        h,
                        bytes.as_mut_ptr().cast(),
                        &mut info,
                        DIB_RGB_COLORS,
                    ) == h as i32;
            }
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
        ReleaseDC(null_mut(), screen);
        success
    };
    if !captured {
        return Err("Could not capture display".into());
    }
    Ok(Frame {
        bytes,
        raw_width: w,
        crop: None,
    })
}
