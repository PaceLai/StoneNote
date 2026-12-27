use super::*;
use crate::{input::probe, ui::canvas};
use eframe::egui::*;
use std::{path::PathBuf, sync::Arc, time::Duration};
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::GetForegroundWindow};

struct Active {
    probe: Probe,
    run: Run,
}
#[derive(Default)]
pub struct Lab {
    active: Option<Active>,
    unsaved: Option<Box<Run>>,
    dir: Option<PathBuf>,
    last: Vec<String>,
    status: String,
    note: String,
    mode: usize,
}
impl Lab {
    pub fn running(&self) -> bool {
        self.active.is_some()
    }
    fn store(&mut self, run: Run) {
        if run.batches.is_empty() {
            self.status = "未收到笔消息。请检查 Windows Ink，并在白区内移动笔。".into();
            return;
        }
        let analysis = run.analyze();
        self.last = analysis.lines(&run);
        match report::root().and_then(|root| run.save(&analysis, &root)) {
            Err(e) => {
                self.status = format!("保存失败，数据仍在内存中。{e}");
                self.unsaved = Some(Box::new(run));
            }
            Ok(dir) => {
                self.status = format!(
                    "已保存 · {}  |  {} 点  |  矩形变化 {} 次  |  矩形缺失 {} 批  |  读取失败 {} 批",
                    run.reason,
                    run.samples.len(),
                    analysis.changes,
                    run.rect_errors,
                    run.errors
                );
                self.dir = Some(dir);
            }
        }
    }
    fn finish(&mut self, reason: &str) {
        if let Some(mut a) = self.active.take() {
            a.probe.stop();
            a.run.drain(&a.probe);
            a.run.end = now().qpc;
            a.run.reason = reason.into();
            self.store(a.run);
        }
    }
    fn controls(&mut self, ui: &mut Ui) -> (bool, bool) {
        let running = self.running();
        let (mut start, mut stop) = (false, false);
        ui.horizontal(|ui| {
            if running {
                stop = ui
                    .add_sized([124., 28.], Button::new("停止并保存  Esc"))
                    .clicked();
            } else if self.unsaved.is_some() {
                if ui.button("重试保存").clicked() {
                    let r = self.unsaved.take().unwrap();
                    self.store(*r);
                }
            } else {
                start = ui.add_sized([124., 28.], Button::new("开始采集")).clicked();
            }
            ui.separator();
            let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5];
            for (i, key) in keys.into_iter().enumerate() {
                let pressed = running && ui.input(|v| v.key_pressed(key));
                if (ui
                    .selectable_label(self.mode == i, format!("{}  {}", i + 1, NAMES[i]))
                    .clicked()
                    || pressed)
                    && self.mode != i
                {
                    self.mode = i;
                    if let Some(a) = &mut self.active {
                        a.run.mark(i)
                    }
                }
            }
        });
        ui.add_space(4.);
        ui.label(TIPS[self.mode]);
        if let Some(a) = &self.active {
            let [hover, ink] = a.run.counts.last().copied().unwrap();
            let r = &a.run;
            let time = (now().qpc - r.marks.last().unwrap().recv_qpc) as f64 / r.hz as f64;
            ui.label(format!("第 {} 段    {time:.1} 秒    接触 {ink}    悬停 {hover}    读错 {} 批    矩形缺失 {} 批",r.marks.len(),r.errors,r.rect_errors));
            if let Some(b) = r.batches.last() {
                match b.rects {
                    Some(Ok(rect)) => {
                        ui.monospace(format!(
                            "Device {:?}   Screen {:?}",
                            rect.device, rect.display
                        ));
                    }
                    _ => {
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            b.error.as_deref().unwrap_or("映射矩形读取失败"),
                        );
                    }
                }
            } else {
                ui.weak("等待画布内的笔输入。");
            }
        } else {
            ui.horizontal(|ui| {
                ui.label("设备与环境");
                ui.add(
                    TextEdit::singleline(&mut self.note)
                        .desired_width(540.)
                        .hint_text("可选：板型、驱动版本、连接方式、显示器及缩放比例"),
                );
            });
            ui.weak("按键只标记阶段，不改变驱动。开始后请保持窗口位置、大小及焦点不变。");
        }
        (start, stop)
    }
    fn result(&self, ui: &mut Ui) {
        ui.add_space(8.);
        ui.heading("坐标映射  /  普通与精确模式");
        ui.add_space(6.);
        ui.label("1   普通模式开始，在白区内画宽而高的 8 字约 5 秒。");
        ui.label("4   抬笔保持悬停，按 4，再切换驱动精确模式，缓慢移动笔尖。");
        ui.label("2   确认精确模式后按 2，重复画 8 字。移区可再按 4，移好后按 3。");
        ui.label("4 → 1   切回普通模式，再测一次。按 Esc 保存。5 用于自定义映射。");
        ui.separator();
        if !self.status.is_empty() {
            ui.colored_label(
                if self.dir.is_some() {
                    Color32::LIGHT_GREEN
                } else {
                    Color32::LIGHT_RED
                },
                &self.status,
            );
        }
        if let Some(dir) = &self.dir
            && ui
                .link(format!("打开结果目录   {}", dir.display()))
                .clicked()
        {
            let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
        }
        if self.last.is_empty() {
            return;
        }
        ui.separator();
        ui.label("每组为 HID / HIMETRIC，显示与系统像素的 P99 偏差 px（预测覆盖率）。");
        ui.weak("普通基准用首段 A 的前半接触点校准。— 表示缺少数据。详细结果见 summary.csv。");
        ScrollArea::vertical().show(ui, |ui| {
            for pair in self.last.chunks(3) {
                ui.add_space(5.);
                ui.strong(&pair[0]);
                ui.label(&pair[1]);
                ui.weak(&pair[2]);
                ui.separator();
            }
        });
    }
    pub fn update(&mut self, ctx: &Context, hwnd: HWND) {
        if let Some(a) = &mut self.active {
            a.run.drain(&a.probe);
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        let (start, stop) = TopBottomPanel::top("map_controls")
            .exact_height(116.)
            .show(ctx, |ui| {
                ui.add_space(6.);
                self.controls(ui)
            })
            .inner;
        if !self.running() && !start {
            CentralPanel::default().show(ctx, |ui| self.result(ui));
            return;
        }
        let scale = ctx.pixels_per_point();
        let area = CentralPanel::default()
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap().shrink(4.);
                let local = [rect.left(), rect.top(), rect.width(), rect.height()]
                    .map(|x| (x * scale).round() as i32);
                let points = self.active.as_ref().map_or(&[][..], |a| {
                    let r = &a.run;
                    let from = r
                        .samples
                        .len()
                        .saturating_sub(r.counts.last().unwrap().iter().sum::<usize>().min(3500));
                    &r.samples[from..]
                });
                canvas::show_offset(
                    ui,
                    points,
                    true,
                    vec2(local[0] as f32, local[1] as f32) / scale,
                );
                probe::screen_area(hwnd, local)
            })
            .inner;
        if let Some(a) = &self.active {
            let reason = if stop || ctx.input(|i| i.key_pressed(Key::Escape)) {
                Some("手动停止")
            } else if unsafe { GetForegroundWindow() } != hwnd {
                Some("窗口失焦")
            } else if area != a.run.area || scale != a.run.dpi {
                Some("窗口变化")
            } else if now().qpc - a.run.start >= 180 * a.run.hz {
                Some("达到 180 秒")
            } else {
                None
            };
            if let Some(reason) = reason {
                self.finish(reason);
                ctx.request_repaint();
            }
        } else if start {
            self.last.clear();
            self.dir = None;
            let run = Run::new(area, scale, self.note.clone(), self.mode);
            let wake = ctx.clone();
            match Probe::mapping(area, Arc::new(move || wake.request_repaint())) {
                Ok(probe) => self.active = Some(Active { probe, run }),
                Err(e) => self.status = e,
            }
            ctx.request_repaint();
        }
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        self.finish("窗口关闭");
    }
}
