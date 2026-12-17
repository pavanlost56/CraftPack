use super::*;
use egui::{Stroke, StrokeKind, vec2};

#[derive(Clone, Copy)]
enum Action {
    Open,
    Compress,
    Extract,
    Test,
    Info,
    #[cfg(target_os = "macos")]
    Settings,
}
impl Action {
    fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Open => ("Open Archive", "Choose an archive to browse or extract"),
            Self::Compress => ("Compress", "Create a ZIP, 7Z or TAR archive"),
            Self::Extract => ("Extract", "Choose where to save the contents"),
            Self::Test => ("Test", "Check archive integrity"),
            Self::Info => ("Info", "View archive information"),
            #[cfg(target_os = "macos")]
            Self::Settings => ("Settings", "CraftPack settings (⌘,)"),
        }
    }
    fn button(self, ui: &mut egui::Ui, enabled: bool) -> bool {
        let (label, help) = self.label();
        let response = ui.add_enabled(enabled, |ui: &mut egui::Ui| {
            let width = if matches!(self, Self::Open) {
                104.
            } else {
                80.
            };
            let (r, response) = ui.allocate_exact_size(vec2(width, 55.), egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label)
            });
            let painter = ui.painter();
            let focus = response.hovered() || response.has_focus();
            if focus {
                painter.rect_filled(r, 8., Color32::from_rgb(47, 56, 69));
            }
            let color = if focus {
                Color32::from_rgb(87, 171, 255)
            } else {
                ui.visuals().text_color()
            };
            let center = r.center_top() + vec2(0., 17.);
            let pt = |x, y| center + vec2(x, y);
            let stroke = Stroke::new(1.65, color);
            let line = |x, y, u, v| {
                painter.line_segment([pt(x, y), pt(u, v)], stroke);
            };
            let rect = |x, y, u, v| {
                painter.rect_stroke(
                    egui::Rect::from_min_max(pt(x, y), pt(u, v)),
                    2.,
                    stroke,
                    StrokeKind::Middle,
                );
            };
            match self {
                Self::Open => {
                    rect(-10., -5., 10., 8.);
                    line(-9., -5., -9., -8.);
                    line(-9., -8., -3., -8.);
                    line(-3., -8., 0., -5.);
                    line(-10., -1., 10., -1.);
                }
                Self::Compress => {
                    rect(-9., -9., 9., -5.);
                    rect(-8., -5., 8., 9.);
                    for y in 0..4 {
                        let x = if y % 2 == 0 { -2. } else { 0. };
                        line(x, y as f32 * 2.5 - 3., x + 2., y as f32 * 2.5 - 3.);
                    }
                }
                Self::Extract => {
                    line(0., -10., 0., 3.);
                    line(-5., -2., 0., 3.);
                    line(5., -2., 0., 3.);
                    line(-9., 2., -9., 8.);
                    line(-9., 8., 9., 8.);
                    line(9., 8., 9., 2.);
                }
                Self::Test => {
                    painter.circle_stroke(center, 9.5, stroke);
                    line(-5., 0., -1., 4.);
                    line(-1., 4., 5., -4.);
                }
                Self::Info => {
                    painter.circle_stroke(center, 9.5, stroke);
                    painter.circle_filled(pt(0., -4.), 1.2, color);
                    line(0., -1., 0., 5.);
                }
                #[cfg(target_os = "macos")]
                Self::Settings => {
                    for (y, x) in [(-7., -3.), (0., 4.), (7., -2.)] {
                        line(-10., y, x - 2.5, y);
                        line(x + 2.5, y, 10., y);
                        painter.circle_stroke(pt(x, y), 2.5, stroke);
                    }
                }
            }
            painter.text(
                r.center_bottom() - vec2(0., 6.),
                egui::Align2::CENTER_BOTTOM,
                label,
                egui::FontId::proportional(12.),
                color,
            );
            response
        });
        response
            .on_hover_text(help)
            .on_disabled_hover_text("Open an archive first")
            .clicked()
    }
}
impl CraftPackApp {
    pub(super) fn show_toolbar(&mut self, ui: &mut egui::Ui) {
        let loaded = self.archive_path.is_some();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            if Action::Open.button(ui, true) {
                self.open_archive();
            }
            if Action::Compress.button(ui, true) {
                self.open_create_dialog();
            }
            ui.separator();
            if Action::Extract.button(ui, loaded) {
                self.open_extraction_dialog();
            }
            if Action::Test.button(ui, loaded) {
                self.open_test_dialog();
            }
            if Action::Info.button(ui, loaded) {
                self.show_archive_info();
            }
            if self.pending_load.is_some() {
                ui.spinner();
                if ui.button("Cancel").clicked()
                    && let Some(p) = self.pending_load.take()
                {
                    p.cancel.store(true, Ordering::Relaxed);
                    self.status = "Opening cancelled.".into();
                }
            }
            #[cfg(target_os = "macos")]
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if Action::Settings.button(ui, true) {
                    unsafe {
                        mac::cp_show();
                    }
                }
            });
        });
    }
}
