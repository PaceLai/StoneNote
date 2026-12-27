use eframe::egui::*;
use egui_plot::{HLine, Line, Plot, PlotBounds};
pub fn show(ui: &mut Ui, title: &str, data: &[[f64; 2]], end: f64, top: f64, rate: bool) {
    let color = if rate {
        Color32::from_rgb(75, 208, 186)
    } else {
        Color32::from_rgb(121, 173, 255)
    };
    ui.colored_label(color, title);
    let left = (end - 10.).max(0.);
    let visible = &data[data.partition_point(|v| v[0] < left)..];
    let high = visible.iter().map(|v| v[1]).fold(top, f64::max);
    Plot::new(title)
        .height(88.)
        .allow_drag(false)
        .allow_zoom(false)
        .allow_scroll(false)
        .show(ui, |plot| {
            plot.set_plot_bounds(PlotBounds::from_min_max(
                [left, 0.],
                [left + 10., high * 1.05],
            ));
            if rate {
                plot.hline(HLine::new(300.).color(Color32::from_gray(110)));
            }
            plot.line(Line::new(visible.to_vec()).color(color).width(1.5_f32));
        });
}
