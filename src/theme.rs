//! Light and dark colours, or "follow the system". QuietFlow keeps a warm light palette and
//! a dark one in the same spirit.

use eframe::egui::{self, Color32, Rounding, Stroke};
use std::sync::atomic::{AtomicBool, Ordering};

static DARK: AtomicBool = AtomicBool::new(false);

pub fn set_dark(d: bool) {
    DARK.store(d, Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

/// "system", "light" or "dark" → dark?
pub fn resolve(choice: &str) -> bool {
    match choice {
        "dark" => true,
        "light" => false,
        _ => crate::system::system_dark(),
    }
}

const fn pick(light: Color32, dark: Color32) -> [Color32; 2] {
    [light, dark]
}

fn c(p: [Color32; 2]) -> Color32 {
    p[is_dark() as usize]
}

macro_rules! colour {
    ($name:ident, $l:expr, $d:expr) => {
        pub fn $name() -> Color32 {
            c(pick($l, $d))
        }
    };
}

colour!(bg, Color32::from_rgb(0xFA, 0xF8, 0xF5), Color32::from_rgb(0x1C, 0x1C, 0x1C));
colour!(sidebar, Color32::from_rgb(0xF2, 0xEF, 0xEA), Color32::from_rgb(0x17, 0x17, 0x17));
colour!(card, Color32::WHITE, Color32::from_rgb(0x25, 0x25, 0x25));
colour!(border, Color32::from_rgb(0xE6, 0xE1, 0xD9), Color32::from_rgb(0x33, 0x33, 0x33));
colour!(ink, Color32::from_rgb(0x1C, 0x1B, 0x1A), Color32::from_rgb(0xF2, 0xF0, 0xED));
colour!(muted, Color32::from_rgb(0x6F, 0x6A, 0x63), Color32::from_rgb(0xA8, 0xA4, 0x9E));
colour!(accent, Color32::from_rgb(0x5B, 0x5B, 0xD6), Color32::from_rgb(0xA6, 0x8B, 0xFA));
// Strong buttons: dark ink in light mode, light in dark mode.
colour!(strong, Color32::from_rgb(0x1F, 0x1E, 0x1D), Color32::from_rgb(0xF2, 0xF0, 0xED));
colour!(strong_text, Color32::WHITE, Color32::from_rgb(0x17, 0x17, 0x17));
colour!(good, Color32::from_rgb(0x2E, 0x9E, 0x5B), Color32::from_rgb(0x5C, 0xD0, 0x8E));
colour!(bad, Color32::from_rgb(0xD2, 0x45, 0x3C), Color32::from_rgb(0xF2, 0x7A, 0x70));
// Chips and quiet surfaces.
colour!(soft, Color32::from_rgb(0xF2, 0xEF, 0xEA), Color32::from_rgb(0x30, 0x30, 0x30));
colour!(soft2, Color32::from_rgb(0xF6, 0xF4, 0xF0), Color32::from_rgb(0x2A, 0x2A, 0x2A));
colour!(hover, Color32::from_rgb(0xE9, 0xE5, 0xDE), Color32::from_rgb(0x2B, 0x2B, 0x2B));
colour!(info_bg, Color32::from_rgb(0xEE, 0xEE, 0xFB), Color32::from_rgb(0x2B, 0x29, 0x3D));
colour!(warn_bg, Color32::from_rgb(0xFD, 0xEC, 0xEA), Color32::from_rgb(0x3D, 0x26, 0x24));
colour!(input, Color32::from_rgb(0xFF, 0xFE, 0xFC), Color32::from_rgb(0x1F, 0x1F, 0x1F));
// The card at the bottom of the sidebar (dark in both themes).
colour!(side_card, Color32::from_rgb(0x1F, 0x1E, 0x1D), Color32::from_rgb(0x0E, 0x0E, 0x0E));

/// The built-in font has no arrows, crosses or many other symbols ("→", "✕", "✗", "▶"), so a
/// symbol font from the system is added behind it where one exists.
pub fn install_fonts(ctx: &egui::Context) {
    let candidates = [
        "C:\\Windows\\Fonts\\seguisym.ttf",
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    ];
    let mut fonts = egui::FontDefinitions::default();
    let mut added = 0;
    for p in candidates {
        if added >= 2 {
            break;
        }
        if let Ok(bytes) = std::fs::read(p) {
            let name = format!("system-symbols-{added}");
            fonts.font_data.insert(name.clone(), egui::FontData::from_owned(bytes));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push(name.clone());
            }
            added += 1;
        }
    }
    if added > 0 {
        ctx.set_fonts(fonts);
    }
}

pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    use egui::{FontId, TextStyle};
    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(26.0)),
        (TextStyle::Body, FontId::proportional(15.0)),
        (TextStyle::Button, FontId::proportional(15.0)),
        (TextStyle::Small, FontId::proportional(12.5)),
        (TextStyle::Monospace, FontId::monospace(14.0)),
    ]
    .into();
    style.spacing.item_spacing = egui::Vec2::new(8.0, 8.0);
    style.spacing.button_padding = egui::Vec2::new(12.0, 6.0);
    let dark = is_dark();
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = bg();
    v.window_fill = card();
    v.extreme_bg_color = input();
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, ink());
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border());
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.rounding = Rounding::same(8.0);
        w.fg_stroke = Stroke::new(1.0_f32, ink());
    }
    let (inactive, hovered) = if dark {
        (Color32::from_rgb(0x33, 0x33, 0x33), Color32::from_rgb(0x3D, 0x3D, 0x3D))
    } else {
        (Color32::from_rgb(0xEF, 0xEB, 0xE5), Color32::from_rgb(0xE6, 0xE1, 0xD9))
    };
    v.widgets.inactive.bg_fill = inactive;
    v.widgets.inactive.weak_bg_fill = inactive;
    v.widgets.hovered.bg_fill = hovered;
    v.widgets.hovered.weak_bg_fill = hovered;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, border());
    v.selection.bg_fill = if dark { Color32::from_rgb(0x4A, 0x3F, 0x7A) } else { Color32::from_rgb(0xDD, 0xDD, 0xF7) };
    v.selection.stroke = Stroke::new(1.0_f32, accent());
    v.hyperlink_color = accent();
    style.visuals = v;
    ctx.set_style(style);
}
