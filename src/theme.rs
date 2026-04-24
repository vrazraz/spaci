use egui::{Color32, Stroke, Visuals};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub divider: Color32,
    pub is_dark: bool,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            bg: Color32::from_rgb(0xFA, 0xFA, 0xFA),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text: Color32::from_rgb(0x1A, 0x1A, 0x1A),
            text_muted: Color32::from_rgb(0x6B, 0x6B, 0x6B),
            accent: Color32::from_rgb(0x2F, 0x6F, 0xED),
            divider: Color32::from_rgb(0xEA, 0xEA, 0xEA),
            is_dark: false,
        }
    }
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(0x14, 0x14, 0x14),
            surface: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            text: Color32::from_rgb(0xF0, 0xF0, 0xF0),
            text_muted: Color32::from_rgb(0x9A, 0x9A, 0x9A),
            accent: Color32::from_rgb(0x5B, 0x8D, 0xEF),
            divider: Color32::from_rgb(0x2A, 0x2A, 0x2A),
            is_dark: true,
        }
    }
}

pub fn apply(ctx: &egui::Context, mode: ThemeMode) -> Palette {
    let dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => ctx
            .style()
            .visuals
            .dark_mode,
    };
    let pal = if dark { Palette::dark() } else { Palette::light() };
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = pal.bg;
    v.window_fill = pal.surface;
    v.extreme_bg_color = pal.surface;
    v.override_text_color = Some(pal.text);
    v.hyperlink_color = pal.accent;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, pal.divider);
    v.widgets.inactive.bg_fill = pal.surface;
    v.widgets.inactive.weak_bg_fill = pal.surface;
    v.widgets.hovered.bg_fill = blend(pal.surface, pal.accent, 0.08);
    v.widgets.active.bg_fill = blend(pal.surface, pal.accent, 0.16);
    v.widgets.inactive.rounding = egui::Rounding::same(6.0);
    v.widgets.hovered.rounding = egui::Rounding::same(6.0);
    v.widgets.active.rounding = egui::Rounding::same(6.0);
    v.widgets.noninteractive.rounding = egui::Rounding::same(6.0);
    v.window_rounding = egui::Rounding::same(8.0);
    v.menu_rounding = egui::Rounding::same(6.0);
    ctx.set_visuals(v);
    pal
}

pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x, y| (x as f32 * (1.0 - t) + y as f32 * t) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}
