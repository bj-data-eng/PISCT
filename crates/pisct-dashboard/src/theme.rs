//! Neutral native styling shared by the workspace browser and ledger widgets.
use egui::{Color32, CornerRadius, FontId, Stroke, TextStyle};

pub(crate) fn apply(context: &egui::Context) {
    install_fonts(context);
    context.all_styles_mut(|style| {
        let dark = style.visuals.dark_mode;
        let (background, surface, raised, border, text, muted, hover) = if dark {
            (
                Color32::from_rgb(21, 24, 29),
                Color32::from_rgb(25, 29, 35),
                Color32::from_rgb(26, 29, 35),
                Color32::from_rgb(38, 42, 49),
                Color32::from_rgb(203, 206, 212),
                Color32::from_rgb(141, 147, 158),
                Color32::from_rgb(53, 57, 65),
            )
        } else {
            (
                Color32::WHITE,
                Color32::from_rgb(246, 248, 250),
                Color32::from_rgb(234, 238, 242),
                Color32::from_rgb(208, 215, 222),
                Color32::from_rgb(31, 35, 40),
                Color32::from_rgb(101, 109, 118),
                Color32::from_rgb(225, 229, 234),
            )
        };
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.indent = 18.0;
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(25.0));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(12.0));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(12.0));
        let visuals = &mut style.visuals;
        visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
        visuals.panel_fill = background;
        visuals.window_fill = surface;
        visuals.extreme_bg_color = background;
        visuals.faint_bg_color = surface;
        visuals.override_text_color = Some(text);
        visuals.hyperlink_color = text;
        visuals.window_stroke = Stroke::new(1.0, border);
        visuals.window_corner_radius = CornerRadius::same(8);
        visuals.menu_corner_radius = CornerRadius::same(6);
        visuals.selection.bg_fill = hover;
        visuals.selection.stroke = Stroke::new(1.0, text);
        visuals.widgets.noninteractive.bg_fill = surface;
        visuals.widgets.noninteractive.weak_bg_fill = surface;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, muted);
        visuals.widgets.inactive.bg_fill = raised;
        visuals.widgets.inactive.weak_bg_fill = surface;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, text);
        visuals.widgets.hovered.bg_fill = hover;
        visuals.widgets.hovered.weak_bg_fill = raised;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, muted);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, text);
        visuals.widgets.active.bg_fill = hover;
        visuals.widgets.active.weak_bg_fill = hover;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, muted);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, text);
        if dark {
            visuals.weak_text_color = Some(muted);
            visuals.text_edit_bg_color = Some(Color32::from_rgb(24, 28, 34));
            visuals.widgets.noninteractive.bg_stroke =
                Stroke::new(1.0, Color32::from_rgb(31, 35, 41));
            visuals.widgets.inactive.weak_bg_fill = raised;
            visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(41, 46, 52));
            visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::from_rgb(229, 235, 244));
        }
        for widget in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
        ] {
            widget.corner_radius = CornerRadius::same(6);
            widget.expansion = 0.0;
        }
    });
}

fn install_fonts(context: &egui::Context) {
    let first_use = context.data_mut(|data| {
        let installed =
            data.get_temp_mut_or_default::<bool>(egui::Id::new("pisct.dashboard.fonts"));
        !std::mem::replace(installed, true)
    });
    if !first_use {
        return;
    }

    // Installing once avoids comparing font bytes on every frame. Inter's
    // variable defaults are regular weight (400) and optical size 14.
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/InterVariable.ttf")).into(),
    );
    for family in fonts.families.values_mut() {
        for name in family {
            if name == "Ubuntu-Light" {
                *name = "Inter".to_owned();
            }
        }
    }
    fonts.font_data.remove("Ubuntu-Light");
    context.set_fonts(fonts);
    context.request_repaint();
}

pub(crate) fn badge_colors(visuals: &egui::Visuals, summary: bool) -> (Color32, Color32, Color32) {
    if visuals.dark_mode {
        (
            if summary {
                Color32::from_rgb(23, 27, 32)
            } else {
                Color32::from_rgb(35, 40, 48)
            },
            Color32::from_rgb(60, 64, 72),
            Color32::from_rgb(47, 50, 57),
        )
    } else {
        (
            visuals.widgets.inactive.weak_bg_fill,
            visuals.widgets.noninteractive.bg_stroke.color,
            visuals.widgets.active.weak_bg_fill,
        )
    }
}

pub(crate) fn navigation_colors(visuals: &egui::Visuals) -> (Color32, Color32) {
    if visuals.dark_mode {
        // The tree composites its unfocused selection at 30% opacity over the rail.
        (
            Color32::from_rgb(43, 49, 58),
            Color32::from_rgb(85, 96, 112),
        )
    } else {
        (visuals.selection.bg_fill, visuals.selection.bg_fill)
    }
}
