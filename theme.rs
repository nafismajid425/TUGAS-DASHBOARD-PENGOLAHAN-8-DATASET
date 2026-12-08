use eframe::egui::{self, Color32, CornerRadius, Stroke};

pub const NAVY: Color32 = Color32::from_rgb(16, 31, 60);
pub const BLUE: Color32 = Color32::from_rgb(9, 100, 235);
pub const RAW: Color32 = Color32::from_rgb(107, 125, 149);
pub const CLEAN: Color32 = Color32::from_rgb(28, 97, 211);
pub const FILTER: Color32 = Color32::from_rgb(0, 125, 110);
pub const RESIDUAL: Color32 = Color32::from_rgb(193, 91, 23);
pub const PURPLE: Color32 = Color32::from_rgb(105, 64, 167);
pub const MINT: Color32 = Color32::from_rgb(221, 246, 239);
pub const LAVENDER: Color32 = Color32::from_rgb(239, 233, 252);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Palette {
    #[default]
    Indigo,
    Teal,
    Plum,
}

impl Palette {
    pub const OPTIONS: [Self; 3] = [Self::Indigo, Self::Teal, Self::Plum];

    pub fn name(self) -> &'static str {
        match self {
            Self::Indigo => "Indigo",
            Self::Teal => "Teal",
            Self::Plum => "Plum",
        }
    }

    pub fn accent(self) -> Color32 {
        match self {
            Self::Indigo => Color32::from_rgb(49, 63, 152),
            Self::Teal => Color32::from_rgb(0, 106, 100),
            Self::Plum => Color32::from_rgb(110, 49, 128),
        }
    }

    pub fn surface(self) -> Color32 {
        match self {
            Self::Indigo => Color32::from_rgb(235, 239, 253),
            Self::Teal => Color32::from_rgb(223, 244, 239),
            Self::Plum => Color32::from_rgb(246, 232, 250),
        }
    }

    pub fn workspace(self) -> Color32 {
        match self {
            Self::Indigo => Color32::from_rgb(239, 247, 252),
            Self::Teal => Color32::from_rgb(239, 249, 247),
            Self::Plum => Color32::from_rgb(250, 244, 251),
        }
    }
}

pub fn configure(ctx: &egui::Context) {
    apply(ctx, Palette::default());
}

pub fn apply(ctx: &egui::Context, palette: Palette) {
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::light();
    style.visuals.override_text_color = Some(NAVY);
    style.visuals.window_fill = Color32::WHITE;
    style.visuals.panel_fill = palette.workspace();
    style.visuals.widgets.inactive.bg_fill = palette.workspace();
    style.visuals.widgets.hovered.bg_fill = palette.surface();
    style.visuals.widgets.active.bg_fill = palette.surface();
    style.visuals.selection.bg_fill = palette.surface();
    style.visuals.selection.stroke = Stroke::new(1., palette.accent());
    style.spacing.item_spacing = egui::vec2(8., 8.);
    ctx.set_style(style);
}

pub const CONSOLE: Color32 = Color32::from_rgb(222, 242, 253);
pub const ACTION: Color32 = Color32::from_rgb(120, 224, 207);
pub const AQUA: Color32 = Color32::from_rgb(0, 104, 92);
pub const PANEL: Color32 = Color32::from_rgb(243, 250, 254);
pub const PANEL_EDGE: Color32 = Color32::from_rgb(186, 211, 231);

pub fn card(fill: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .shadow(egui::epaint::Shadow {
            offset: [0, 7],
            blur: 20,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(16, 31, 60, 44),
        })
        .corner_radius(CornerRadius::same(12))
        .inner_margin(12.)
}
