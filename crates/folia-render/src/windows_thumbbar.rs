// Taskbar thumbnail transport buttons and their window-message routing.

#[cfg(windows)]
#[allow(unsafe_code)]
pub mod imp {
    use std::time::{Duration, Instant};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ThumbAction {
        Previous,
        Toggle,
        Next,
    }

    type ThumbHandler = Box<dyn Fn(ThumbAction) + Send + Sync>;
    static THUMB_HANDLER: std::sync::Mutex<Option<ThumbHandler>> = std::sync::Mutex::new(None);

    pub fn set_thumbnail_handler(handler: impl Fn(ThumbAction) + Send + Sync + 'static) {
        if let Ok(mut slot) = THUMB_HANDLER.lock() {
            *slot = Some(Box::new(handler));
        }
    }

    pub fn thumbnail_clicked(id: u32) {
        let action = match id {
            0 => ThumbAction::Previous,
            1 => ThumbAction::Toggle,
            2 => ThumbAction::Next,
            _ => return,
        };
        if let Ok(handler) = THUMB_HANDLER.lock()
            && let Some(handler) = handler.as_ref()
        {
            handler(action);
        }
    }

    fn inside_triangle(x: f32, y: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
        let side = |p: (f32, f32), q: (f32, f32)| (x - q.0) * (p.1 - q.1) - (p.0 - q.0) * (y - q.1);
        let ab = side(a, b);
        let bc = side(b, c);
        let ca = side(c, a);
        (ab >= 0.0 && bc >= 0.0 && ca >= 0.0) || (ab <= 0.0 && bc <= 0.0 && ca <= 0.0)
    }

    fn thumb_shape(action: ThumbAction, x: f32, y: f32) -> bool {
        match action {
            ThumbAction::Previous => {
                (7.0..10.0).contains(&x) && (8.0..24.0).contains(&y)
                    || inside_triangle(x, y, (23.0, 8.0), (10.0, 16.0), (23.0, 24.0))
            }
            ThumbAction::Toggle => {
                inside_triangle(x, y, (8.0, 8.0), (18.0, 16.0), (8.0, 24.0))
                    || ((20.0..22.5).contains(&x) || (24.0..26.5).contains(&x)) && (9.0..23.0).contains(&y)
            }
            ThumbAction::Next => {
                inside_triangle(x, y, (9.0, 8.0), (22.0, 16.0), (9.0, 24.0))
                    || (22.0..25.0).contains(&x) && (8.0..24.0).contains(&y)
            }
        }
    }

    /// Rasterize simple high-contrast transport glyphs into a 32-bit alpha icon.
    /// White pixels carry a one-pixel dark shadow, so the controls stay readable
    /// over both light and dark thumbnail chrome.
    fn thumb_icon(action: ThumbAction) -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
        use windows::Win32::Graphics::Gdi::{
            BI_BITFIELDS, BITMAPV5HEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HGDIOBJ,
        };
        use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, ICONINFO};
        const SIZE: usize = 32;
        let mut pixels = vec![0u8; SIZE * SIZE * 4];
        for y in 0..SIZE {
            for x in 0..SIZE {
                let at = (y * SIZE + x) * 4;
                if thumb_shape(action, x as f32 + 1.0, y as f32 + 1.0) {
                    pixels[at + 3] = 150;
                }
                if thumb_shape(action, x as f32, y as f32) {
                    pixels[at] = 255;
                    pixels[at + 1] = 255;
                    pixels[at + 2] = 255;
                    pixels[at + 3] = 255;
                }
            }
        }
        unsafe {
            let mut bitmap = BITMAPV5HEADER::default();
            bitmap.bV5Size = size_of::<BITMAPV5HEADER>() as u32;
            bitmap.bV5Width = SIZE as i32;
            bitmap.bV5Height = -(SIZE as i32);
            bitmap.bV5Planes = 1;
            bitmap.bV5BitCount = 32;
            bitmap.bV5Compression = BI_BITFIELDS;
            bitmap.bV5SizeImage = pixels.len() as u32;
            bitmap.bV5RedMask = 0x00ff_0000;
            bitmap.bV5GreenMask = 0x0000_ff00;
            bitmap.bV5BlueMask = 0x0000_00ff;
            bitmap.bV5AlphaMask = 0xff00_0000;
            let mut bits = std::ptr::null_mut();
            let color =
                CreateDIBSection(None, (&bitmap as *const BITMAPV5HEADER).cast(), DIB_RGB_COLORS, &mut bits, None, 0)
                    .ok()?;
            if bits.is_null() {
                let _ = DeleteObject(HGDIOBJ(color.0));
                return None;
            }
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
            let mask = CreateBitmap(SIZE as i32, SIZE as i32, 1, 1, None);
            let info =
                ICONINFO { fIcon: windows::core::BOOL(1), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
            let icon = CreateIconIndirect(&info).ok();
            let _ = DeleteObject(HGDIOBJ(color.0));
            if !mask.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(mask.0));
            }
            icon
        }
    }

    /// Three taskbar-preview transport buttons with raster transport glyphs.
    pub struct ThumbBar {
        installed: bool,
        attempts: u8,
        next_attempt: Option<Instant>,
    }

    impl ThumbBar {
        pub fn new() -> Self {
            Self { installed: false, attempts: 0, next_attempt: None }
        }

        pub fn install(&mut self, hwnd_value: isize, previous: &str, toggle: &str, next: &str) {
            if self.installed
                || self.attempts >= 30
                || self.next_attempt.is_some_and(|instant| instant > Instant::now())
            {
                return;
            }
            self.attempts += 1;
            self.next_attempt = Some(Instant::now() + Duration::from_secs(1));
            use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
            use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
            use windows::Win32::UI::Shell::{
                ITaskbarList3, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_ENABLED, THUMBBUTTON, TaskbarList,
            };
            use windows::Win32::UI::WindowsAndMessaging::{HICON, ICON_SMALL, SendMessageW, WM_GETICON};
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let hwnd = HWND(hwnd_value as _);
                let fallback =
                    HICON(SendMessageW(hwnd, WM_GETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(0))).0 as _);
                let previous_icon = thumb_icon(ThumbAction::Previous).unwrap_or(fallback);
                let toggle_icon = thumb_icon(ThumbAction::Toggle).unwrap_or(fallback);
                let next_icon = thumb_icon(ThumbAction::Next).unwrap_or(fallback);
                let tip = |text: &str| {
                    let mut tip = [0u16; 260];
                    for (target, source) in tip.iter_mut().zip(text.encode_utf16()) {
                        *target = source;
                    }
                    tip
                };
                let buttons = [
                    THUMBBUTTON {
                        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                        iId: 0,
                        hIcon: previous_icon,
                        szTip: tip(previous),
                        dwFlags: THBF_ENABLED,
                        ..Default::default()
                    },
                    THUMBBUTTON {
                        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                        iId: 1,
                        hIcon: toggle_icon,
                        szTip: tip(toggle),
                        dwFlags: THBF_ENABLED,
                        ..Default::default()
                    },
                    THUMBBUTTON {
                        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                        iId: 2,
                        hIcon: next_icon,
                        szTip: tip(next),
                        dwFlags: THBF_ENABLED,
                        ..Default::default()
                    },
                ];
                match CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_ALL)
                    .and_then(|taskbar: ITaskbarList3| taskbar.ThumbBarAddButtons(hwnd, &buttons))
                {
                    Ok(()) => self.installed = true,
                    Err(error) => tracing::warn!(%error, "taskbar thumbnail toolbar unavailable"),
                }
            }
        }
    }
}

#[cfg(not(windows))]
pub mod imp {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ThumbAction {
        Previous,
        Toggle,
        Next,
    }
    pub fn set_thumbnail_handler(_handler: impl Fn(ThumbAction) + Send + Sync + 'static) {}
    pub fn thumbnail_clicked(_id: u32) {}
    pub struct ThumbBar;
    impl ThumbBar {
        pub fn new() -> Self {
            Self
        }
        pub fn install(&mut self, _hwnd: isize, _previous: &str, _toggle: &str, _next: &str) {}
    }
}

pub use imp::*;
