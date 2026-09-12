//! Neutral native styling shared by the workspace browser and ledger widgets.
use egui::{Color32, CornerRadius, FontId, Stroke, TextStyle};

pub(crate) fn apply(context: &egui::Context) {
    context.all_styles_mut(|style| {
        let dark = style.visuals.dark_mode;
        let (background, surface, raised, border, text, muted, hover) = if dark {
            (
                Color32::from_rgb(13, 17, 23),
                Color32::from_rgb(22, 27, 34),
                Color32::from_rgb(33, 38, 45),
                Color32::from_rgb(48, 54, 61),
                Color32::from_rgb(230, 237, 243),
                Color32::from_rgb(139, 148, 158),
                Color32::from_rgb(48, 54, 61),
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
