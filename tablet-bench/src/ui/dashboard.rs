use crate::{analysis::Stats, sample::PenSample};
use eframe::egui::*;
fn show<T: ToString>(v: Option<T>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(|| "—".into())
}
fn ms(v: Option<f64>) -> String {
    show(v.map(|n| format!("{n:.3} ms")))
}
pub fn draw(ui: &mut Ui, a: &Stats, samples: &[PenSample], hz: usize) {
    let s = samples.last();
    ui.label("最近 1 秒  /  接收速率");
    ui.label(
        RichText::new(format!("{hz} Hz"))
            .size(28.)
            .color(Color32::from_rgb(75, 208, 186)),
    );
    ui.separator();
    let f = &a.freq;
    Grid::new("values")
        .num_columns(2)
        .spacing([18., 5.])
        .show(ui, |ui| {
            let mut row = |name: &str, v: String| {
                ui.weak(name);
                ui.label(v);
                ui.end_row();
            };
            row("采样总数", samples.len().to_string());
            row(
                "全程采样率",
                show(
                    f.mean()
                        .filter(|x| *x > 0.)
                        .map(|x| format!("{:.2} Hz", 1000. / x)),
                ),
            );
            row("平均间隔", ms(f.mean()));
            for (name, p) in [("P50", 50), ("P95", 95), ("P99", 99)] {
                row(name, ms(f.quantile(p)))
            }
            row("最大间隔", ms(f.mean().map(|_| f.max)));
            row(
                "平均传递延迟",
                ms(s.map(|_| a.latency / samples.len() as f64)),
            );
            row("事件时间回退", f.backwards.to_string());
            row("当前压感", show(s.and_then(|s| s.pressure)));
            row(
                "压感逻辑范围",
                show(s.and_then(|s| Some(format!("{} – {}", s.pressure_min?, s.pressure_max?)))),
            );
            let r = &a.pressure;
            row(
                "实测范围",
                show((!r.values.is_empty()).then(|| format!("{} – {}", r.min, r.max))),
            );
            row(
                "不同值 / 步长",
                format!(
                    "{} / {}",
                    r.values.len(),
                    show((r.step > 0).then_some(r.step))
                ),
            );
            row(
                "倾斜",
                show(s.and_then(|s| {
                    if let (Some(x), Some(y)) = (s.tilt_x_deg, s.tilt_y_deg) {
                        Some(format!("X {x}°  Y {y}°"))
                    } else {
                        Some(format!(
                            "{:.1}°",
                            90. - (s.altitude? as f64).abs() * 360.
                                / s.orientation_units_per_circle?
                        ))
                    }
                })),
            );
            row(
                "原始 X / Y",
                show(s.and_then(|s| Some(format!("{} / {}", s.x?, s.y?)))),
            );
            row(
                "坐标步长",
                format!(
                    "{} / {}",
                    show((a.x.step > 0).then_some(a.x.step)),
                    show((a.y.step > 0).then_some(a.y.step))
                ),
            );
            row("同像素坐标变化", a.same_pixel_changes.to_string());
            row("包序号", show(s.and_then(|s| s.serial)));
            row("序号缺口", show(s.and_then(|s| s.serial).map(|_| f.gaps)));
        });
}
