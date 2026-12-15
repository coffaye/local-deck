use crate::settings::{
    QUOTA_BIT_ANTIGRAVITY, QUOTA_BIT_CLAUDE, QUOTA_BIT_CODEX, QUOTA_BIT_DEEPSEEK,
    QUOTA_BIT_MINIMAX, QUOTA_MASK_ALL,
};
use crate::ui::settings_view::{SettingsHit, SettingsUiState, ToggleId};
use crate::ui::state::{DashboardState, Tone};
use crate::ui::theme::{get_palette, with_alpha, ThemePalette};
use std::path::Path;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1Factory1, ID2D1RenderTarget,
    ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_ROUND,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_LINE_JOIN_ROUND, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory5, IDWriteFontCollection, IDWriteFontCollection1,
    IDWriteInMemoryFontFileLoader, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_FAR,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppPBGRA,
    IWICBitmap, IWICImagingFactory, WICBitmapCacheOnDemand, WICBitmapDitherTypeNone,
    WICBitmapLockRead, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};

const DSEG7_BYTES: &[u8] = include_bytes!("../../assets/DSEG7Classic-BoldItalic.ttf");
const LOGO_PNG: &[u8] = include_bytes!("../../assets/LocalDeck-logo.png");

pub const WINDOW_W: f32 = 360.0;
pub const WINDOW_H: f32 = 360.0;
pub const TOPBAR_H: f32 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopHover {
    None,
    TabMonitor,
    TabSettings,
    Pin,
    Minimize,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaProvider {
    Codex,
    Antigravity,
    Claude,
    DeepSeek,
    MiniMax,
}

#[derive(Debug, Clone, Copy)]
pub struct QuotaRowPlan {
    pub row1: [Option<QuotaProvider>; 3],
    pub row1_len: usize,
    pub row2: [Option<QuotaProvider>; 3],
    pub row2_len: usize,
}

impl QuotaRowPlan {
    pub fn row1_slice(&self) -> &[Option<QuotaProvider>] {
        &self.row1[..self.row1_len]
    }
    pub fn row2_slice(&self) -> &[Option<QuotaProvider>] {
        &self.row2[..self.row2_len]
    }
}

/// Zero-allocation deterministic layout planner for all 31 non-empty subsets (1..=5).
/// Guarantees:
/// - Antigravity (wide 2x2 table) is never squeezed into a 3-column row.
/// - Whenever both Claude and DeepSeek are enabled, they always share the same row.
pub fn plan_quota_rows(mask: u8) -> QuotaRowPlan {
    let m = if (mask & QUOTA_MASK_ALL) == 0 {
        QUOTA_MASK_ALL
    } else {
        mask & QUOTA_MASK_ALL
    };

    let has = |bit: u8| (m & bit) != 0;
    let mut enabled = [None; 5];
    let mut n = 0usize;
    for (bit, prov) in [
        (QUOTA_BIT_CODEX, QuotaProvider::Codex),
        (QUOTA_BIT_ANTIGRAVITY, QuotaProvider::Antigravity),
        (QUOTA_BIT_CLAUDE, QuotaProvider::Claude),
        (QUOTA_BIT_DEEPSEEK, QuotaProvider::DeepSeek),
        (QUOTA_BIT_MINIMAX, QuotaProvider::MiniMax),
    ] {
        if has(bit) {
            enabled[n] = Some(prov);
            n += 1;
        }
    }

    let mut plan = QuotaRowPlan {
        row1: [None; 3],
        row1_len: 0,
        row2: [None; 3],
        row2_len: 0,
    };

    match n {
        1 => {
            plan.row1[0] = enabled[0];
            plan.row1_len = 1;
        }
        2 => {
            plan.row1[0] = enabled[0];
            plan.row1[1] = enabled[1];
            plan.row1_len = 2;
        }
        3 => {
            if has(QUOTA_BIT_ANTIGRAVITY) {
                if has(QUOTA_BIT_CODEX) {
                    // [Codex | Antigravity] on top, single remaining card wide on bottom
                    plan.row1[0] = Some(QuotaProvider::Codex);
                    plan.row1[1] = Some(QuotaProvider::Antigravity);
                    plan.row1_len = 2;
                    for p in enabled.into_iter().flatten() {
                        if p != QuotaProvider::Codex && p != QuotaProvider::Antigravity {
                            plan.row2[0] = Some(p);
                            plan.row2_len = 1;
                            break;
                        }
                    }
                } else {
                    // Antigravity full-width on top, 2 compact cards balanced on bottom
                    plan.row1[0] = Some(QuotaProvider::Antigravity);
                    plan.row1_len = 1;
                    let mut idx = 0;
                    for p in enabled.into_iter().flatten() {
                        if p != QuotaProvider::Antigravity {
                            plan.row2[idx] = Some(p);
                            idx += 1;
                        }
                    }
                    plan.row2_len = idx;
                }
            } else {
                // 1 row x 3 cols (no Antigravity -> plenty of width for all 3!)
                plan.row1[0] = enabled[0];
                plan.row1[1] = enabled[1];
                plan.row1[2] = enabled[2];
                plan.row1_len = 3;
            }
        }
        4 => {
            // 2x2 grid: keep dual-window/wide cards on top, balance cards (Claude/DeepSeek) paired on bottom.
            if !has(QUOTA_BIT_MINIMAX) {
                plan.row1 = [Some(QuotaProvider::Codex), Some(QuotaProvider::Antigravity), None];
                plan.row2 = [Some(QuotaProvider::Claude), Some(QuotaProvider::DeepSeek), None];
            } else if !has(QUOTA_BIT_DEEPSEEK) {
                plan.row1 = [Some(QuotaProvider::Codex), Some(QuotaProvider::Antigravity), None];
                plan.row2 = [Some(QuotaProvider::Claude), Some(QuotaProvider::MiniMax), None];
            } else if !has(QUOTA_BIT_CLAUDE) {
                plan.row1 = [Some(QuotaProvider::Codex), Some(QuotaProvider::Antigravity), None];
                plan.row2 = [Some(QuotaProvider::DeepSeek), Some(QuotaProvider::MiniMax), None];
            } else if !has(QUOTA_BIT_ANTIGRAVITY) {
                plan.row1 = [Some(QuotaProvider::Codex), Some(QuotaProvider::MiniMax), None];
                plan.row2 = [Some(QuotaProvider::Claude), Some(QuotaProvider::DeepSeek), None];
            } else {
                // Missing Codex
                plan.row1 = [Some(QuotaProvider::Antigravity), Some(QuotaProvider::MiniMax), None];
                plan.row2 = [Some(QuotaProvider::Claude), Some(QuotaProvider::DeepSeek), None];
            }
            plan.row1_len = 2;
            plan.row2_len = 2;
        }
        _ => {
            plan.row1 = [Some(QuotaProvider::Codex), Some(QuotaProvider::Antigravity), None];
            plan.row1_len = 2;
            plan.row2 = [
                Some(QuotaProvider::Claude),
                Some(QuotaProvider::DeepSeek),
                Some(QuotaProvider::MiniMax),
            ];
            plan.row2_len = 3;
        }
    }
    plan
}

fn provider_weight(p: QuotaProvider) -> f32 {
    match p {
        QuotaProvider::Antigravity => 1.65,
        QuotaProvider::Codex => 1.35,
        QuotaProvider::MiniMax => 1.08,
        QuotaProvider::Claude => 1.00,
        QuotaProvider::DeepSeek => 1.00,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RenderOptions {
    pub style: i32,              // 0 = 性能优先, 1 = 额度优先
    pub palette: i32,            // 0 = Cyberpunk, 1 = Light, 2 = Amber
    pub window_opacity: f32,     // 0.35..1.0 (backdrop alpha only)
    pub title_bar_collapsed: bool,
    pub always_on_top: bool,
    pub active_tab_settings: bool,
    pub hover: TopHover,
    pub quota_mask: u8,
}

pub struct DashboardRenderer {
    d2d: ID2D1Factory1,
    dwrite: IDWriteFactory5,
    wic: IWICImagingFactory,
    _font_loader: IDWriteInMemoryFontFileLoader,
    dseg_collection: Option<IDWriteFontCollection>,
    logo_wic: Option<IWICBitmap>,
}

impl DashboardRenderer {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let d2d: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1CreateFactory: {e}"))?;
            let dwrite: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory: {e}"))?;
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("WICImagingFactory: {e}"))?;

            let font_loader = dwrite
                .CreateInMemoryFontFileLoader()
                .map_err(|e| format!("CreateInMemoryFontFileLoader: {e}"))?;
            let _ = dwrite.RegisterFontFileLoader(&font_loader);

            let dseg_collection = build_dseg_collection(&dwrite, &font_loader);
            let logo_wic = decode_png_to_wic(&wic, LOGO_PNG);

            Ok(Self {
                d2d,
                dwrite,
                wic,
                _font_loader: font_loader,
                dseg_collection,
                logo_wic,
            })
        }
    }

    /// Renders the 360x360 (or 360x330 when collapsed) dashboard into premultiplied PBGRA32 pixels.
    pub fn render_to_bgra(
        &self,
        state: &DashboardState,
        settings_ui: Option<&SettingsUiState>,
        opts: RenderOptions,
        scale: f32,
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let dip_h = if opts.title_bar_collapsed {
            WINDOW_H - TOPBAR_H
        } else {
            WINDOW_H
        };
        let px_w = (WINDOW_W * scale).round().max(1.0) as u32;
        let px_h = (dip_h * scale).round().max(1.0) as u32;

        let bitmap = self.render_to_wic(state, settings_ui, opts, scale, px_w, px_h)?;
        unsafe {
            let rect = WICRect {
                X: 0,
                Y: 0,
                Width: px_w as i32,
                Height: px_h as i32,
            };
            let lock = bitmap
                .Lock(&rect, WICBitmapLockRead.0 as u32)
                .map_err(|e| format!("WIC Lock: {e}"))?;
            let stride = lock.GetStride().map_err(|e| format!("GetStride: {e}"))? as usize;
            let mut ptr = std::ptr::null_mut();
            let mut size = 0u32;
            lock.GetDataPointer(&mut size, &mut ptr)
                .map_err(|e| format!("GetDataPointer: {e}"))?;

            let mut out = vec![0u8; (px_w as usize) * (px_h as usize) * 4];
            let row_bytes = (px_w as usize) * 4;
            let src = std::slice::from_raw_parts(ptr, size as usize);
            for y in 0..(px_h as usize) {
                let s_off = y * stride;
                let d_off = y * row_bytes;
                if s_off + row_bytes <= src.len() {
                    out[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
                }
            }
            Ok((px_w, px_h, out))
        }
    }

    pub fn capture_to_png(
        &self,
        state: &DashboardState,
        settings_ui: Option<&SettingsUiState>,
        opts: RenderOptions,
        scale: f32,
        path: &Path,
    ) -> Result<(), String> {
        let dip_h = if opts.title_bar_collapsed {
            WINDOW_H - TOPBAR_H
        } else {
            WINDOW_H
        };
        let px_w = (WINDOW_W * scale).round().max(1.0) as u32;
        let px_h = (dip_h * scale).round().max(1.0) as u32;
        let bitmap = self.render_to_wic(state, settings_ui, opts, scale, px_w, px_h)?;

        unsafe {
            let stream = self
                .wic
                .CreateStream()
                .map_err(|e| format!("CreateStream: {e}"))?;
            let path_w: Vec<u16> = path
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            stream
                .InitializeFromFilename(PCWSTR(path_w.as_ptr()), GENERIC_WRITE.0)
                .map_err(|e| format!("InitializeFromFilename: {e}"))?;

            let encoder = self
                .wic
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
                .map_err(|e| format!("CreateEncoder: {e}"))?;
            encoder
                .Initialize(&stream, windows::Win32::Graphics::Imaging::WICBitmapEncoderNoCache)
                .map_err(|e| format!("Encoder Init: {e}"))?;

            let mut frame = None;
            encoder
                .CreateNewFrame(&mut frame, std::ptr::null_mut())
                .map_err(|e| format!("CreateNewFrame: {e}"))?;
            let frame = frame.ok_or_else(|| "CreateNewFrame returned None".to_string())?;
            frame
                .Initialize(None)
                .map_err(|e| format!("Frame Init: {e}"))?;
            frame
                .SetSize(px_w, px_h)
                .map_err(|e| format!("Frame SetSize: {e}"))?;
            let mut fmt = GUID_WICPixelFormat32bppPBGRA;
            frame
                .SetPixelFormat(&mut fmt)
                .map_err(|e| format!("Frame SetPixelFormat: {e}"))?;
            frame
                .WriteSource(&bitmap, std::ptr::null())
                .map_err(|e| format!("Frame WriteSource: {e}"))?;
            frame.Commit().map_err(|e| format!("Frame Commit: {e}"))?;
            encoder
                .Commit()
                .map_err(|e| format!("Encoder Commit: {e}"))?;
        }
        Ok(())
    }

    fn render_to_wic(
        &self,
        state: &DashboardState,
        settings_ui: Option<&SettingsUiState>,
        opts: RenderOptions,
        scale: f32,
        px_w: u32,
        px_h: u32,
    ) -> Result<IWICBitmap, String> {
        unsafe {
            let wic_bmp = self
                .wic
                .CreateBitmap(
                    px_w,
                    px_h,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapCacheOnDemand,
                )
                .map_err(|e| format!("CreateBitmap: {e}"))?;

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * scale,
                dpiY: 96.0 * scale,
                ..Default::default()
            };

            let rt: ID2D1RenderTarget = self
                .d2d
                .CreateWicBitmapRenderTarget(&wic_bmp, &rt_props)
                .map_err(|e| format!("CreateWicBitmapRenderTarget: {e}"))?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            let logo_d2d = self
                .logo_wic
                .as_ref()
                .and_then(|src| rt.CreateBitmapFromWicBitmap(src, None).ok());

            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            let pal = get_palette(opts.palette);
            self.draw_all(&rt, state, settings_ui, &pal, opts, logo_d2d.as_ref());

            rt.EndDraw(None, None)
                .map_err(|e| format!("EndDraw: {e}"))?;
            Ok(wic_bmp)
        }
    }

    fn draw_all(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        settings_ui: Option<&SettingsUiState>,
        pal: &ThemePalette,
        opts: RenderOptions,
        logo: Option<&ID2D1Bitmap>,
    ) {
        let total_h = if opts.title_bar_collapsed {
            WINDOW_H - TOPBAR_H
        } else {
            WINDOW_H
        };

        // 1. Backdrop (only backdrop alpha scales with window_opacity; text stays 100% opaque!)
        let alpha = opts.window_opacity.clamp(0.35, 1.0);
        let bg_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 1.0,
                top: 1.0,
                right: WINDOW_W - 1.0,
                bottom: total_h - 1.0,
            },
            radiusX: 7.5,
            radiusY: 7.5,
        };
        if let Some(grad) = make_vgrad(
            rt,
            0.0,
            total_h,
            with_alpha(pal.backdrop_top, alpha),
            with_alpha(pal.backdrop_bottom, alpha),
        ) {
            unsafe { rt.FillRoundedRectangle(&bg_rr, &grad) };
        }
        // Frame outer border
        if let Some(br) = solid(rt, pal.frame_line) {
            let border_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: WINDOW_W - 0.5,
                    bottom: total_h - 0.5,
                },
                radiusX: 8.0,
                radiusY: 8.0,
            };
            unsafe { rt.DrawRoundedRectangle(&border_rr, &br, 1.0, None) };
        }

        // 2. TopBar
        let body_y = if opts.title_bar_collapsed {
            0.0
        } else {
            self.draw_topbar(rt, pal, opts, logo);
            TOPBAR_H
        };

        // 3. Body: Settings Page or Monitor Page
        if opts.active_tab_settings {
            if let Some(sui) = settings_ui {
                self.draw_settings_page(rt, sui, pal, body_y);
                return;
            }
        }

        let x0 = 8.0;
        let w = WINDOW_W - 16.0; // 344 DIP

        if opts.style == 1 {
            // 额度优先
            self.draw_quota_panel(rt, state, pal, x0, body_y + 4.0, w, 158.0, true, opts.quota_mask);
            self.draw_hero_row(rt, state, pal, x0, body_y + 166.0, w, 62.0, true);
            self.draw_chart_panel(rt, state, pal, x0, body_y + 232.0, w, 46.0);
            self.draw_specs_row(rt, state, pal, x0, body_y + 282.0, w, 38.0);
        } else {
            // 性能优先 (default)
            self.draw_hero_row(rt, state, pal, x0, body_y + 4.0, w, 74.0, false);
            self.draw_chart_panel(rt, state, pal, x0, body_y + 82.0, w, 54.0);
            self.draw_specs_row(rt, state, pal, x0, body_y + 140.0, w, 38.0);
            self.draw_quota_panel(rt, state, pal, x0, body_y + 182.0, w, 138.0, false, opts.quota_mask);
        }
    }

    fn draw_settings_page(
        &self,
        rt: &ID2D1RenderTarget,
        sui: &SettingsUiState,
        pal: &ThemePalette,
        body_y: f32,
    ) {
        let lay = sui.build_layout(body_y);

        // ── 1. Scrollable viewport content (clipped cleanly) ──
        unsafe {
            rt.PushAxisAlignedClip(&lay.viewport, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }

        // Cards
        let card_fill = solid(rt, pal.card_overlay);
        let card_line = solid(rt, pal.screen_line);
        for c in &lay.cards {
            let rr = D2D1_ROUNDED_RECT {
                rect: *c,
                radiusX: 5.0,
                radiusY: 5.0,
            };
            if let Some(br) = &card_fill {
                unsafe { rt.FillRoundedRectangle(&rr, br) };
            }
            if let Some(br) = &card_line {
                unsafe { rt.DrawRoundedRectangle(&rr, br, 1.0, None) };
            }
        }

        // Section headings & field labels
        for (text, rect, is_section) in &lay.labels {
            let (sz, wt, col) = if *is_section {
                (9.5, DWRITE_FONT_WEIGHT_BOLD, pal.text)
            } else {
                (8.5, DWRITE_FONT_WEIGHT_NORMAL, pal.muted)
            };
            self.draw_text(
                rt,
                text,
                pal.ui_font,
                false,
                sz,
                wt,
                DWRITE_FONT_STYLE_NORMAL,
                col,
                *rect,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }

        // Inline status lines
        for (text, tone, rect) in &lay.statuses {
            if !text.is_empty() {
                self.draw_text(
                    rt,
                    text,
                    pal.ui_font,
                    false,
                    7.8,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    tone_color(pal, *tone),
                    *rect,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                );
            }
        }

        // Text / password inputs
        for (fid, rect, is_pwd, _readonly) in &lay.fields {
            let is_focused = sui.focused_field == Some(*fid);
            let is_hovered = sui.hover == SettingsHit::Field(*fid);
            let rr = D2D1_ROUNDED_RECT {
                rect: *rect,
                radiusX: 4.0,
                radiusY: 4.0,
            };
            if let Some(bg) = solid(rt, pal.field_bg) {
                unsafe { rt.FillRoundedRectangle(&rr, &bg) };
            }
            let border_col = if is_focused {
                pal.accent_cyan
            } else if is_hovered {
                pal.muted
            } else {
                pal.frame_line
            };
            if let Some(bd) = solid(rt, border_col) {
                unsafe { rt.DrawRoundedRectangle(&rr, &bd, if is_focused { 1.2 } else { 1.0 }, None) };
            }

            let raw = sui.field_text(*fid);
            let display = if *is_pwd {
                "•".repeat(raw.chars().count())
            } else {
                raw.to_string()
            };
            let text_rect = D2D_RECT_F {
                left: rect.left + 6.0,
                top: rect.top + 1.0,
                right: rect.right - 6.0,
                bottom: rect.bottom - 1.0,
            };
            let avail_w = (text_rect.right - text_rect.left).max(10.0);
            let measured = if display.is_empty() {
                0.0
            } else {
                self.measure_text_width(
                    &display,
                    pal.ui_font,
                    false,
                    8.5,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                )
            };
            let align = if is_focused && measured > avail_w - 2.0 {
                DWRITE_TEXT_ALIGNMENT_TRAILING
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            };
            if !display.is_empty() {
                self.draw_text(
                    rt,
                    &display,
                    pal.ui_font,
                    false,
                    8.5,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    pal.text,
                    text_rect,
                    align,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                );
            }
            if is_focused {
                let cx = (text_rect.left + measured + 1.0).min(text_rect.right - 1.0);
                if let Some(cbr) = solid(rt, pal.accent_cyan) {
                    unsafe {
                        rt.DrawLine(
                            D2D_POINT_2F { x: cx, y: rect.top + 5.0 },
                            D2D_POINT_2F { x: cx, y: rect.bottom - 5.0 },
                            &cbr,
                            1.2,
                            None,
                        );
                    }
                }
            }
        }

        // Non-primary buttons inside cards
        for (bid, text, rect, is_primary) in &lay.buttons {
            if *is_primary {
                continue;
            }
            let hovered = sui.hover == SettingsHit::Button(*bid);
            let rr = D2D1_ROUNDED_RECT {
                rect: *rect,
                radiusX: 4.0,
                radiusY: 4.0,
            };
            let fill_col = if hovered {
                pal.hover_bg
            } else {
                with_alpha(pal.field_bg, 0.85)
            };
            let border_col = if hovered { pal.accent_cyan } else { pal.frame_line };
            if let Some(bg) = solid(rt, fill_col) {
                unsafe { rt.FillRoundedRectangle(&rr, &bg) };
            }
            if let Some(bd) = solid(rt, border_col) {
                unsafe { rt.DrawRoundedRectangle(&rr, &bd, 1.0, None) };
            }
            self.draw_text(
                rt,
                text,
                pal.ui_font,
                false,
                8.5,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                if hovered { pal.accent_cyan } else { pal.text },
                *rect,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }

        // Combo boxes
        let stroke = self.round_stroke();
        for (cid, value, rect) in &lay.combos {
            let is_open = sui.open_combo == Some(*cid);
            let hovered = sui.hover == SettingsHit::Combo(*cid);
            let rr = D2D1_ROUNDED_RECT {
                rect: *rect,
                radiusX: 4.0,
                radiusY: 4.0,
            };
            if let Some(bg) = solid(rt, pal.field_bg) {
                unsafe { rt.FillRoundedRectangle(&rr, &bg) };
            }
            let border_col = if is_open || hovered {
                pal.accent_cyan
            } else {
                pal.frame_line
            };
            if let Some(bd) = solid(rt, border_col) {
                unsafe { rt.DrawRoundedRectangle(&rr, &bd, 1.0, None) };
            }
            self.draw_text(
                rt,
                value,
                pal.ui_font,
                false,
                8.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                pal.text,
                D2D_RECT_F {
                    left: rect.left + 6.0,
                    top: rect.top,
                    right: rect.right - 15.0,
                    bottom: rect.bottom,
                },
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            // Crisp down chevron
            let cx = rect.right - 8.5;
            let cy = (rect.top + rect.bottom) * 0.5;
            if let Some(cbr) = solid(rt, if is_open || hovered { pal.accent_cyan } else { pal.muted }) {
                unsafe {
                    rt.DrawLine(
                        D2D_POINT_2F { x: cx - 3.0, y: cy - 1.5 },
                        D2D_POINT_2F { x: cx, y: cy + 1.8 },
                        &cbr,
                        1.2,
                        stroke.as_ref(),
                    );
                    rt.DrawLine(
                        D2D_POINT_2F { x: cx, y: cy + 1.8 },
                        D2D_POINT_2F { x: cx + 3.0, y: cy - 1.5 },
                        &cbr,
                        1.2,
                        stroke.as_ref(),
                    );
                }
            }
        }

        // Pill toggle switches
        for (tid, label, lr, pr, checked) in &lay.toggles {
            let hovered = sui.hover == SettingsHit::Toggle(*tid);
            let is_quota_toggle = matches!(
                tid,
                ToggleId::ShowCodex
                    | ToggleId::ShowDeepSeek
                    | ToggleId::ShowClaude
                    | ToggleId::ShowAntigravity
                    | ToggleId::ShowMiniMax
            );
            let (lbl_sz, lbl_col, lbl_align) = if is_quota_toggle {
                (
                    7.6,
                    if hovered {
                        pal.accent_cyan
                    } else if *checked {
                        pal.muted
                    } else {
                        pal.dim
                    },
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                )
            } else {
                (
                    8.5,
                    if hovered { pal.accent_cyan } else { pal.text },
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )
            };
            self.draw_text(
                rt,
                label,
                pal.ui_font,
                false,
                lbl_sz,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                lbl_col,
                *lr,
                lbl_align,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            let pill_rr = D2D1_ROUNDED_RECT {
                rect: *pr,
                radiusX: 7.0,
                radiusY: 7.0,
            };
            let track_col = if *checked { pal.accent_cyan } else { pal.screen_track };
            let border_col = if *checked || hovered {
                pal.accent_cyan
            } else {
                pal.frame_line
            };
            if let Some(bg) = solid(rt, track_col) {
                unsafe { rt.FillRoundedRectangle(&pill_rr, &bg) };
            }
            if let Some(bd) = solid(rt, border_col) {
                unsafe { rt.DrawRoundedRectangle(&pill_rr, &bd, 1.0, None) };
            }
            let thumb_cx = if *checked { pr.right - 7.0 } else { pr.left + 7.0 };
            let thumb_cy = (pr.top + pr.bottom) * 0.5;
            let thumb_col = if *checked { pal.primary_fg } else { pal.muted };
            self.draw_dot(rt, thumb_cx, thumb_cy, 4.3, thumb_col);
        }

        unsafe {
            rt.PopAxisAlignedClip();
        }

        // ── 2. Slim themed vertical scrollbar ──
        if let Some(track_br) = solid(rt, with_alpha(pal.screen_track, 0.55)) {
            let tr_rr = D2D1_ROUNDED_RECT {
                rect: lay.scroll_track,
                radiusX: 2.5,
                radiusY: 2.5,
            };
            unsafe { rt.FillRoundedRectangle(&tr_rr, &track_br) };
        }
        if let Some(th) = lay.scroll_thumb {
            let th_col = if sui.dragging_scroll {
                pal.accent_yellow
            } else if sui.hover == SettingsHit::ScrollThumb {
                pal.accent_pink
            } else {
                pal.scroll_thumb
            };
            if let Some(br) = solid(rt, th_col) {
                let th_rr = D2D1_ROUNDED_RECT {
                    rect: th,
                    radiusX: 2.5,
                    radiusY: 2.5,
                };
                unsafe { rt.FillRoundedRectangle(&th_rr, &br) };
            }
        }

        // ── 3. Fixed bottom footer bar + Save button ──
        if let Some(sep) = solid(rt, pal.screen_line) {
            unsafe {
                rt.DrawLine(
                    D2D_POINT_2F { x: lay.footer.left, y: lay.footer.top - 1.5 },
                    D2D_POINT_2F { x: lay.footer.right, y: lay.footer.top - 1.5 },
                    &sep,
                    1.0,
                    None,
                );
            }
        }
        for (bid, text, rect, is_primary) in &lay.buttons {
            if !*is_primary {
                continue;
            }
            let hovered = sui.hover == SettingsHit::Button(*bid);
            let rr = D2D1_ROUNDED_RECT {
                rect: *rect,
                radiusX: 5.0,
                radiusY: 5.0,
            };
            let bg_col = if hovered { pal.accent_cyan } else { pal.accent_pink };
            if let Some(bg) = solid(rt, bg_col) {
                unsafe { rt.FillRoundedRectangle(&rr, &bg) };
            }
            self.draw_text(
                rt,
                text,
                pal.ui_font,
                false,
                9.0,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                pal.primary_fg,
                *rect,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }
        if !sui.footer_status.0.is_empty() {
            self.draw_text(
                rt,
                &sui.footer_status.0,
                pal.ui_font,
                false,
                8.2,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                tone_color(pal, sui.footer_status.1),
                D2D_RECT_F {
                    left: lay.footer.left + 86.0,
                    top: lay.footer.top + 2.0,
                    right: lay.footer.right,
                    bottom: lay.footer.top + 28.0,
                },
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }

        // ── 4. Floating ComboBox dropdown overlay (always on top!) ──
        if let Some(pr) = lay.popup_rect {
            let pr_rr = D2D1_ROUNDED_RECT {
                rect: pr,
                radiusX: 5.0,
                radiusY: 5.0,
            };
            if let Some(bg) = solid(rt, pal.popup_bg) {
                unsafe { rt.FillRoundedRectangle(&pr_rr, &bg) };
            }
            if let Some(bd) = solid(rt, pal.accent_cyan) {
                unsafe { rt.DrawRoundedRectangle(&pr_rr, &bd, 1.0, None) };
            }
            for (cid, idx, text, ir) in &lay.popup_items {
                let is_sel = sui.combo_selected(*cid) == *idx;
                let is_hov = sui.hover == SettingsHit::PopupItem(*cid, *idx);
                if is_hov || is_sel {
                    let item_bg = if is_hov {
                        pal.hover_bg
                    } else {
                        with_alpha(pal.accent_cyan, if pal.is_light { 0.12 } else { 0.15 })
                    };
                    if let Some(br) = solid(rt, item_bg) {
                        let ir_rr = D2D1_ROUNDED_RECT {
                            rect: *ir,
                            radiusX: 3.0,
                            radiusY: 3.0,
                        };
                        unsafe { rt.FillRoundedRectangle(&ir_rr, &br) };
                    }
                }
                self.draw_text(
                    rt,
                    text,
                    pal.ui_font,
                    false,
                    8.5,
                    if is_sel {
                        DWRITE_FONT_WEIGHT_SEMI_BOLD
                    } else {
                        DWRITE_FONT_WEIGHT_NORMAL
                    },
                    DWRITE_FONT_STYLE_NORMAL,
                    if is_sel || is_hov { pal.accent_cyan } else { pal.text },
                    D2D_RECT_F {
                        left: ir.left + 6.0,
                        top: ir.top,
                        right: ir.right - 4.0,
                        bottom: ir.bottom,
                    },
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                );
            }
        }
    }

    fn draw_topbar(
        &self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        opts: RenderOptions,
        logo: Option<&ID2D1Bitmap>,
    ) {
        // 77 Logo
        if let Some(bmp) = logo {
            let dst = D2D_RECT_F {
                left: 7.0,
                top: 5.0,
                right: 27.0,
                bottom: 25.0,
            };
            unsafe {
                rt.DrawBitmap(
                    bmp,
                    Some(&dst),
                    1.0,
                    windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
        // Title "桌仪"
        self.draw_text(
            rt,
            "桌仪",
            pal.ui_font,
            false,
            9.0,
            DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            pal.text,
            D2D_RECT_F {
                left: 31.0,
                top: 0.0,
                right: 58.0,
                bottom: TOPBAR_H,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );

        // Tabs: 检测台 / 设置
        let mon_color = if !opts.active_tab_settings {
            pal.accent_pink
        } else if opts.hover == TopHover::TabMonitor {
            pal.accent_cyan
        } else {
            pal.muted
        };
        let set_color = if opts.active_tab_settings {
            pal.accent_pink
        } else if opts.hover == TopHover::TabSettings {
            pal.accent_cyan
        } else {
            pal.muted
        };
        self.draw_text(
            rt,
            "检测台",
            pal.ui_font,
            false,
            9.0,
            if !opts.active_tab_settings {
                DWRITE_FONT_WEIGHT_BOLD
            } else {
                DWRITE_FONT_WEIGHT_SEMI_BOLD
            },
            DWRITE_FONT_STYLE_NORMAL,
            mon_color,
            D2D_RECT_F {
                left: 60.0,
                top: 0.0,
                right: 98.0,
                bottom: TOPBAR_H,
            },
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        self.draw_text(
            rt,
            "设置",
            pal.ui_font,
            false,
            9.0,
            if opts.active_tab_settings {
                DWRITE_FONT_WEIGHT_BOLD
            } else {
                DWRITE_FONT_WEIGHT_SEMI_BOLD
            },
            DWRITE_FONT_STYLE_NORMAL,
            set_color,
            D2D_RECT_F {
                left: 100.0,
                top: 0.0,
                right: 132.0,
                bottom: TOPBAR_H,
            },
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );

        // Opacity slider (x=240..292, y=13.5..16.5)
        let sx = 240.0;
        let sw = 52.0;
        if let Some(grad) = make_hgrad(rt, sx, sx + sw, pal.slider_start, pal.slider_end) {
            let track = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: sx,
                    top: 13.5,
                    right: sx + sw,
                    bottom: 16.5,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            };
            unsafe { rt.FillRoundedRectangle(&track, &grad) };
        }
        let frac = ((opts.window_opacity - 0.35) / 0.65).clamp(0.0, 1.0);
        let tx = sx + frac * (sw - 5.0);
        if let Some(br) = solid(rt, pal.accent_cyan) {
            let thumb = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: tx,
                    top: 10.0,
                    right: tx + 5.0,
                    bottom: 20.0,
                },
                radiusX: 0.8,
                radiusY: 0.8,
            };
            unsafe { rt.FillRoundedRectangle(&thumb, &br) };
        }

        // Window control icons: Pin (299), Minimize (318), Close (337)
        let icons = [
            (TopHover::Pin, 299.0f32),
            (TopHover::Minimize, 318.0f32),
            (TopHover::Close, 337.0f32),
        ];
        for (kind, bx) in icons {
            let rect = D2D_RECT_F {
                left: bx,
                top: 6.0,
                right: bx + 18.0,
                bottom: 24.0,
            };
            if opts.hover == kind {
                if let Some(hbr) = solid(rt, pal.hover_bg) {
                    unsafe {
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect,
                                radiusX: 3.0,
                                radiusY: 3.0,
                            },
                            &hbr,
                        );
                    }
                }
            }
            let stroke_color = if kind == TopHover::Pin && opts.always_on_top {
                pal.accent_yellow
            } else if opts.hover == kind {
                pal.accent_cyan
            } else {
                pal.muted
            };
            if let Some(br) = solid(rt, stroke_color) {
                let style = self.round_stroke();
                unsafe {
                    match kind {
                        TopHover::Pin => {
                            // Crisp pushpin icon inside 18x18
                            let cx = bx + 9.0;
                            let cy = 15.0;
                            rt.DrawLine(
                                D2D_POINT_2F { x: cx - 3.0, y: cy - 4.5 },
                                D2D_POINT_2F { x: cx + 3.0, y: cy - 4.5 },
                                &br,
                                1.2,
                                style.as_ref(),
                            );
                            rt.DrawLine(
                                D2D_POINT_2F { x: cx - 2.0, y: cy - 4.5 },
                                D2D_POINT_2F { x: cx - 2.0, y: cy - 0.5 },
                                &br,
                                1.1,
                                style.as_ref(),
                            );
                            rt.DrawLine(
                                D2D_POINT_2F { x: cx + 2.0, y: cy - 4.5 },
                                D2D_POINT_2F { x: cx + 2.0, y: cy - 0.5 },
                                &br,
                                1.1,
                                style.as_ref(),
                            );
                            rt.DrawLine(
                                D2D_POINT_2F { x: cx - 4.0, y: cy + 1.5 },
                                D2D_POINT_2F { x: cx + 4.0, y: cy + 1.5 },
                                &br,
                                1.2,
                                style.as_ref(),
                            );
                            rt.DrawLine(
                                D2D_POINT_2F { x: cx - 2.0, y: cy - 0.5 },
                                D2D_POINT_2F { x: cx - 4.0, y: cy + 1.5 },
                                &br,
                                1.1,
                                style.as_ref(),
                            );
                            rt.DrawLine(
                                D2D_POINT_2F { x: cx + 2.0, y: cy - 0.5 },
                                D2D_POINT_2F { x: cx + 4.0, y: cy + 1.5 },
                                &br,
                                1.1,
                                style.as_ref(),
                            );
                            rt.DrawLine(
                                D2D_POINT_2F { x: cx, y: cy + 1.5 },
                                D2D_POINT_2F { x: cx, y: cy + 5.2 },
                                &br,
                                1.2,
                                style.as_ref(),
                            );
                        }
                        TopHover::Minimize => {
                            rt.DrawLine(
                                D2D_POINT_2F { x: bx + 4.5, y: 15.0 },
                                D2D_POINT_2F { x: bx + 13.5, y: 15.0 },
                                &br,
                                1.3,
                                style.as_ref(),
                            );
                        }
                        TopHover::Close => {
                            rt.DrawLine(
                                D2D_POINT_2F { x: bx + 5.0, y: 11.0 },
                                D2D_POINT_2F { x: bx + 13.0, y: 19.0 },
                                &br,
                                1.3,
                                style.as_ref(),
                            );
                            rt.DrawLine(
                                D2D_POINT_2F { x: bx + 13.0, y: 11.0 },
                                D2D_POINT_2F { x: bx + 5.0, y: 19.0 },
                                &br,
                                1.3,
                                style.as_ref(),
                            );
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn draw_hero_row(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        _h: f32,
        compact: bool,
    ) {
        let gap = 10.0;
        let col_w = (w - gap) / 2.0;
        let x2 = x + col_w + gap;

        let (label_sz, label_h, val_sz, val_h, pct_sz, bar_h, detail_sz) = if compact {
            (8.0, 12.0, 25.0, 30.0, 9.5, 4.0, 7.5)
        } else {
            (8.5, 13.0, 35.0, 40.0, 11.0, 5.0, 8.0)
        };

        // Labels (ample height so zero bottom clipping!)
        self.draw_text(
            rt,
            "CPU 占用",
            pal.ui_font,
            false,
            label_sz,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x,
                top: y,
                right: x + col_w,
                bottom: y + label_h,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        self.draw_text(
            rt,
            "内存占用",
            pal.ui_font,
            false,
            label_sz,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x2,
                top: y,
                right: x2 + col_w,
                bottom: y + label_h,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );

        let val_y = y + label_h + 1.0;
        self.draw_hero_metric(
            rt,
            &state.cpu_value,
            pal,
            x,
            val_y,
            col_w,
            val_h,
            val_sz,
            pct_sz,
        );
        self.draw_hero_metric(
            rt,
            &state.mem_value,
            pal,
            x2,
            val_y,
            col_w,
            val_h,
            val_sz,
            pct_sz,
        );

        let bar_y = val_y + val_h + 2.0;
        self.draw_segmented_bar(rt, x, bar_y, col_w, bar_h, state.cpu_percent, 28, pal.accent_cyan, pal.screen_track);
        self.draw_segmented_bar(rt, x2, bar_y, col_w, bar_h, state.mem_percent, 28, pal.accent_pink, pal.screen_track);

        let det_y = bar_y + bar_h + 2.0;
        self.draw_text(
            rt,
            &state.mem_detail,
            pal.ui_font,
            false,
            detail_sz,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x2,
                top: det_y,
                right: x2 + col_w,
                bottom: det_y + 13.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_hero_metric(
        &self,
        rt: &ID2D1RenderTarget,
        value: &str,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        val_sz: f32,
        pct_sz: f32,
    ) {
        let style = if pal.use_embedded_dseg {
            DWRITE_FONT_STYLE_ITALIC
        } else {
            DWRITE_FONT_STYLE_NORMAL
        };
        let measured_w = self.measure_text_width(value, pal.display_font, pal.use_embedded_dseg, val_sz, DWRITE_FONT_WEIGHT_BOLD, style);
        self.draw_text(
            rt,
            value,
            pal.display_font,
            pal.use_embedded_dseg,
            val_sz,
            DWRITE_FONT_WEIGHT_BOLD,
            style,
            pal.accent_cyan,
            D2D_RECT_F {
                left: x,
                top: y,
                right: x + w - 14.0,
                bottom: y + h,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );
        let pct_x = (x + measured_w + 5.0).min(x + w - 14.0);
        self.draw_text(
            rt,
            "%",
            pal.narrow_font,
            false,
            pct_sz,
            DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            pal.accent_yellow,
            D2D_RECT_F {
                left: pct_x,
                top: y,
                right: pct_x + 18.0,
                bottom: y + h - 3.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );
    }

    fn draw_chart_panel(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        if let Some(bg) = solid(rt, pal.panel_overlay) {
            unsafe {
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x,
                            top: y,
                            right: x + w,
                            bottom: y + h,
                        },
                        radiusX: 4.0,
                        radiusY: 4.0,
                    },
                    &bg,
                );
            }
        }

        let pad_x = 7.0;
        let pad_y = 4.0;
        self.draw_text(
            rt,
            "使用率历史",
            pal.ui_font,
            false,
            7.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x + pad_x,
                top: y + pad_y,
                right: x + 110.0,
                bottom: y + pad_y + 11.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );

        // Legend: ● CPU  ● 内存
        let leg_y = y + pad_y + 5.5;
        let rx = x + w - pad_x;
        self.draw_text(
            rt,
            "内存",
            pal.ui_font,
            false,
            6.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: rx - 20.0,
                top: y + pad_y,
                right: rx,
                bottom: y + pad_y + 11.0,
            },
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        let mem_line_color = if pal.is_light {
            pal.accent_pink
        } else {
            with_alpha(pal.accent_yellow, 0.85)
        };
        self.draw_dot(rt, rx - 24.0, leg_y, 2.0, mem_line_color);

        self.draw_text(
            rt,
            "CPU",
            pal.ui_font,
            false,
            6.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: rx - 52.0,
                top: y + pad_y,
                right: rx - 32.0,
                bottom: y + pad_y + 11.0,
            },
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        self.draw_dot(rt, rx - 56.0, leg_y, 2.0, pal.accent_cyan);

        let gx = x + pad_x;
        let gy = y + pad_y + 13.0;
        let gw = w - pad_x * 2.0;
        let gh = (h - pad_y * 2.0 - 15.0).max(10.0);

        self.draw_sparkline(rt, &state.mem_history, gx, gy, gw, gh, mem_line_color, false);
        self.draw_sparkline(rt, &state.cpu_history, gx, gy, gw, gh, pal.accent_cyan, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_sparkline(
        &self,
        rt: &ID2D1RenderTarget,
        values: &[f32],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: D2D1_COLOR_F,
        fill_under: bool,
    ) {
        if values.len() < 2 || w <= 2.0 || h <= 2.0 {
            return;
        }
        let step = w / (values.len() - 1) as f32;
        let pt = |i: usize| -> D2D_POINT_2F {
            let v = values[i].clamp(0.0, 100.0) / 100.0;
            D2D_POINT_2F {
                x: x + i as f32 * step,
                y: y + h - v * (h - 2.0) - 1.0,
            }
        };

        unsafe {
            if fill_under {
                if let Ok(geo) = self.d2d.CreatePathGeometry() {
                    if let Ok(sink) = geo.Open() {
                        let p0 = pt(0);
                        sink.BeginFigure(
                            D2D_POINT_2F { x: p0.x, y: y + h },
                            D2D1_FIGURE_BEGIN_FILLED,
                        );
                        sink.AddLine(p0);
                        for i in 1..values.len() {
                            sink.AddLine(pt(i));
                        }
                        let last = pt(values.len() - 1);
                        sink.AddLine(D2D_POINT_2F { x: last.x, y: y + h });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = sink.Close();
                        if let Some(grad) = make_vgrad(
                            rt,
                            y,
                            y + h,
                            with_alpha(color, 0.24),
                            with_alpha(color, 0.0),
                        ) {
                            rt.FillGeometry(&geo, &grad, None);
                        }
                    }
                }
            }

            if let Ok(geo) = self.d2d.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(0), D2D1_FIGURE_BEGIN_HOLLOW);
                    for i in 1..values.len() {
                        sink.AddLine(pt(i));
                    }
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    if let Some(br) = solid(rt, color) {
                        let style = self.round_stroke();
                        rt.DrawGeometry(&geo, &br, 1.35, style.as_ref());
                    }
                }
            }
            let last = pt(values.len() - 1);
            self.draw_dot(rt, last.x, last.y, 1.8, color);
        }
    }

    fn draw_specs_row(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        // 4 columns proportional to 0.92 : 1.08 : 1.20 : 1.22 (sum 4.42)
        let unit = w / 4.42;
        let x0 = x;
        let x1 = x0 + unit * 0.92;
        let x2 = x1 + unit * 1.08;
        let x3 = x2 + unit * 1.20;
        let w3 = w - (x3 - x);

        let dstyle = if pal.use_embedded_dseg {
            DWRITE_FONT_STYLE_ITALIC
        } else {
            DWRITE_FONT_STYLE_NORMAL
        };

        // Col 0: 温度
        self.draw_text(
            rt,
            "温度",
            pal.ui_font,
            false,
            7.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x0,
                top: y,
                right: x1 - 4.0,
                bottom: y + 11.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        let tw = self.measure_text_width(&state.cpu_temp, pal.display_font, pal.use_embedded_dseg, 12.0, DWRITE_FONT_WEIGHT_BOLD, dstyle);
        self.draw_text(
            rt,
            &state.cpu_temp,
            pal.display_font,
            pal.use_embedded_dseg,
            12.0,
            DWRITE_FONT_WEIGHT_BOLD,
            dstyle,
            tone_color(pal, state.temp_tone),
            D2D_RECT_F {
                left: x0,
                top: y + 12.0,
                right: x1 - 12.0,
                bottom: y + 29.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );
        self.draw_text(
            rt,
            "°C",
            pal.narrow_font,
            false,
            7.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x0 + tw + 2.5,
                top: y + 12.0,
                right: x1,
                bottom: y + 28.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );

        // Col 1: 核显
        self.draw_text(
            rt,
            "核显",
            pal.ui_font,
            false,
            7.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x1,
                top: y,
                right: x2 - 4.0,
                bottom: y + 11.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        let iw = self.measure_text_width(&state.igpu_usage, pal.display_font, pal.use_embedded_dseg, 11.0, DWRITE_FONT_WEIGHT_BOLD, dstyle);
        self.draw_text(
            rt,
            &state.igpu_usage,
            pal.display_font,
            pal.use_embedded_dseg,
            11.0,
            DWRITE_FONT_WEIGHT_BOLD,
            dstyle,
            pal.accent_cyan,
            D2D_RECT_F {
                left: x1,
                top: y + 12.0,
                right: x2 - 20.0,
                bottom: y + 29.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );
        self.draw_text(
            rt,
            "%",
            pal.narrow_font,
            false,
            7.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.accent_yellow,
            D2D_RECT_F {
                left: x1 + iw + 1.5,
                top: y + 12.0,
                right: x2,
                bottom: y + 28.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );
        self.draw_text(
            rt,
            "/ —",
            pal.ui_font,
            false,
            7.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.dim,
            D2D_RECT_F {
                left: x1 + iw + 10.0,
                top: y + 12.0,
                right: x2,
                bottom: y + 28.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );

        // Col 2: 独显
        self.draw_text(
            rt,
            "独显",
            pal.ui_font,
            false,
            7.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x2,
                top: y,
                right: x3 - 4.0,
                bottom: y + 11.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        let dw1 = self.measure_text_width(&state.dgpu_usage, pal.display_font, pal.use_embedded_dseg, 11.0, DWRITE_FONT_WEIGHT_BOLD, dstyle);
        self.draw_text(
            rt,
            &state.dgpu_usage,
            pal.display_font,
            pal.use_embedded_dseg,
            11.0,
            DWRITE_FONT_WEIGHT_BOLD,
            dstyle,
            pal.accent_cyan,
            D2D_RECT_F {
                left: x2,
                top: y + 12.0,
                right: x3,
                bottom: y + 29.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );
        let mut cx = x2 + dw1 + 1.5;
        self.draw_text(
            rt,
            "%",
            pal.narrow_font,
            false,
            7.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.accent_yellow,
            D2D_RECT_F {
                left: cx,
                top: y + 12.0,
                right: cx + 10.0,
                bottom: y + 28.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );
        cx += 8.0;
        self.draw_text(
            rt,
            "/",
            pal.ui_font,
            false,
            7.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.dim,
            D2D_RECT_F {
                left: cx,
                top: y + 12.0,
                right: cx + 7.0,
                bottom: y + 28.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );
        cx += 5.5;
        let dw2 = self.measure_text_width(&state.dgpu_temp, pal.display_font, pal.use_embedded_dseg, 11.0, DWRITE_FONT_WEIGHT_BOLD, dstyle);
        self.draw_text(
            rt,
            &state.dgpu_temp,
            pal.display_font,
            pal.use_embedded_dseg,
            11.0,
            DWRITE_FONT_WEIGHT_BOLD,
            dstyle,
            pal.accent_cyan,
            D2D_RECT_F {
                left: cx,
                top: y + 12.0,
                right: x3,
                bottom: y + 29.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );
        self.draw_text(
            rt,
            "℃",
            pal.narrow_font,
            false,
            7.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: cx + dw2 + 1.5,
                top: y + 12.0,
                right: x3 + 8.0,
                bottom: y + 28.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );

        // Col 3: 网络 (right aligned)
        self.draw_text(
            rt,
            "网络",
            pal.ui_font,
            false,
            7.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x3,
                top: y,
                right: x3 + w3,
                bottom: y + 11.0,
            },
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        let up_w = self.measure_text_width(&state.net_up, pal.mono_font, false, 7.2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL);
        let dn_w = self.measure_text_width(&state.net_down, pal.mono_font, false, 7.2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL);
        self.draw_text(
            rt,
            "↑",
            pal.ui_font,
            false,
            7.2,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.accent_cyan,
            D2D_RECT_F {
                left: x3 + w3 - up_w - 10.0,
                top: y + 11.0,
                right: x3 + w3 - up_w - 2.0,
                bottom: y + 23.0,
            },
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        self.draw_text(
            rt,
            &state.net_up,
            pal.mono_font,
            false,
            7.2,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x3 - 10.0,
                top: y + 11.0,
                right: x3 + w3,
                bottom: y + 23.0,
            },
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        self.draw_text(
            rt,
            "↓",
            pal.ui_font,
            false,
            7.2,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.accent_pink,
            D2D_RECT_F {
                left: x3 + w3 - dn_w - 10.0,
                top: y + 23.0,
                right: x3 + w3 - dn_w - 2.0,
                bottom: y + h,
            },
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        self.draw_text(
            rt,
            &state.net_down,
            pal.mono_font,
            false,
            7.2,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x3 - 10.0,
                top: y + 23.0,
                right: x3 + w3,
                bottom: y + h,
            },
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_quota_panel(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        expanded: bool,
        quota_mask: u8,
    ) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: 5.0,
            radiusY: 5.0,
        };
        if let Some(bg) = solid(rt, pal.panel_overlay) {
            unsafe { rt.FillRoundedRectangle(&rr, &bg) };
        }
        if let Some(line) = solid(rt, pal.screen_line) {
            unsafe { rt.DrawRoundedRectangle(&rr, &line, 1.0, None) };
        }

        let pad_x = 7.0;
        let pad_y = 5.0;
        let ix = x + pad_x;
        let iy = y + pad_y;
        let iw = w - pad_x * 2.0;
        let ih = h - pad_y * 2.0;

        let plan = plan_quota_rows(quota_mask);
        if plan.row2_len == 0 {
            // Single-row mode (1, 2, or 3 non-Antigravity providers) -> full panel height!
            self.draw_quota_row(rt, state, pal, plan.row1_slice(), ix, iy, iw, ih, expanded);
        } else {
            // Two-row mode (3 with Antigravity, 4, or 5 providers)
            let top_h = (ih * 0.51).round();
            let div_y = iy + top_h;
            let bot_y = div_y + 4.0;
            let bot_h = (iy + ih) - bot_y;

            if let Some(line) = solid(rt, pal.screen_line) {
                unsafe {
                    rt.DrawLine(
                        D2D_POINT_2F { x: ix, y: div_y },
                        D2D_POINT_2F { x: ix + iw, y: div_y },
                        &line,
                        1.0,
                        None,
                    );
                }
            }
            self.draw_quota_row(rt, state, pal, plan.row1_slice(), ix, iy, iw, top_h - 4.0, expanded);
            self.draw_quota_row(rt, state, pal, plan.row2_slice(), ix, bot_y, iw, bot_h, expanded);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_quota_row(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        pal: &ThemePalette,
        items: &[Option<QuotaProvider>],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        expanded: bool,
    ) {
        let mut provs = [QuotaProvider::Codex; 3];
        let mut count = 0usize;
        for p in items.iter().flatten() {
            provs[count] = *p;
            count += 1;
        }
        if count == 0 {
            return;
        }
        if count == 1 {
            self.draw_provider_card(rt, state, pal, provs[0], x, y, w, h, expanded);
            return;
        }

        // Exact tuned fractions for the classic 2-card and 3-card rows; weighted otherwise.
        let mut fracs = [0.0f32; 3];
        if count == 2 && provs[0] == QuotaProvider::Codex && provs[1] == QuotaProvider::Antigravity {
            fracs[0] = 0.485;
            fracs[1] = 0.515;
        } else if count == 3
            && provs[0] == QuotaProvider::Claude
            && provs[1] == QuotaProvider::DeepSeek
            && provs[2] == QuotaProvider::MiniMax
        {
            fracs[0] = 0.325;
            fracs[1] = 0.325;
            fracs[2] = 0.350;
        } else {
            let mut sum = 0.0f32;
            for i in 0..count {
                sum += provider_weight(provs[i]);
            }
            for i in 0..count {
                fracs[i] = provider_weight(provs[i]) / sum;
            }
        }

        let pad = 5.0f32;
        let line_br = solid(rt, pal.screen_line);
        let mut cur_x = x;
        for i in 0..count {
            let slot_w = if i + 1 == count {
                (x + w) - cur_x
            } else {
                (w * fracs[i]).round()
            };
            let card_x = if i == 0 { cur_x } else { cur_x + pad };
            let card_r = if i + 1 == count {
                x + w
            } else {
                cur_x + slot_w - pad
            };
            let card_w = (card_r - card_x).max(40.0);
            self.draw_provider_card(rt, state, pal, provs[i], card_x, y, card_w, h, expanded);

            if i + 1 < count {
                let div_x = cur_x + slot_w;
                if let Some(line) = &line_br {
                    unsafe {
                        rt.DrawLine(
                            D2D_POINT_2F { x: div_x, y },
                            D2D_POINT_2F { x: div_x, y: y + h },
                            line,
                            1.0,
                            None,
                        );
                    }
                }
            }
            cur_x += slot_w;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_provider_card(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        pal: &ThemePalette,
        provider: QuotaProvider,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        expanded: bool,
    ) {
        match provider {
            QuotaProvider::Codex => self.draw_codex_card(rt, state, pal, x, y, w, h, expanded),
            QuotaProvider::Antigravity => self.draw_antigravity_card(rt, state, pal, x, y, w, h, expanded),
            QuotaProvider::Claude => self.draw_claude_card(rt, state, pal, x, y, w, h, expanded),
            QuotaProvider::DeepSeek => self.draw_deepseek_card(rt, state, pal, x, y, w, h, expanded),
            QuotaProvider::MiniMax => self.draw_minimax_card(rt, state, pal, x, y, w, h, expanded),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_card_header(
        &self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        title: &str,
        plan: &str,
        status: &str,
        tone: Tone,
    ) {
        self.draw_text(
            rt,
            title,
            pal.mono_font,
            false,
            7.0,
            DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            pal.text,
            D2D_RECT_F {
                left: x,
                top: y,
                right: x + w * 0.68,
                bottom: y + 11.0,
            },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        if !plan.is_empty() {
            let tw = self.measure_text_width(title, pal.mono_font, false, 7.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL);
            self.draw_text(
                rt,
                plan,
                pal.mono_font,
                false,
                5.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                pal.accent_yellow,
                D2D_RECT_F {
                    left: x + tw + 3.0,
                    top: y + 0.5,
                    right: x + w * 0.72,
                    bottom: y + 11.0,
                },
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }
        let sc = tone_color(pal, tone);
        let sw = self.measure_text_width(status, pal.ui_font, false, 5.8, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL);
        self.draw_text(
            rt,
            status,
            pal.ui_font,
            false,
            5.8,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            sc,
            D2D_RECT_F {
                left: x + w - sw - 6.0,
                top: y,
                right: x + w,
                bottom: y + 11.0,
            },
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        self.draw_dot(rt, x + w - sw - 5.0, y + 5.5, 2.0, sc);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_codex_card(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        expanded: bool,
    ) {
        self.draw_card_header(rt, pal, x, y, w, "CODEX", "", &state.codex.status_text, state.codex.status_tone);
        let dstyle = if pal.use_embedded_dseg { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
        let tall = h >= 95.0;
        let wide = w >= 240.0;
        let gap = if wide { 16.0 } else if w >= 150.0 { 6.0 } else { 4.0 };
        let cw = (w - gap) / 2.0;

        let base_val_sz: f32 = if tall && wide {
            if expanded { 28.0 } else { 25.0 }
        } else if tall {
            if expanded { 21.0 } else { 19.0 }
        } else if wide {
            if expanded { 19.5 } else { 17.5 }
        } else if expanded {
            17.5
        } else {
            15.0
        };
        // Clamp font size to column width so "100%" never clips horizontally even in 3-col mode.
        let val_sz = base_val_sz.min((cw / 3.65).max(11.5));
        let lbl_sz = if tall { 7.5 } else if expanded { 6.8 } else { 6.0 };
        let lbl_h = if tall { 12.0 } else { 9.0 };
        let vh = (val_sz * 1.32).max(18.0);
        let bar_h = if tall && wide { 5.0 } else if tall { 4.0 } else { 3.0 };
        let reset_sz = if tall { 6.6 } else { 5.5 };
        let reset_h = if tall { 13.0 } else { 10.0 };
        let segs = if cw >= 115.0 { 22 } else if cw >= 68.0 { 16 } else { 12 };

        let content_h = lbl_h + vh + 2.0 + bar_h + 3.0 + reset_h;
        let cy = y + 12.0;
        let ch = (h - 12.0).max(content_h);
        let sy = cy + ((ch - content_h) * 0.5).max(0.0);

        let cols = [
            (x, "5H", &state.codex.p5_text, state.codex.p5_val, state.codex.p5_tone, &state.codex.p5_reset),
            (x + cw + gap, "7D", &state.codex.p7_text, state.codex.p7_val, state.codex.p7_tone, &state.codex.p7_reset),
        ];

        for (cx, lbl, pct, val, tone, reset) in cols {
            self.draw_text(
                rt,
                lbl,
                pal.ui_font,
                false,
                lbl_sz,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                pal.muted,
                D2D_RECT_F { left: cx, top: sy, right: cx + cw, bottom: sy + lbl_h },
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            self.draw_text(
                rt,
                pct,
                pal.display_font,
                pal.use_embedded_dseg,
                val_sz,
                DWRITE_FONT_WEIGHT_BOLD,
                dstyle,
                tone_color(pal, tone),
                D2D_RECT_F { left: cx - 2.0, top: sy + lbl_h, right: cx + cw + 2.0, bottom: sy + lbl_h + vh },
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            let bar_y = sy + lbl_h + vh + 2.0;
            self.draw_segmented_bar(
                rt,
                cx + 1.0,
                bar_y,
                cw - 2.0,
                bar_h,
                val,
                segs,
                tone_color(pal, tone),
                pal.screen_track,
            );
            let rtxt = format!("↻ {reset}");
            self.draw_text(
                rt,
                &rtxt,
                pal.ui_font,
                false,
                reset_sz,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                pal.dim,
                D2D_RECT_F { left: cx - 2.0, top: bar_y + bar_h + 3.0, right: cx + cw + 2.0, bottom: bar_y + bar_h + 3.0 + reset_h },
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_antigravity_card(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        expanded: bool,
    ) {
        self.draw_card_header(
            rt,
            pal,
            x,
            y,
            w,
            "ANTIGRAVITY",
            &state.antigravity.plan_text,
            &state.antigravity.status_text,
            state.antigravity.status_tone,
        );
        let dstyle = if pal.use_embedded_dseg { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
        let tall = h >= 95.0;
        let wide = w >= 240.0;

        let lbl_w = if wide { 58.0 } else if w >= 190.0 { 44.0 } else { 36.0 };
        let rem_w = (w - lbl_w).max(80.0);
        let c5_x = x + lbl_w;
        let cw = rem_w / 2.0;
        let c7_x = c5_x + cw;

        let base_val_sz: f32 = if tall && wide {
            if expanded { 21.5 } else { 19.5 }
        } else if tall {
            if expanded { 16.5 } else { 15.0 }
        } else if expanded {
            14.0
        } else {
            12.0
        };
        let val_sz = base_val_sz.min(((cw - 14.0) / 3.45).max(11.0));
        let tag_sz = if tall && wide { 7.0 } else if tall { 6.0 } else { 5.2 };
        let tag_w = if tall && wide { 18.0 } else if tall { 15.0 } else { 13.0 };
        let name_sz = if tall && wide { 8.5 } else if tall { 7.2 } else { 6.2 };
        let reset_sz = if tall && wide { 7.0 } else if tall { 6.0 } else { 5.2 };

        let avail_h = (h - 13.0).max(40.0);
        let max_row_h = if tall { 48.0 } else { 36.0 };
        let row_h = (avail_h / 2.0).clamp(20.0, max_row_h);
        let total_rows_h = row_h * 2.0;
        let body_y = y + 13.0 + ((avail_h - total_rows_h) * 0.5).max(0.0);
        let val_h = (val_sz * 1.25).min(row_h - 8.0).max(14.5);

        for (idx, g) in state.antigravity.groups.iter().take(2).enumerate() {
            let ry = body_y + idx as f32 * row_h;
            self.draw_text(
                rt,
                &g.name,
                pal.mono_font,
                false,
                name_sz,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                pal.muted,
                D2D_RECT_F { left: x, top: ry, right: x + lbl_w, bottom: ry + row_h - 3.0 },
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );

            for (cx, tag, pct, tone, reset) in [
                (c5_x, "5H", &g.p5_text, g.p5_tone, &g.p5_reset),
                (c7_x, "7D", &g.p7_text, g.p7_tone, &g.p7_reset),
            ] {
                self.draw_text(
                    rt,
                    tag,
                    pal.ui_font,
                    false,
                    tag_sz,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    pal.dim,
                    D2D_RECT_F { left: cx, top: ry + 1.0, right: cx + tag_w, bottom: ry + val_h },
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                );
                self.draw_text(
                    rt,
                    pct,
                    pal.display_font,
                    pal.use_embedded_dseg,
                    val_sz,
                    DWRITE_FONT_WEIGHT_BOLD,
                    dstyle,
                    tone_color(pal, tone),
                    D2D_RECT_F { left: cx + tag_w - 1.0, top: ry, right: cx + cw, bottom: ry + val_h },
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                );
                self.draw_text(
                    rt,
                    reset,
                    pal.ui_font,
                    false,
                    reset_sz,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    pal.dim,
                    D2D_RECT_F { left: cx + 6.0, top: ry + val_h - 1.0, right: cx + cw, bottom: ry + row_h },
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_claude_card(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        expanded: bool,
    ) {
        self.draw_card_header(rt, pal, x, y, w, "CLAUDE", "", &state.claude.status_text, state.claude.status_tone);
        let (bal_y, bal_h, val_sz, sym_sz, today_y, today_h, today_sz) =
            balance_row_metrics(y, h, w, expanded);
        self.draw_centered_amount(
            rt,
            pal,
            x,
            bal_y,
            w,
            bal_h,
            &state.claude.symbol,
            &state.claude.balance_text,
            val_sz,
            sym_sz,
            state.claude.has_data,
        );
        self.draw_text(
            rt,
            &state.claude.today_text,
            pal.ui_font,
            false,
            today_sz,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            pal.muted,
            D2D_RECT_F {
                left: x,
                top: today_y,
                right: x + w,
                bottom: today_y + today_h,
            },
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_deepseek_card(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        expanded: bool,
    ) {
        self.draw_card_header(rt, pal, x, y, w, "DEEPSEEK", "", &state.deepseek.status_text, state.deepseek.status_tone);
        // Exact same balance row metrics as CLAUDE so amounts share identical Y, height, and font size!
        let (bal_y, bal_h, val_sz, sym_sz, _, _, _) = balance_row_metrics(y, h, w, expanded);
        self.draw_centered_amount(
            rt,
            pal,
            x,
            bal_y,
            w,
            bal_h,
            &state.deepseek.symbol,
            &state.deepseek.balance_text,
            val_sz,
            sym_sz,
            state.deepseek.has_data,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_centered_amount(
        &self,
        rt: &ID2D1RenderTarget,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        symbol: &str,
        value: &str,
        val_sz: f32,
        sym_sz: f32,
        has_data: bool,
    ) {
        if !has_data {
            self.draw_text(
                rt,
                "—",
                pal.mono_font,
                false,
                14.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                pal.dim,
                D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            return;
        }
        let dstyle = if pal.use_embedded_dseg { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
        let sw = if symbol.is_empty() {
            0.0
        } else {
            self.measure_text_width(symbol, pal.narrow_font, false, sym_sz, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL) + 2.5
        };
        let vw = self.measure_text_width(value, pal.display_font, pal.use_embedded_dseg, val_sz, DWRITE_FONT_WEIGHT_BOLD, dstyle);
        let total_w = (sw + vw).min(w);
        let start_x = x + ((w - total_w) * 0.5).max(0.0);

        if !symbol.is_empty() {
            self.draw_text(
                rt,
                symbol,
                pal.narrow_font,
                false,
                sym_sz,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                pal.muted,
                D2D_RECT_F { left: start_x, top: y, right: start_x + sw, bottom: y + h - 3.0 },
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_FAR,
            );
        }
        self.draw_text(
            rt,
            value,
            pal.display_font,
            pal.use_embedded_dseg,
            val_sz,
            DWRITE_FONT_WEIGHT_BOLD,
            dstyle,
            pal.accent_yellow,
            D2D_RECT_F { left: start_x + sw, top: y, right: x + w, bottom: y + h },
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_FAR,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_minimax_card(
        &self,
        rt: &ID2D1RenderTarget,
        state: &DashboardState,
        pal: &ThemePalette,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        expanded: bool,
    ) {
        self.draw_card_header(rt, pal, x, y, w, "MINIMAX", "", &state.minimax.status_text, state.minimax.status_tone);
        let dstyle = if pal.use_embedded_dseg { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
        let tall = h >= 95.0;
        let wide = w >= 240.0;
        let cw = w / 2.0;

        let base_val_sz: f32 = if tall && wide {
            if expanded { 27.0 } else { 24.0 }
        } else if tall {
            if expanded { 20.0 } else { 18.0 }
        } else if wide || w >= 145.0 {
            if expanded { 17.5 } else { 15.5 }
        } else if expanded {
            14.5
        } else {
            13.0
        };
        let val_sz = base_val_sz.min((cw / 3.65).max(11.0));
        let lbl_sz = if tall { 7.4 } else { 5.8 };
        let lbl_h = if tall { 12.0 } else { 9.0 };
        let vh = (val_sz * 1.32).max(16.5);
        let reset_sz = if tall { 6.6 } else { 5.2 };
        let reset_h = if tall { 13.0 } else { 11.0 };

        let block_h = lbl_h + vh + reset_h;
        let cy = y + 13.0;
        let ch = (h - 13.0).max(block_h);
        let sy = cy + ((ch - block_h) * 0.5).max(0.0);

        for (cx, lbl, pct, tone, reset) in [
            (x, "5H", &state.minimax.p5_text, state.minimax.p5_tone, &state.minimax.p5_reset),
            (x + cw, "7D", &state.minimax.p7_text, state.minimax.p7_tone, &state.minimax.p7_reset),
        ] {
            self.draw_text(
                rt,
                lbl,
                pal.ui_font,
                false,
                lbl_sz,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                pal.muted,
                D2D_RECT_F { left: cx, top: sy, right: cx + cw, bottom: sy + lbl_h },
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            self.draw_text(
                rt,
                pct,
                pal.display_font,
                pal.use_embedded_dseg,
                val_sz,
                DWRITE_FONT_WEIGHT_BOLD,
                dstyle,
                tone_color(pal, tone),
                D2D_RECT_F { left: cx - 1.0, top: sy + lbl_h, right: cx + cw + 1.0, bottom: sy + lbl_h + vh },
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            self.draw_text(
                rt,
                reset,
                pal.ui_font,
                false,
                reset_sz,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                pal.dim,
                D2D_RECT_F { left: cx - 1.0, top: sy + lbl_h + vh, right: cx + cw + 1.0, bottom: sy + lbl_h + vh + reset_h },
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_segmented_bar(
        &self,
        rt: &ID2D1RenderTarget,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        percent: f32,
        segments: usize,
        fill: D2D1_COLOR_F,
        track: D2D1_COLOR_F,
    ) {
        if segments == 0 || w <= 2.0 {
            return;
        }
        let gap = 1.6f32;
        let seg_w = ((w - gap * (segments - 1) as f32) / segments as f32).max(1.2);
        let lit = ((percent.clamp(0.0, 100.0) / 100.0) * segments as f32).round() as usize;
        let fill_br = solid(rt, fill);
        let track_br = solid(rt, track);
        let r = (h * 0.28).min(1.5);
        for i in 0..segments {
            let sx = x + i as f32 * (seg_w + gap);
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: sx,
                    top: y,
                    right: (sx + seg_w).min(x + w),
                    bottom: y + h,
                },
                radiusX: r,
                radiusY: r,
            };
            if i < lit {
                if let Some(br) = &fill_br {
                    unsafe { rt.FillRoundedRectangle(&rr, br) };
                }
            } else if let Some(br) = &track_br {
                unsafe { rt.FillRoundedRectangle(&rr, br) };
            }
        }
    }

    fn draw_dot(&self, rt: &ID2D1RenderTarget, cx: f32, cy: f32, r: f32, color: D2D1_COLOR_F) {
        if let Some(br) = solid(rt, color) {
            unsafe {
                rt.FillEllipse(
                    &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: r,
                        radiusY: r,
                    },
                    &br,
                );
            }
        }
    }

    fn round_stroke(&self) -> Option<windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle> {
        let props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            ..Default::default()
        };
        unsafe { ID2D1Factory::CreateStrokeStyle(&self.d2d, &props, None).ok() }
    }

    fn make_text_format(
        &self,
        font_family: &str,
        use_dseg: bool,
        size_pt: f32,
        weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
        style: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STYLE,
        h_align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
        v_align: windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT,
    ) -> Option<IDWriteTextFormat> {
        let fam_w: Vec<u16> = font_family.encode_utf16().chain(std::iter::once(0)).collect();
        let loc_w: Vec<u16> = "zh-CN\0".encode_utf16().collect();
        // WPF FontSize is in DIPs (96/inch); DirectWrite CreateTextFormat also takes DIPs!
        let coll: Option<&IDWriteFontCollection> = if use_dseg {
            self.dseg_collection.as_ref()
        } else {
            None
        };
        unsafe {
            let fmt = self
                .dwrite
                .CreateTextFormat(
                    PCWSTR(fam_w.as_ptr()),
                    coll,
                    weight,
                    style,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size_pt,
                    PCWSTR(loc_w.as_ptr()),
                )
                .ok()?;
            let _ = fmt.SetTextAlignment(h_align);
            let _ = fmt.SetParagraphAlignment(v_align);
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let _ = fmt.SetTrimming(&trim, None);
            Some(fmt)
        }
    }

    fn measure_text_width(
        &self,
        text: &str,
        font_family: &str,
        use_dseg: bool,
        size_pt: f32,
        weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
        style: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STYLE,
    ) -> f32 {
        let Some(fmt) = self.make_text_format(
            font_family,
            use_dseg,
            size_pt,
            weight,
            style,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
        ) else {
            return text.len() as f32 * size_pt * 0.6;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            if let Ok(layout) = self.dwrite.CreateTextLayout(&wide, &fmt, 1000.0, 200.0) {
                let mut metrics = Default::default();
                if layout.GetMetrics(&mut metrics).is_ok() {
                    return metrics.widthIncludingTrailingWhitespace;
                }
            }
        }
        text.len() as f32 * size_pt * 0.6
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &self,
        rt: &ID2D1RenderTarget,
        text: &str,
        font_family: &str,
        use_dseg: bool,
        size_pt: f32,
        weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
        style: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STYLE,
        color: D2D1_COLOR_F,
        rect: D2D_RECT_F,
        h_align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
        v_align: windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT,
    ) {
        let Some(fmt) = self.make_text_format(font_family, use_dseg, size_pt, weight, style, h_align, v_align) else {
            return;
        };
        let Some(br) = solid(rt, color) else { return };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            rt.DrawText(
                &wide,
                &fmt,
                &rect,
                &br,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

/// Shared vertical & font metrics for CLAUDE and DEEPSEEK so both stay pixel-aligned
/// across 1-card hero, 2-card tall, 3-card tall, 2x2, and 5-card layouts.
fn balance_row_metrics(card_y: f32, card_h: f32, card_w: f32, expanded: bool) -> (f32, f32, f32, f32, f32, f32, f32) {
    let header_h = 12.0;
    let body_h = (card_h - header_h).max(32.0);
    let tall = card_h >= 95.0;
    let wide = card_w >= 240.0;

    let (base_val, base_sym, today_sz, today_h): (f32, f32, f32, f32) = if tall && wide {
        (if expanded { 34.0 } else { 30.0 }, 13.0, 9.0, 16.0)
    } else if tall {
        (if expanded { 26.0 } else { 23.0 }, 9.8, 7.6, 14.0)
    } else if card_w >= 145.0 {
        (if expanded { 24.0 } else { 22.0 }, 9.0, if expanded { 7.2 } else { 6.6 }, 13.0)
    } else {
        (
            if expanded { 21.5 } else { 19.5 },
            if expanded { 8.5 } else { 8.0 },
            if expanded { 6.8 } else { 6.2 },
            if expanded { 14.0 } else { 12.0 },
        )
    };

    // Clamp to card width so 6-char amounts like "142.80" never clip in narrow 3-col cards.
    let val_sz = base_val.min((card_w / 4.6).max(15.0));
    let sym_sz = base_sym.min(val_sz * 0.42);
    let bal_h = (val_sz * 1.24).clamp(22.0, (body_h - today_h - 2.0).max(22.0));
    let group_h = bal_h + 2.0 + today_h;
    let bal_y = card_y + header_h + ((body_h - group_h) * 0.5).max(1.0);
    let today_y = bal_y + bal_h + 2.0;
    (bal_y, bal_h, val_sz, sym_sz, today_y, today_h, today_sz)
}

fn tone_color(pal: &ThemePalette, tone: Tone) -> D2D1_COLOR_F {
    match tone {
        Tone::Muted => pal.muted,
        Tone::Normal => pal.lime,
        Tone::Warn => pal.amber,
        Tone::Alert => pal.orange,
    }
}

fn solid(rt: &ID2D1RenderTarget, color: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(&color, None).ok() }
}

fn make_vgrad(
    rt: &ID2D1RenderTarget,
    y0: f32,
    y1: f32,
    c0: D2D1_COLOR_F,
    c1: D2D1_COLOR_F,
) -> Option<windows::Win32::Graphics::Direct2D::ID2D1LinearGradientBrush> {
    let stops = [
        D2D1_GRADIENT_STOP { position: 0.0, color: c0 },
        D2D1_GRADIENT_STOP { position: 1.0, color: c1 },
    ];
    unsafe {
        let coll = rt
            .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            .ok()?;
        rt.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: 0.0, y: y0 },
                endPoint: D2D_POINT_2F { x: 0.0, y: y1 },
            },
            None,
            &coll,
        )
        .ok()
    }
}

fn make_hgrad(
    rt: &ID2D1RenderTarget,
    x0: f32,
    x1: f32,
    c0: D2D1_COLOR_F,
    c1: D2D1_COLOR_F,
) -> Option<windows::Win32::Graphics::Direct2D::ID2D1LinearGradientBrush> {
    let stops = [
        D2D1_GRADIENT_STOP { position: 0.0, color: c0 },
        D2D1_GRADIENT_STOP { position: 1.0, color: c1 },
    ];
    unsafe {
        let coll = rt
            .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            .ok()?;
        rt.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: x0, y: 0.0 },
                endPoint: D2D_POINT_2F { x: x1, y: 0.0 },
            },
            None,
            &coll,
        )
        .ok()
    }
}

fn build_dseg_collection(
    dwrite: &IDWriteFactory5,
    loader: &IDWriteInMemoryFontFileLoader,
) -> Option<IDWriteFontCollection> {
    unsafe {
        let font_file = loader
            .CreateInMemoryFontFileReference(
                dwrite,
                DSEG7_BYTES.as_ptr() as *const _,
                DSEG7_BYTES.len() as u32,
                None,
            )
            .ok()?;
        let builder = dwrite.CreateFontSetBuilder().ok()?;
        builder.AddFontFile(&font_file).ok()?;
        let font_set = builder.CreateFontSet().ok()?;
        let coll1: IDWriteFontCollection1 = dwrite.CreateFontCollectionFromFontSet(&font_set).ok()?;
        coll1.cast::<IDWriteFontCollection>().ok()
    }
}

fn decode_png_to_wic(wic: &IWICImagingFactory, bytes: &[u8]) -> Option<IWICBitmap> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = wic
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        wic.CreateBitmapFromSource(&conv, WICBitmapCacheOnDemand).ok()
    }
}
