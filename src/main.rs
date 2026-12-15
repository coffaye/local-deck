#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]

mod dpapi;
mod hardware;
mod http;
mod quota;
mod selftest;
mod settings;
mod ui;

use std::fs;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let app_id: Vec<u16> = "LocalDeck.Desktop.77\0".encode_utf16().collect();
        let _ = SetCurrentProcessExplicitAppUserModelID(PCWSTR(app_id.as_ptr()));
    }

    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a.eq_ignore_ascii_case("--selftest")) {
        let ok = selftest::run();
        std::process::exit(if ok { 0 } else { 1 });
    }

    let demo_mode = args.iter().any(|a| a.eq_ignore_ascii_case("--demo"));
    let capture_dir = args
        .iter()
        .position(|a| a.eq_ignore_ascii_case("--capture"))
        .map(|idx| {
            args.get(idx + 1)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("shots"))
        });

    let capture_combos_dir = args
        .iter()
        .position(|a| a.eq_ignore_ascii_case("--capture-combos"))
        .map(|idx| {
            args.get(idx + 1)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("shots-combos"))
        });

    if let Some(dir) = capture_combos_dir {
        if let Err(e) = run_capture_combos(&dir) {
            let _ = fs::write(dir.join("capture-error.txt"), &e);
            eprintln!("capture combos failed: {e}");
            std::process::exit(2);
        }
        std::process::exit(0);
    }

    if let Some(dir) = capture_dir {
        if let Err(e) = run_capture(&dir, demo_mode) {
            let _ = fs::write(dir.join("capture-error.txt"), &e);
            eprintln!("capture failed: {e}");
            std::process::exit(2);
        }
        std::process::exit(0);
    }

    // Single-instance mutex (skipped for --selftest, --capture, and --demo preview).
    let mutex_handle = if !demo_mode {
        let mutex_name: Vec<u16> = "Local\\LocalDeck.SingleInstance\0".encode_utf16().collect();
        let h = unsafe { CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())).ok() };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe {
                let title: Vec<u16> = "桌仪\0".encode_utf16().collect();
                if let Ok(existing) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
                    if !existing.0.is_null() {
                        let _ = ShowWindow(existing, SW_RESTORE);
                        let _ = SetForegroundWindow(existing);
                    }
                }
                if let Some(handle) = h {
                    let _ = CloseHandle(handle);
                }
            }
            return;
        }
        h
    } else {
        None
    };

    if let Err(e) = ui::window::run_gui(demo_mode) {
        eprintln!("LocalDeck error: {e}");
        std::process::exit(1);
    }

    if let Some(h) = mutex_handle {
        unsafe {
            let _ = CloseHandle(h);
        }
    }
}

fn run_capture(dir: &PathBuf, demo_mode: bool) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("create capture dir: {e}"))?;
    let renderer = ui::renderer::DashboardRenderer::new()?;
    let mut state = ui::state::DashboardState::default();
    if demo_mode {
        state.apply_demo();
    } else {
        let mut sampler = hardware::SystemSampler::new(false);
        std::thread::sleep(std::time::Duration::from_millis(350));
        let snap = sampler.sample("");
        state.apply_hardware(&snap);
    }

    let shots = [
        ("01-monitor.png", 0, 0, 1.5f32),
        ("03-monitor-2x.png", 0, 0, 2.0),
        ("04-monitor-1x.png", 0, 0, 1.0),
        ("06-monitor-quota-2x.png", 1, 0, 2.0),
        ("07-monitor-quota-1x.png", 1, 0, 1.0),
        ("08-light-2x.png", 0, 1, 2.0),
        ("09-amber-2x.png", 0, 2, 2.0),
    ];

    for (name, style, palette, scale) in shots {
        let opts = ui::renderer::RenderOptions {
            style,
            palette,
            window_opacity: 1.0,
            title_bar_collapsed: false,
            always_on_top: false,
            active_tab_settings: false,
            hover: ui::renderer::TopHover::None,
            quota_mask: settings::QUOTA_MASK_ALL,
        };
        renderer.capture_to_png(&state, None, opts, scale, &dir.join(name))?;
    }

    // Settings page captures (top, scrolled bottom, Light, Amber)
    let mut sui = ui::settings_view::SettingsUiState::default();
    if demo_mode {
        sui.load_demo();
    } else {
        let cfg = settings::load_settings();
        sui.load_from(&cfg);
    }
    let max_s = sui.max_scroll(ui::renderer::TOPBAR_H);

    let settings_shots = [
        ("02-settings.png", 0, 1.5f32, 0.0f32),
        ("05-settings-1x.png", 0, 1.0, 0.0),
        ("10-settings-top-2x.png", 0, 2.0, 0.0),
        ("11-settings-bottom-2x.png", 0, 2.0, max_s),
        ("12-settings-light-2x.png", 1, 2.0, 0.0),
        ("13-settings-amber-2x.png", 2, 2.0, max_s),
    ];
    for (name, palette, scale, sy) in settings_shots {
        sui.palette_index = palette as usize;
        sui.scroll_y = sy;
        let opts = ui::renderer::RenderOptions {
            style: 0,
            palette,
            window_opacity: 1.0,
            title_bar_collapsed: false,
            always_on_top: true,
            active_tab_settings: true,
            hover: ui::renderer::TopHover::None,
            quota_mask: settings::QUOTA_MASK_ALL,
        };
        renderer.capture_to_png(&state, Some(&sui), opts, scale, &dir.join(name))?;
    }
    Ok(())
}

fn run_capture_combos(dir: &PathBuf) -> Result<(), String> {
    use settings::{
        QUOTA_BIT_ANTIGRAVITY as AGY, QUOTA_BIT_CLAUDE as CL, QUOTA_BIT_CODEX as CDX,
        QUOTA_BIT_DEEPSEEK as DS, QUOTA_BIT_MINIMAX as MM,
    };
    fs::create_dir_all(dir).map_err(|e| format!("create dir: {e}"))?;
    let renderer = ui::renderer::DashboardRenderer::new()?;
    let mut state = ui::state::DashboardState::default();
    state.apply_demo();

    let combos = [
        ("combo-1-codex.png", 0, 0, CDX),
        ("combo-1-agy.png", 1, 0, AGY),
        ("combo-1-claude.png", 0, 0, CL),
        ("combo-2-agy-ds.png", 0, 0, AGY | DS),
        ("combo-2-cl-ds.png", 1, 0, CL | DS),
        ("combo-3-cdx-cl-ds.png", 0, 0, CDX | CL | DS),
        ("combo-3-agy-cl-ds.png", 0, 0, AGY | CL | DS),
        ("combo-3-cdx-agy-mm.png", 1, 0, CDX | AGY | MM),
        ("combo-4-no-mm.png", 0, 0, CDX | AGY | CL | DS),
        ("combo-4-no-agy.png", 1, 0, CDX | CL | DS | MM),
    ];
    for (name, style, palette, mask) in combos {
        let opts = ui::renderer::RenderOptions {
            style,
            palette,
            window_opacity: 1.0,
            title_bar_collapsed: false,
            always_on_top: false,
            active_tab_settings: false,
            hover: ui::renderer::TopHover::None,
            quota_mask: mask,
        };
        renderer.capture_to_png(&state, None, opts, 2.0, &dir.join(name))?;
    }

    // Settings shot with 3/5 enabled so both ON and OFF provider pills are visible!
    let mut sui = ui::settings_view::SettingsUiState::default();
    sui.load_demo();
    sui.show_claude = false;
    sui.show_minimax = false;
    let opts = ui::renderer::RenderOptions {
        style: 0,
        palette: 0,
        window_opacity: 1.0,
        title_bar_collapsed: false,
        always_on_top: true,
        active_tab_settings: true,
        hover: ui::renderer::TopHover::None,
        quota_mask: CDX | AGY | DS,
    };
    renderer.capture_to_png(&state, Some(&sui), opts, 2.0, &dir.join("combo-settings-3of5.png"))?;
    Ok(())
}
