use crate::sample::PenSample;
use eframe::egui::*;
pub fn show(ui: &mut Ui, samples: &[PenSample], active: bool) {
    show_offset(ui, samples, active, Vec2::ZERO)
}
pub fn show_offset(ui: &mut Ui, samples: &[PenSample], active: bool, offset: Vec2) {
    let rect = ui.available_rect_before_wrap().shrink(4.);
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 8., Color32::from_rgb(248, 250, 253));
    for x in (0..rect.width() as i32).step_by(24) {
        for y in (0..rect.height() as i32).step_by(24) {
            p.circle_filled(
                rect.min + vec2(x as f32 + 12., y as f32 + 12.),
                1.,
                Color32::from_gray(218),
            );
        }
    }
    let mut prev = None;
    let mut ink = false;
    let scale = ui.ctx().pixels_per_point();
    for s in samples {
        let pt = pos2(s.client_x_px as f32 / scale, s.client_y_px as f32 / scale) + offset;
        if !s.contact || !rect.contains(pt) {
            prev = None;
            continue;
        }
        ink = true;
        let width = 1.
            + 4. * (s.pressure.unwrap_or(0) as f32 / s.pressure_max.unwrap_or(1).max(1) as f32)
                .clamp(0., 1.);
        let color = Color32::from_rgb(22, 73, 148);
        if let Some((a, id)) = prev
            && id == s.pointer_id
        {
            p.line_segment([a, pt], (width, color));
        } else {
            p.circle_filled(pt, width / 2., color);
        }
        prev = Some((pt, s.pointer_id))
    }
    if !ink {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            if active {
                "请在此区域书写"
            } else {
                "手写测试区域"
            },
            FontId::proportional(20.),
            Color32::from_gray(110),
        );
    }
}
