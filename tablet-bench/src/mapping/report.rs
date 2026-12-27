use super::*;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) fn root() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .ok_or_else(|| io::Error::other("找不到程序目录"))?
        .join("mapping-results"))
}
#[derive(Serialize)]
struct BatchRow<'a> {
    batch_id: u64,
    segment: usize,
    mode: char,
    recv_qpc: u64,
    publish_qpc: u64,
    count: usize,
    device: Option<usize>,
    hid_min_x: Option<i32>,
    hid_min_y: Option<i32>,
    hid_max_x: Option<i32>,
    hid_max_y: Option<i32>,
    dev_left: Option<i32>,
    dev_top: Option<i32>,
    dev_right: Option<i32>,
    dev_bottom: Option<i32>,
    screen_left: Option<i32>,
    screen_top: Option<i32>,
    screen_right: Option<i32>,
    screen_bottom: Option<i32>,
    rect_hresult: Option<i32>,
    error: Option<&'a str>,
}
#[derive(Serialize)]
struct Summary {
    segment: usize,
    mode: char,
    device: usize,
    contact: bool,
    samples: usize,
    span_x: f64,
    span_y: f64,
    missing_rects: usize,
    chosen_hid: usize,
    chosen_hm: usize,
    chosen_pixel: usize,
    source_switches: usize,
    same_pixel_pairs: usize,
    same_pixel_hid_changes: usize,
    same_pixel_hm_changes: usize,
    method: &'static str,
    predicted: usize,
    coverage: f64,
    p99_px: Option<f64>,
    max_px: Option<f64>,
    over_1px: usize,
    fit_scale_x: Option<f64>,
    fit_offset_x: Option<f64>,
    fit_scale_y: Option<f64>,
    fit_offset_y: Option<f64>,
}
impl Analysis {
    pub(super) fn lines(&self, run: &Run) -> Vec<String> {
        let mut lines = vec![];
        for (&(seg, device, contact), g) in &self.groups {
            let kind = if contact { "落笔" } else { "悬停" };
            let mode = run.marks[seg - 1].mode;
            let [hid, hm, pixel] = g.selected;
            let label = if g.total < 100 || (0..2).any(|i| g.hi[i] - g.lo[i] < 32.) {
                "  ·  覆盖较少"
            } else {
                ""
            };
            lines.push(format!("#{seg} {mode}  {kind}  设备 {device}  ·  {} 点  ·  HID {hid} / HM {hm} / 像素 {pixel}  ·  回退 {:.2}%{label}",g.total,pixel as f64*100./g.total as f64));
            let stat = |i: usize| {
                let v = &g.errors[i];
                p99(v).map_or("—".to_string(), |p| {
                    format!("{p:.2} ({:.0}%)", 100. * v.len() as f64 / g.total as f64)
                })
            };
            lines.push(format!(
                "矩形 {} / {}     普通基准 {} / {}     滚动 {} / {}",
                stat(0),
                stat(1),
                stat(2),
                stat(3),
                stat(4),
                stat(5)
            ));
            lines.push(format!(
                "同像素相邻 {} 对，HID 变化 {} 对，HM 变化 {} 对    ·    坐标来源切换 {} 次",
                g.same_pixel, g.subpixel[0], g.subpixel[1], g.switches
            ));
        }
        lines
    }
}
impl Run {
    pub(super) fn save(&self, analysis: &Analysis, root: &Path) -> io::Result<PathBuf> {
        fs::create_dir_all(root)?;
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let dir = root.join(format!("{ms}-{}", self.start));
        fs::create_dir(&dir)?;
        let mut marks = csv::Writer::from_path(dir.join("markers.csv"))?;
        for m in &self.marks {
            marks.serialize(m)?;
        }
        marks.flush()?;
        let mut samples = csv::Writer::from_path(dir.join("samples.csv"))?;
        for s in &self.samples {
            samples.serialize(s)?
        }
        samples.flush()?;
        let mut errors = csv::Writer::from_path(dir.join("errors.csv"))?;
        for r in &analysis.rows {
            errors.serialize(r)?;
        }
        errors.flush()?;
        let mut batches = csv::Writer::from_path(dir.join("batches.csv"))?;
        for b in &self.batches {
            let first = self.samples[b.range.clone()].first();
            let bounds = first.and_then(model::hid_bounds);
            let rect = b.rects.and_then(Result::ok);
            batches.serialize(BatchRow {
                batch_id: b.id,
                segment: b.segment,
                mode: self.marks[b.segment - 1].mode,
                recv_qpc: b.recv,
                publish_qpc: b.publish,
                count: b.range.len(),
                device: first.map(|s| s.device),
                hid_min_x: bounds.map(|a| a[0]),
                hid_min_y: bounds.map(|a| a[1]),
                hid_max_x: bounds.map(|a| a[2]),
                hid_max_y: bounds.map(|a| a[3]),
                dev_left: rect.map(|r| r.device[0]),
                dev_top: rect.map(|r| r.device[1]),
                dev_right: rect.map(|r| r.device[2]),
                dev_bottom: rect.map(|r| r.device[3]),
                screen_left: rect.map(|r| r.display[0]),
                screen_top: rect.map(|r| r.display[1]),
                screen_right: rect.map(|r| r.display[2]),
                screen_bottom: rect.map(|r| r.display[3]),
                rect_hresult: b.rects.and_then(Result::err),
                error: b.error.as_deref(),
            })?;
        }
        batches.flush()?;
        let mut summary = csv::Writer::from_path(dir.join("summary.csv"))?;
        for (&(segment, device, contact), g) in &analysis.groups {
            for (i, v) in g.errors.iter().enumerate() {
                let fit = g.fits[i % 2].transform();
                summary.serialize(Summary {
                    segment,
                    mode: self.marks[segment - 1].mode,
                    device,
                    contact,
                    samples: g.total,
                    span_x: g.hi[0] - g.lo[0],
                    span_y: g.hi[1] - g.lo[1],
                    missing_rects: g.missing_rects,
                    chosen_hid: g.selected[0],
                    chosen_hm: g.selected[1],
                    chosen_pixel: g.selected[2],
                    source_switches: g.switches,
                    same_pixel_pairs: g.same_pixel,
                    same_pixel_hid_changes: g.subpixel[0],
                    same_pixel_hm_changes: g.subpixel[1],
                    method: METHODS[i],
                    predicted: v.len(),
                    coverage: v.len() as f64 / g.total as f64,
                    p99_px: p99(v),
                    max_px: v.last().copied(),
                    over_1px: v.iter().filter(|x| **x > 1.).count(),
                    fit_scale_x: fit.map(|f| f.scale[0]),
                    fit_offset_x: fit.map(|f| f.offset[0]),
                    fit_scale_y: fit.map(|f| f.scale[1]),
                    fit_offset_y: fit.map(|f| f.offset[1]),
                })?;
            }
        }
        summary.flush()?;
        let lines = analysis.lines(self).join("\n");
        let info = format!(
            "Tablet Bench {}   坐标映射\n设备与环境  {}\n起止 QPC  {}–{}   频率 {}\n画布 x/y/w/h {:?}  每逻辑单位像素 {}\n结束原因 {}   笔读取失败 {} 批   矩形缺失 {} 批   矩形变化 {} 次\n阶段标签由使用者标记，无法确认驱动状态。\n每组顺序为 HID / HIMETRIC，显示相对系统像素的 P99 偏差 px 和预测覆盖率。\n— 表示无法预测。滚动估计只使用历史样本。\n\n{lines}\n",
            env!("CARGO_PKG_VERSION"),
            self.note,
            self.start,
            self.end,
            self.hz,
            self.area,
            self.dpi,
            self.reason,
            self.errors,
            self.rect_errors,
            analysis.changes
        );
        fs::write(dir.join("report.txt"), info)?;
        Ok(dir)
    }
}
