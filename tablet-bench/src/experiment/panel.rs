use super::{report::Summary, *};
use crate::ui::{canvas, charts, dashboard};
use egui::*;
use std::{path::PathBuf, time::Duration};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, WindowFromPoint};

#[derive(Default)]
pub struct Lab {
    #[cfg(test)]
    test_start: bool,
    slot: usize,
    cap: u32,
    active: Option<Active>,
    unsaved: Option<Box<Run>>,
    rows: Vec<Summary>,
    status: String,
    rest: Option<std::time::Instant>,
    dir: Option<PathBuf>,
}
fn value(v: Option<f64>) -> String {
    v.map_or_else(|| "—".into(), |x| format!("{x:.2}"))
}
fn label(mode: u8) -> &'static str {
    match mode {
        b'A' => "A  共享 · 实时",
        b'B' => "B  共享 · 静态",
        b'C' => "C  独立 · 实时",
        _ => "D  独立 · 静态",
    }
}
fn root() -> PathBuf {
    std::env::current_dir()
        .unwrap_or_default()
        .join("experiments")
}
impl Lab {
    pub fn running(&self) -> bool {
        self.active.is_some()
    }
    fn store_run(&mut self, run: Run) {
        let row = run.summary();
        match run.save(&root(), &row) {
            Ok(dir) => {
                let reason = match run.reason.as_str() {
                    "focus_lost" => "窗口失焦",
                    "window_changed" => "窗口位置或大小改变",
                    "cancelled" => "手动中止",
                    "timeout" => "等待超时",
                    _ => "请检查接触连续性及时间戳",
                };
                self.status = if row.valid {
                    "已保存 · 本次有效".into()
                } else {
                    format!(
                        "已保存 · 建议重测（{}，抬笔 {}，错误 {}）",
                        reason, row.lifts, row.errors
                    )
                };
                self.dir = Some(dir);
                if row.valid && self.slot == 15 {
                    self.status = "第 16 次已保存 · 请核对各轮结果".into();
                }
                if row.valid && self.slot < 15 {
                    self.slot += 1
                }
                self.rows.push(row);
            }
            Err(e) => {
                self.status = format!("保存失败 {e}");
                self.unsaved = Some(Box::new(run));
            }
        }
    }
    fn finish(&mut self, reason: &str) {
        if let Some(a) = self.active.take() {
            let run = a.stop(reason);
            if reason == "complete" {
                self.rest = Some(std::time::Instant::now())
            }
            if run.batches.is_empty() {
                self.status = "已取消，未收到笔输入".into();
            } else {
                self.store_run(run)
            }
        }
    }
    fn results(&self, ui: &mut Ui) {
        ui.heading("Pointer Raw   /   线程与渲染");
        ui.add_space(6.);
        ui.label("点击准备后，在白色区域落笔。连续画 8 字，保持接触直到画布关闭。");
        ui.label("预热 3 秒，记录 20 秒。静态组不显示墨迹或倒计时。测试期间请勿移动窗口。");
        ui.weak("建议按预设顺序完成四轮。每轮各测 A、B、C、D 一次。帧率选项仅用于第二阶段。");
        if let Some(dir) = &self.dir {
            ui.horizontal_wrapped(|ui| {
                ui.label("上次保存");
                if ui.link(dir.display().to_string()).clicked() {
                    let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                }
            });
        }
        ui.separator();
        if self.rows.is_empty() {
            return;
        }
        ui.label("最新点与帧输入年龄均为 P99，单位 ms。静态组不计算帧输入年龄。");
        let mut deltas = vec![];
        let mut ages = vec![];
        let mut effects = vec![];
        for i in 0..4 {
            let find = |m| {
                self.rows
                    .iter()
                    .rev()
                    .find(|r| r.valid && r.mode == m && (r.slot - 1) / 4 == i && r.cap == self.cap)
            };
            if let (Some(a), Some(c)) = (find('A'), find('C')) {
                if let (Some(x), Some(y)) = (a.latest_p99_ms, c.latest_p99_ms) {
                    deltas.push(x - y);
                    if let (Some(b), Some(d)) = (
                        find('B').and_then(|r| r.latest_p99_ms),
                        find('D').and_then(|r| r.latest_p99_ms),
                    ) {
                        effects.push((x - b) - (y - d));
                    }
                }
                if let (Some(x), Some(y)) = (a.age_p99_ms, c.age_p99_ms) {
                    ages.push(x - y)
                }
            }
        }
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            value((!v.is_empty()).then(|| (v[v.len() / 2] + v[(v.len() - 1) / 2]) / 2.))
        };
        if !deltas.is_empty() {
            ui.colored_label(Color32::LIGHT_GREEN,format!("A − C 中位数   入口 {} ms（改善 {} / {} 轮）    帧年龄 {} ms    交互效应 {} ms",
                median(deltas.clone()),deltas.iter().filter(|&&x|x>0.).count(),deltas.len(),median(ages),median(effects)));
        }
        ScrollArea::both().show(ui, |ui| {
            Grid::new("runs")
                .striped(true)
                .spacing([16., 8.])
                .show(ui, |ui| {
                    for h in [
                        "序",
                        "组",
                        "目标",
                        "样本",
                        "批次",
                        "采样 Hz",
                        "入口",
                        "帧年龄",
                        "实测 FPS",
                        "结果",
                    ] {
                        ui.weak(h);
                    }
                    ui.end_row();
                    for r in self.rows.iter().rev() {
                        for s in [
                            r.slot.to_string(),
                            r.mode.to_string(),
                            if r.cap == 0 {
                                "原生".into()
                            } else {
                                r.cap.to_string()
                            },
                            r.samples.to_string(),
                            r.batches.to_string(),
                            value(r.hz),
                            value(r.latest_p99_ms),
                            value(r.age_p99_ms),
                            format!("{:.1}", r.fps),
                        ] {
                            ui.label(s);
                        }
                        ui.label(if r.valid { "有效" } else { "重测" });
                        ui.end_row();
                    }
                });
        });
    }
    pub fn update(&mut self, ctx: &Context, hwnd: HWND) {
        let update = now();
        let mut stop = None;
        let mut start = false;
        let mut phase = "准备";
        let mut remain = 0.;
        if let Some(a) = &mut self.active {
            let r = &mut a.run;
            r.drain(&a.probe, Some(update.qpc));
            let t = now().qpc;
            if unsafe { GetForegroundWindow() } != hwnd {
                stop = Some("focus_lost")
            }
            let (next, text) = match r.phase(t) {
                "waiting" => (r.armed + 60 * r.hz, "等待落笔"),
                "warmup" => (r.trigger.unwrap() + WARM * r.hz, "预热"),
                "record" => (r.trigger.unwrap() + (WARM + RECORD) * r.hz, "记录中"),
                _ => {
                    stop.get_or_insert("complete");
                    (t, "完成")
                }
            };
            phase = text;
            remain = next.saturating_sub(t) as f64 / r.hz as f64;
            if r.trigger.is_none() && t >= next {
                stop = Some("timeout")
            }
            if r.live() {
                if r.cap == 0 {
                    ctx.request_repaint()
                } else {
                    ctx.request_repaint_after(Duration::from_secs_f64(1. / r.cap as f64))
                }
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(remain));
            }
        }
        TopBottomPanel::top("labbar")
            .exact_height(48.)
            .show(ctx, |ui| {
                ui.add_space(7.);
                ui.horizontal(|ui| {
                    if self.running() {
                        let r = &self.active.as_ref().unwrap().run;
                        if ui.button("中止并保存").clicked() {
                            stop = Some("cancelled")
                        }
                        ui.heading(label(ORDER[self.slot]));
                        ui.separator();
                        if r.live() {
                            ui.label(format!("{phase}  {remain:.1} s"));
                        } else {
                            ui.label(format!("{phase} · 静态采集，请持续画 8 字直到自动结束"));
                        }
                        if let Some(e) = r.batches.last().and_then(|b| b.error.as_ref()) {
                            ui.colored_label(Color32::LIGHT_RED, e);
                        }
                    } else if self.unsaved.is_some() {
                        if ui.button("重试保存").clicked() {
                            let r = self.unsaved.take().unwrap();
                            self.store_run(*r);
                        }
                        ui.label(&self.status);
                    } else {
                        let item = |i: usize| format!("{:02} / 16    {}", i + 1, label(ORDER[i]));
                        ComboBox::from_id_salt("slot")
                            .selected_text(item(self.slot))
                            .show_ui(ui, |ui| {
                                for i in 0..16 {
                                    ui.selectable_value(&mut self.slot, i, item(i));
                                }
                            });
                        ComboBox::from_id_salt("cap")
                            .selected_text(if self.cap == 0 {
                                "原生刷新".into()
                            } else {
                                format!("{} FPS", self.cap)
                            })
                            .show_ui(ui, |ui| {
                                for (n, name) in [(0, "原生刷新"), (60, "60 FPS"), (120, "120 FPS")]
                                {
                                    ui.selectable_value(&mut self.cap, n, name);
                                }
                            });
                        let rest = self
                            .rest
                            .map_or(0, |t| 10_u64.saturating_sub(t.elapsed().as_secs()));
                        if rest > 0 {
                            ctx.request_repaint_after(Duration::from_millis(200));
                        }
                        start = ui
                            .add_enabled(
                                rest == 0,
                                Button::new(if rest == 0 {
                                    "准备测试".into()
                                } else {
                                    format!("休息 {rest} s")
                                })
                                .min_size(vec2(90., 28.)),
                            )
                            .clicked();
                        ui.label(&self.status);
                    }
                });
            });
        #[cfg(test)]
        if std::mem::take(&mut self.test_start) {
            start = true;
        }
        if !self.running() && !start {
            CentralPanel::default().show(ctx, |ui| self.results(ui));
            return;
        }
        // Reserve the exact same geometry for all four arms, even when static.
        let live = self.active.as_ref().map(|a| &a.run).filter(|r| r.live());
        TopBottomPanel::bottom("labcharts")
            .exact_height(231.)
            .show(ctx, |ui| {
                if let Some(r) = live {
                    let end = (now().qpc - r.armed) as f64 / r.hz as f64;
                    charts::show(ui, "接收速率  /  Hz", &r.stats.rates, end, 320., true);
                    charts::show(ui, "原始压感", &r.stats.pressures, end, 8192., false);
                } else {
                    ui.weak("静态采集期间不绘制实时曲线。");
                }
            });
        SidePanel::right("labdash")
            .exact_width(245.)
            .resizable(false)
            .show(ctx, |ui| {
                if let Some(r) = live {
                    let hz = r.stats.rates.last().map_or(0, |v| v[1] as usize);
                    ScrollArea::vertical()
                        .show(ui, |ui| dashboard::draw(ui, &r.stats, &r.samples, hz));
                } else {
                    ui.label("保持落笔，连续画 8 字");
                }
            });
        let area = CentralPanel::default()
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap().shrink(4.);
                let scale = ctx.pixels_per_point();
                let px = |v: f32| (v * scale).round() as i32;
                let local = [
                    px(rect.left()),
                    px(rect.top()),
                    px(rect.width()),
                    px(rect.height()),
                ];
                let samples = live.map_or(&[][..], |r| r.samples.as_slice());
                canvas::show_offset(
                    ui,
                    samples,
                    true,
                    vec2(local[0] as f32, local[1] as f32) / scale,
                );
                probe::screen_area(hwnd, local)
            })
            .inner;
        if let Some(a) = &self.active {
            if a.run.area != area {
                stop = Some("window_changed")
            }
            if let Some(f) = a.run.frames.last() {
                let stamp = f.stamp.clone();
                let callback = eframe::egui_glow::CallbackFn::new(move |_, _| {
                    stamp.store(now().qpc, Ordering::Release);
                });
                ctx.debug_painter().add(PaintCallback {
                    rect: ctx.screen_rect(),
                    callback: Arc::new(callback),
                });
            }
        }
        if let Some(reason) = stop {
            self.finish(reason);
            ctx.request_repaint();
        } else if start {
            match Active::open(ctx, hwnd, self.slot, self.cap, area) {
                Ok(a) => {
                    let centre = POINT {
                        x: area[0] + area[2] / 2,
                        y: area[1] + area[3] / 2,
                    };
                    if unsafe { WindowFromPoint(centre) } == a.probe.hwnd {
                        self.active = Some(a);
                        self.status.clear();
                    } else {
                        self.status = "画布未命中，请检查窗口遮挡后重试".into();
                    }
                }
                Err(e) => self.status = e,
            }
            ctx.request_repaint();
        }
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        self.finish("closed")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use winit::platform::windows::EventLoopBuilderExtWindows;
    #[test]
    #[ignore = "opens an interactive eframe test window"]
    fn four_live_windows() {
        #[derive(Default)]
        struct Smoke {
            lab: Lab,
            frame: usize,
        }
        impl eframe::App for Smoke {
            fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
                let RawWindowHandle::Win32(w) = frame.window_handle().unwrap().as_raw() else {
                    unreachable!()
                };
                let hwnd = HWND(w.hwnd.get() as *mut _);
                self.frame += 1;
                ctx.request_repaint();
                if self.frame < 8 {
                    return;
                }
                let pos = (self.frame - 8) % 8;
                let slot = (self.frame - 8) / 8;
                if slot == 4 {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }
                self.lab.slot = slot;
                self.lab.test_start = pos == 0;
                self.lab.update(ctx, hwnd);
                let Some(a) = self.lab.active.as_ref() else {
                    panic!("slot {slot} frame {pos} {}", self.lab.status)
                };
                if pos == 7 {
                    let r = &a.run;
                    eprintln!(
                        "{} area {:?} owner {} ui {} monitor {:?} Hz",
                        r.mode, r.area, r.owner, r.ui, r.display
                    );
                    assert!(r.frames.iter().any(|f| f.stamp.load(Ordering::Acquire) > 0));
                    let run = self.lab.active.take().unwrap().stop("smoke");
                    let summary = run.summary();
                    let dir = run.save(&std::env::temp_dir(), &summary).unwrap();
                    let frames = csv::Reader::from_path(dir.join("frames.csv"))
                        .unwrap()
                        .records()
                        .collect::<Result<Vec<_>, _>>()
                        .unwrap();
                    assert_eq!(frames.len(), run.frames.len());
                    for file in ["summary", "samples", "batches", "frames"] {
                        std::fs::remove_file(dir.join(format!("{file}.csv"))).unwrap()
                    }
                    std::fs::remove_dir(dir).unwrap();
                }
            }
        }
        let options = eframe::NativeOptions {
            event_loop_builder: Some(Box::new(|b| {
                b.with_any_thread(true);
            })),
            viewport: ViewportBuilder::default().with_inner_size([1100., 820.]),
            ..Default::default()
        };
        eframe::run_native(
            "Tablet Bench window test",
            options,
            Box::new(|_| Ok(Box::<Smoke>::default())),
        )
        .unwrap();
    }
}
