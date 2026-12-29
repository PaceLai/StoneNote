use crate::{
    analysis::Stats,
    export,
    input::{self, Capture},
    sample::{Backend, PenSample},
    ui::*,
};
use eframe::egui::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;

#[derive(Default)]
struct Session {
    capture: Option<Capture>,
    samples: Vec<PenSample>,
    stats: Stats,
    start: u64,
    end: f64,
    hz: usize,
    errors: usize,
}
#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Mapping,
    Thread,
    Free,
    Buttons,
}
pub struct App {
    buttons: crate::buttons::Monitor,
    lab: crate::experiment::Lab,
    tab: Tab,
    mapping: crate::mapping::Lab,
    hwnd: HWND,
    backend: Backend,
    devices: Vec<String>,
    index: usize,
    run: Session,
    status: String,
}
impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let RawWindowHandle::Win32(w) = cc.window_handle()?.as_raw() else {
            return Err("需要 Windows".into());
        };
        let mut fonts = FontDefinitions::default();
        for file in ["msyh.ttc", "simhei.ttf", "simsun.ttc"] {
            if let Ok(bytes) = std::fs::read(format!("C:/Windows/Fonts/{file}")) {
                fonts
                    .font_data
                    .insert("zh".into(), FontData::from_owned(bytes).into());
                fonts
                    .families
                    .get_mut(&FontFamily::Proportional)
                    .unwrap()
                    .push("zh".into());
                break;
            }
        }
        cc.egui_ctx.set_fonts(fonts);
        cc.egui_ctx.set_visuals(Visuals::dark());
        Ok(Self {
            hwnd: HWND(w.hwnd.get() as *mut _),
            backend: Backend::PointerRaw,
            lab: Default::default(),
            tab: Tab::Mapping,
            buttons: Default::default(),
            mapping: Default::default(),
            devices: vec![],
            index: 0,
            run: Session::default(),
            status: String::new(),
        })
    }
    fn drain(&mut self) {
        let r = &mut self.run;
        let Some(c) = &r.capture else { return };
        for batch in c.rx.try_iter() {
            match batch {
                Ok(points) => {
                    for s in points {
                        r.stats.add(&s, r.samples.last(), r.start);
                        r.samples.push(s);
                    }
                }
                Err(e) => {
                    r.errors += 1;
                    self.status = e;
                }
            }
        }
        let t = input::now();
        r.end = (t.qpc - r.start) as f64 / t.hz as f64;
        r.hz = r.stats.freq.rate(r.end, false);
        if r.stats.rates.last().is_some_and(|p| p[1] != r.hz as f64) {
            r.stats.rates.push([r.end, r.hz as f64]);
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        TopBottomPanel::top("navigation")
            .exact_height(36.)
            .show(ctx, |ui| {
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    ui.strong("Tablet Bench");
                    ui.separator();
                    ui.add_enabled_ui(
                        !self.buttons.running()
                            && !self.lab.running()
                            && !self.mapping.running()
                            && self.run.capture.is_none(),
                        |ui| {
                            ui.selectable_value(&mut self.tab, Tab::Mapping, "坐标映射");
                            ui.selectable_value(&mut self.tab, Tab::Thread, "Pointer Raw 实验");
                            ui.selectable_value(&mut self.tab, Tab::Free, "自由测试");
                            ui.selectable_value(&mut self.tab, Tab::Buttons, "侧键监视");
                        },
                    );
                });
            });
        if self.tab == Tab::Mapping {
            self.mapping.update(ctx, self.hwnd);
            return;
        }
        if self.tab == Tab::Thread {
            self.lab.update(ctx, self.hwnd);
            return;
        }
        if self.tab == Tab::Buttons {
            self.buttons.update(ctx, self.hwnd);
            return;
        }
        self.drain();
        let active = self.run.capture.is_some();
        TopBottomPanel::top("controls").show(ctx, |ui| {
            ui.add_space(8.);
            ui.horizontal(|ui| {
                ui.heading("Tablet Bench");
                ui.separator();
                ui.label("输入接口");
                ui.add_enabled_ui(!active && self.run.samples.is_empty(), |ui| {
                    ComboBox::from_id_salt("input")
                        .selected_text(format!("{:?}", self.backend))
                        .show_ui(ui, |ui| {
                            for (b, name) in [
                                (Backend::Wintab, "Wintab"),
                                (Backend::Pointer, "Pointer"),
                                (Backend::PointerRaw, "Pointer Raw"),
                            ] {
                                if ui.selectable_value(&mut self.backend, b, name).clicked()
                                    && b == Backend::Wintab
                                {
                                    self.devices = input::devices().unwrap_or_default();
                                    self.index = 0;
                                }
                            }
                        });
                    if self.backend == Backend::Wintab && !self.devices.is_empty() {
                        ComboBox::from_id_salt("device")
                            .selected_text(&self.devices[self.index])
                            .show_ui(ui, |ui| {
                                for (i, label) in self.devices.iter().enumerate() {
                                    ui.selectable_value(&mut self.index, i, label);
                                }
                            })
                            .response
                            .on_hover_text("驱动报告的设备编号和标称包速率");
                    }
                });
                if ui
                    .add_enabled(
                        active || self.run.samples.is_empty(),
                        Button::new(if active { "停止" } else { "开始" }).min_size(vec2(68., 28.)),
                    )
                    .clicked()
                {
                    if active {
                        self.run.capture = None;
                    } else {
                        self.status.clear();
                        let start = input::now().qpc;
                        match Capture::start(self.hwnd, self.backend, self.index as u32) {
                            Ok(c) => {
                                self.run = Session {
                                    capture: Some(c),
                                    start,
                                    ..Default::default()
                                };
                            }
                            Err(e) => self.status = e,
                        }
                    }
                }
                if ui.button("重置").clicked() {
                    self.run = Session::default();
                    self.status.clear();
                }
                if ui
                    .add_enabled(
                        !active && !self.run.samples.is_empty(),
                        Button::new("导出 CSV"),
                    )
                    .clicked()
                {
                    self.status = match export::save(&self.run.samples) {
                        Ok(p) => format!("已保存 {}", p.display()),
                        Err(e) => format!("保存失败 {e}"),
                    };
                }
                ui.separator();
                if self.run.capture.is_some() {
                    ui.colored_label(Color32::LIGHT_GREEN, "采集中");
                } else if !self.run.samples.is_empty() {
                    ui.label("已停止");
                }
            });
            ui.add_space(8.);
        });
        let r = &self.run;
        let running = r.capture.is_some();
        if running {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        TopBottomPanel::bottom("plots").show(ctx, |ui| {
            ui.add_space(4.);
            charts::show(
                ui,
                "接收速率  /  Hz     ·     最近 10 秒",
                &r.stats.rates,
                r.end,
                320.,
                true,
            );
            charts::show(
                ui,
                "压感  /  接口原值",
                &r.stats.pressures,
                r.end,
                r.samples
                    .last()
                    .and_then(|s| s.pressure_max)
                    .unwrap_or(1)
                    .max(1) as f64,
                false,
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("读取错误 {}  |", r.errors));
                if !self.status.is_empty() {
                    ui.label(&self.status);
                } else {
                    ui.weak(match self.backend {
                        Backend::Wintab => "Wintab · 数位板单位 · 毫秒级延迟估计",
                        Backend::Pointer => {
                            "Pointer · HIMETRIC 坐标 · 压感由 Windows 归一化到 0–1024"
                        }
                        Backend::PointerRaw => "Pointer Raw · HID 逻辑单位 · 未提供的轴显示为 —",
                    });
                }
            });
            ui.add_space(4.);
        });
        SidePanel::right("metrics")
            .exact_width(252.)
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_space(8.);
                ScrollArea::vertical()
                    .show(ui, |ui| dashboard::draw(ui, &r.stats, &r.samples, r.hz));
            });
        CentralPanel::default().show(ctx, |ui| canvas::show(ui, &r.samples, running));
    }
}
