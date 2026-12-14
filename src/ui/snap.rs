use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_ControlTypePropertyId,
    UIA_ScrollBarControlTypeId, UIA_SeparatorControlTypeId, UIA_ThumbControlTypeId,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowRect, IsIconic, IsWindowVisible};

#[derive(Clone, Copy)]
struct SnapDivider {
    window: isize,
    rect: RECT,
}

pub struct WindowSnapper {
    dividers: Arc<Mutex<Vec<SnapDivider>>>,
    scanning: Arc<AtomicBool>,
    last_scan: Option<Instant>,
}

impl WindowSnapper {
    pub fn new() -> Self {
        Self {
            dividers: Arc::new(Mutex::new(Vec::new())),
            scanning: Arc::new(AtomicBool::new(false)),
            last_scan: None,
        }
    }

    pub fn apply_snap(&mut self, hwnd: HWND, moving: &mut RECT) {
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
        let threshold = ((12.0 * dpi as f64) / 96.0).round().max(1.0) as i32;
        let mut best_x: Option<i32> = None;
        let mut best_y: Option<i32> = None;

        let consider = |delta: i32, best: &mut Option<i32>| {
            if delta.abs() <= threshold && best.map_or(true, |b| delta.abs() < b.abs()) {
                *best = Some(delta);
            }
        };

        // 1. Monitor work area edges
        unsafe {
            let mon = MonitorFromRect(moving, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut info).as_bool() {
                consider(info.rcWork.left - moving.left, &mut best_x);
                consider(info.rcWork.right - moving.right, &mut best_x);
                consider(info.rcWork.top - moving.top, &mut best_y);
                consider(info.rcWork.bottom - moving.bottom, &mut best_y);
            }
        }

        // 2. Other visible top-level windows
        struct EnumCtx {
            self_hwnd: isize,
            moving: RECT,
            nearby: Vec<isize>,
            rects: Vec<RECT>,
        }
        let mut ctx = EnumCtx {
            self_hwnd: hwnd.0 as isize,
            moving: *moving,
            nearby: Vec::new(),
            rects: Vec::new(),
        };

        unsafe extern "system" fn enum_proc(other: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut EnumCtx);
            if other.0 as isize == ctx.self_hwnd || !IsWindowVisible(other).as_bool() || IsIconic(other).as_bool() {
                return BOOL(1);
            }
            let mut cloaked: i32 = 0;
            if DwmGetWindowAttribute(
                other,
                DWMWA_CLOAKED,
                &mut cloaked as *mut i32 as *mut _,
                std::mem::size_of::<i32>() as u32,
            )
            .is_ok()
                && cloaked != 0
            {
                return BOOL(1);
            }
            let mut target = RECT::default();
            if DwmGetWindowAttribute(
                other,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut target as *mut RECT as *mut _,
                std::mem::size_of::<RECT>() as u32,
            )
            .is_err()
                && GetWindowRect(other, &mut target).is_err()
            {
                return BOOL(1);
            }
            if target.right <= target.left || target.bottom <= target.top {
                return BOOL(1);
            }
            if ctx.moving.right > target.left
                && ctx.moving.left < target.right
                && ctx.moving.bottom > target.top
                && ctx.moving.top < target.bottom
            {
                ctx.nearby.push(other.0 as isize);
            }
            ctx.rects.push(target);
            BOOL(1)
        }

        unsafe {
            let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut EnumCtx as isize));
        }

        for target in &ctx.rects {
            if moving.bottom > target.top && moving.top < target.bottom {
                consider(target.left - moving.right, &mut best_x);
                consider(target.right - moving.left, &mut best_x);
                consider(target.left - moving.left, &mut best_x);
                consider(target.right - moving.right, &mut best_x);
            }
            if moving.right > target.left && moving.left < target.right {
                consider(target.top - moving.bottom, &mut best_y);
                consider(target.bottom - moving.top, &mut best_y);
                consider(target.top - moving.top, &mut best_y);
                consider(target.bottom - moving.bottom, &mut best_y);
            }
        }

        // 3. Background UI Automation divider scan (at most every 750ms)
        let due = self
            .last_scan
            .map_or(true, |t| t.elapsed() > Duration::from_millis(750));
        if due
            && !ctx.nearby.is_empty()
            && self
                .scanning
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
        {
            self.last_scan = Some(Instant::now());
            let targets: Vec<isize> = ctx.nearby.iter().copied().take(4).collect();
            let div_arc = Arc::clone(&self.dividers);
            let flag = Arc::clone(&self.scanning);
            std::thread::spawn(move || {
                let found = scan_uia_dividers(&targets);
                if let Ok(mut guard) = div_arc.lock() {
                    *guard = found;
                }
                flag.store(false, Ordering::Release);
            });
        }

        if let Ok(guard) = self.dividers.lock() {
            for cand in guard.iter() {
                if !ctx.nearby.contains(&cand.window) {
                    continue;
                }
                let d = cand.rect;
                let w = d.right - d.left;
                let h = d.bottom - d.top;
                if h >= 40 && w <= 16 && moving.bottom > d.top && moving.top < d.bottom {
                    let cx = (d.left + d.right) / 2;
                    consider(cx - moving.left, &mut best_x);
                    consider(cx - moving.right, &mut best_x);
                }
                if w >= 40 && h <= 16 && moving.right > d.left && moving.left < d.right {
                    let cy = (d.top + d.bottom) / 2;
                    consider(cy - moving.top, &mut best_y);
                    consider(cy - moving.bottom, &mut best_y);
                }
            }
        }

        if let Some(dx) = best_x {
            moving.left += dx;
            moving.right += dx;
        }
        if let Some(dy) = best_y {
            moving.top += dy;
            moving.bottom += dy;
        }
    }
}

fn scan_uia_dividers(windows_list: &[isize]) -> Vec<SnapDivider> {
    let mut found = Vec::new();
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let uia: Result<IUIAutomation, _> =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER);
        if let Ok(uia) = uia {
            let cond_sep = uia.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &windows::core::VARIANT::from(UIA_SeparatorControlTypeId.0 as i32),
            );
            let cond_thumb = uia.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &windows::core::VARIANT::from(UIA_ThumbControlTypeId.0 as i32),
            );
            if let (Ok(c1), Ok(c2)) = (cond_sep, cond_thumb) {
                if let Ok(or_cond) = uia.CreateOrCondition(&c1, &c2) {
                    let walker = uia.ControlViewWalker().ok();
                    for &raw_hwnd in windows_list {
                        let Ok(root) = uia.ElementFromHandle(HWND(raw_hwnd as _)) else {
                            continue;
                        };
                        let Ok(arr) = root.FindAll(TreeScope_Descendants, &or_cond) else {
                            continue;
                        };
                        let len = arr.Length().unwrap_or(0).min(64);
                        for i in 0..len {
                            let Ok(el) = arr.GetElement(i) else { continue };
                            if el.CurrentIsOffscreen().map(|b| b.as_bool()).unwrap_or(true) {
                                continue;
                            }
                            if let Some(w) = &walker {
                                if let Ok(parent) = w.GetParentElement(&el) {
                                    if parent.CurrentControlType().ok()
                                        == Some(UIA_ScrollBarControlTypeId)
                                    {
                                        continue;
                                    }
                                }
                            }
                            if let Ok(r) = el.CurrentBoundingRectangle() {
                                if r.right > r.left && r.bottom > r.top {
                                    found.push(SnapDivider {
                                        window: raw_hwnd,
                                        rect: r,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        if com_ok {
            CoUninitialize();
        }
    }
    found
}
