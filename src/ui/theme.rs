use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub id: i32,
    pub is_light: bool,
    pub display_font: &'static str,
    pub use_embedded_dseg: bool,
    pub ui_font: &'static str,
    pub mono_font: &'static str,
    pub narrow_font: &'static str,

    pub backdrop_top: D2D1_COLOR_F,
    pub backdrop_bottom: D2D1_COLOR_F,
    pub frame_line: D2D1_COLOR_F,
    pub panel_overlay: D2D1_COLOR_F,
    pub screen_line: D2D1_COLOR_F,
    pub screen_track: D2D1_COLOR_F,

    pub text: D2D1_COLOR_F,
    pub muted: D2D1_COLOR_F,
    pub dim: D2D1_COLOR_F,

    pub accent_cyan: D2D1_COLOR_F,
    pub accent_pink: D2D1_COLOR_F,
    pub accent_yellow: D2D1_COLOR_F,
    pub lime: D2D1_COLOR_F,
    pub amber: D2D1_COLOR_F,
    pub orange: D2D1_COLOR_F,
    pub slider_start: D2D1_COLOR_F,
    pub slider_end: D2D1_COLOR_F,
    pub hover_bg: D2D1_COLOR_F,
    pub field_bg: D2D1_COLOR_F,
    pub card_overlay: D2D1_COLOR_F,
    pub scroll_thumb: D2D1_COLOR_F,
    pub primary_fg: D2D1_COLOR_F,
    pub popup_bg: D2D1_COLOR_F,
}

const fn rgba(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a,
    }
}

const fn rgb(hex: u32) -> D2D1_COLOR_F {
    rgba(hex, 1.0)
}

pub fn get_palette(index: i32) -> ThemePalette {
    match index {
        1 => ThemePalette {
            // 极简浅色 (Light.xaml)
            id: 1,
            is_light: true,
            display_font: "Bahnschrift",
            use_embedded_dseg: false,
            ui_font: "Microsoft YaHei UI",
            mono_font: "Cascadia Mono",
            narrow_font: "Bahnschrift",
            backdrop_top: rgb(0xFFFFFF),
            backdrop_bottom: rgb(0xEEF2F7),
            frame_line: rgb(0xD5DCE6),
            panel_overlay: rgba(0x0F172A, 0.045),
            screen_line: rgb(0xE2E8F0),
            screen_track: rgb(0xE2E8F0),
            text: rgb(0x1B2330),
            muted: rgb(0x5B6675),
            dim: rgb(0x94A3B8),
            accent_cyan: rgb(0x2563EB),
            accent_pink: rgb(0x0EA5A4),
            accent_yellow: rgb(0x1D4ED8),
            lime: rgb(0x0EA5A4),
            amber: rgb(0xD97706),
            orange: rgb(0xDC2626),
            slider_start: rgb(0x2563EB),
            slider_end: rgb(0x0EA5A4),
            hover_bg: rgb(0xE8EEF6),
            field_bg: rgb(0xFFFFFF),
            card_overlay: rgba(0x0F172A, 0.05),
            scroll_thumb: rgb(0xCBD5E1),
            primary_fg: rgb(0xFFFFFF),
            popup_bg: rgb(0xFFFFFF),
        },
        2 => ThemePalette {
            // 琥珀终端 (Amber.xaml)
            id: 2,
            is_light: false,
            display_font: "Cascadia Mono",
            use_embedded_dseg: false,
            ui_font: "Microsoft YaHei UI",
            mono_font: "Consolas",
            narrow_font: "Bahnschrift",
            backdrop_top: rgb(0x14100A),
            backdrop_bottom: rgb(0x0B0B0D),
            frame_line: rgb(0x3A2A10),
            panel_overlay: rgba(0xFFB000, 0.045),
            screen_line: rgb(0x2E2210),
            screen_track: rgb(0x241A0A),
            text: rgb(0xFFE9C4),
            muted: rgb(0xC79A4B),
            dim: rgb(0x7A5A2A),
            accent_cyan: rgb(0xFFB000),
            accent_pink: rgb(0xFF6A2B),
            accent_yellow: rgb(0xFFD27A),
            lime: rgb(0xFFB000),
            amber: rgb(0xFF8A00),
            orange: rgb(0xFF4D2E),
            slider_start: rgb(0xFFB000),
            slider_end: rgb(0xFF6A2B),
            hover_bg: rgb(0x1C1508),
            field_bg: rgb(0x14100A),
            card_overlay: rgba(0xFFB000, 0.048),
            scroll_thumb: rgb(0x4A3410),
            primary_fg: rgb(0x0B0B0D),
            popup_bg: rgb(0x1A140A),
        },
        _ => ThemePalette {
            // 赛博朋克 (Cyberpunk.xaml, default)
            id: 0,
            is_light: false,
            display_font: "DSEG7 Classic",
            use_embedded_dseg: true,
            ui_font: "Microsoft YaHei UI",
            mono_font: "Cascadia Mono",
            narrow_font: "Bahnschrift",
            backdrop_top: rgb(0x12003B),
            backdrop_bottom: rgb(0x0A0A0F),
            frame_line: rgb(0x3A0C6B),
            panel_overlay: rgba(0x000000, 0.22),
            screen_line: rgb(0x2B0B52),
            screen_track: rgb(0x241046),
            text: rgb(0xF7F4FF),
            muted: rgb(0xA79FCC),
            dim: rgb(0x6C628F),
            accent_cyan: rgb(0x00F0FF),
            accent_pink: rgb(0xFF007F),
            accent_yellow: rgb(0xFFEF00),
            lime: rgb(0x00F0FF),
            amber: rgb(0xFFEF00),
            orange: rgb(0xFF007F),
            slider_start: rgb(0x00F0FF),
            slider_end: rgb(0xFF007F),
            hover_bg: rgb(0x1A0745),
            field_bg: rgb(0x0F0524),
            card_overlay: rgba(0x000000, 0.19),
            scroll_thumb: rgb(0x5A2A8A),
            primary_fg: rgb(0x0A0A0F),
            popup_bg: rgb(0x180645),
        },
    }
}

pub fn with_alpha(mut c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    c.a = a.clamp(0.0, 1.0);
    c
}
