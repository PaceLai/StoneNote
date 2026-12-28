mod gpu;
mod scene;
use gpu::{Frame, Gpu, Mode, Plan};
use scene::Scene;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    time::Instant,
};
use wgpu::*;

fn buffer(g: &Gpu, size: u64, usage: BufferUsages) -> Buffer {
    g.d.create_buffer(&BufferDescriptor {
        label: None,
        size,
        usage,
        mapped_at_creation: false,
    })
}
fn read(g: &Gpu, b: &Buffer) -> Vec<u8> {
    let s = b.slice(..);
    s.map_async(MapMode::Read, |r| r.unwrap());
    g.sync();
    let bytes = s.get_mapped_range().unwrap().to_vec();
    b.unmap();
    bytes
}
fn snapshot(f: &Frame) -> Vec<u8> {
    let [w, h] = f.scene.size;
    assert_eq!(w * 4 % 256, 0);
    let b = buffer(
        f.gpu,
        u64::from(w * h * 4),
        BufferUsages::COPY_DST | BufferUsages::MAP_READ,
    );
    let mut e = f.gpu.d.create_command_encoder(&Default::default());
    e.copy_texture_to_buffer(
        f.target.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &b,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: None,
            },
        },
        f.target.size(),
    );
    f.gpu.q.submit([e.finish()]);
    read(f.gpu, &b)
}

fn difference(a: &[u8], b: &[u8]) -> (u8, usize) {
    assert_eq!(a.len(), b.len());
    let mut max = 0;
    let mut count = 0;
    for (aa, bb) in a.iter().zip(b) {
        let diff = aa.abs_diff(*bb);
        max = max.max(diff);
        count += usize::from(diff > 1);
    }
    (max, count)
}

fn diagnostic(g: &Gpu, out: &Path) {
    let mut s = Scene::diagnostic();
    let [w, h] = s.size;
    let tex = g.texture(s.size, false);
    let view = tex.create_view(&Default::default());
    let rows = g.vertex(bytemuck::cast_slice(&s.rows));
    let render = |s: &Scene, mode| {
        let f = Frame {
            gpu: g,
            scene: s,
            target: &tex,
            view: &view,
            rows: &rows,
        };
        let plan = Plan::new(g, s, mode);
        let mut e = g.d.create_command_encoder(&Default::default());
        let n = s.strokes.last().unwrap().segments.len() as u32;
        plan.prepare(&f, &mut e, n - 1);
        plan.encode(&f, &mut e, n);
        g.q.submit([e.finish()]);
        snapshot(&f)
    };
    let mut reference = vec![];
    let mut outputs = vec![];
    for mode in [
        Mode::ColorMin,
        Mode::Alpha,
        Mode::Serial,
        Mode::Atlas,
        Mode::Live,
    ] {
        let image = render(&s, mode);
        let pixel = |x: usize, y: usize| -> [u8; 3] {
            let k = (w as usize * y + x) * 4;
            image[k..k + 3].try_into().unwrap()
        };
        let probes = [
            pixel(64, 96),
            pixel(192, 96),
            pixel(320, 96),
            pixel(448, 96),
            pixel(576, 57),
            pixel(576, 103),
            pixel(704, 65),
            pixel(704, 127),
        ];
        println!("{mode:?} {probes:?}");
        match mode {
            Mode::ColorMin => assert_eq!(probes[0], [0; 3]),
            Mode::Alpha => assert!(probes[5][0] < 10),
            _ => {
                let expected = [
                    [0, 0, 255],
                    [255, 0, 0],
                    [179, 224, 255],
                    [125, 203, 255],
                    [179, 224, 255],
                    [179, 224, 255],
                    [166, 146, 0],
                    [0; 3],
                ];
                for (a, b) in probes.into_iter().zip(expected) {
                    assert!(difference(&a, &b).0 <= 2, "{a:?} != {b:?}");
                }
                if mode == Mode::Serial {
                    reference = image.clone();
                }
                assert!(difference(&reference, &image).0 <= 1);
                assert_eq!(probes[4], probes[5]);
                for dy in 0..42 {
                    for x in 552..600 {
                        assert_eq!(pixel(x, 36 + dy), pixel(x, 82 + dy));
                    }
                }
            }
        }
        if matches!(mode, Mode::ColorMin | Mode::Alpha | Mode::Atlas) {
            outputs.extend(image);
        }
    }
    for stroke in &mut s.strokes {
        stroke.color = scene::DARK;
        stroke.multiply = false;
    }
    let mono = render(&s, Mode::Mono);
    let mask = render(&s, Mode::Atlas);
    let delta = difference(&mono, &mask);
    println!("black including thin edges (max,channels>1) {delta:?}");
    // Min takes one maximum across all strokes. Verify that any larger
    // discrepancy is confined to pixels covered by two or more strokes.
    let mut touches = vec![0; mono.len() / 4];
    let mut single_max = 0;
    let n = s.strokes.len();
    for stroke in s.strokes {
        let isolated = Scene {
            size: s.size,
            strokes: vec![stroke],
            rows: vec![],
        };
        let ink = render(&isolated, Mode::Mono);
        let composed = render(&isolated, Mode::Atlas);
        single_max = single_max.max(difference(&ink, &composed).0);
        for (counter, pixel) in touches.iter_mut().zip(ink.as_chunks::<4>().0.iter()) {
            *counter += u8::from(pixel[0] < 255);
        }
    }
    assert!(single_max <= 1);
    let mut changed = 0;
    for ((a, b), hits) in mono
        .as_chunks::<4>()
        .0
        .iter()
        .zip(mask.as_chunks::<4>().0.iter())
        .zip(touches)
    {
        if difference(a, b).0 > 1 {
            assert!(hits >= 2);
            changed += 1;
        }
    }
    println!(
        "{n} isolated strokes max delta {single_max}, {changed} overlap pixels with delta > 1"
    );
    let mut encoder =
        png::Encoder::new(File::create(out.join("comparison.png")).unwrap(), w, h * 3);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&outputs)
        .unwrap();
}

struct Timer {
    queries: QuerySet,
    resolved: Buffer,
    staging: Buffer,
}

impl Timer {
    fn new(g: &Gpu) -> Self {
        Self {
            queries: g.d.create_query_set(&QuerySetDescriptor {
                label: None,
                ty: QueryType::Timestamp,
                count: 2,
            }),
            resolved: buffer(g, 16, BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC),
            staging: buffer(g, 16, BufferUsages::COPY_DST | BufferUsages::MAP_READ),
        }
    }
    fn measure(&self, g: &Gpu, draw: impl FnOnce(&mut CommandEncoder)) -> (f64, f64) {
        let start = Instant::now();
        let mut e = g.d.create_command_encoder(&Default::default());
        e.write_timestamp(&self.queries, 0);
        draw(&mut e);
        e.write_timestamp(&self.queries, 1);
        e.resolve_query_set(&self.queries, 0..2, &self.resolved, 0);
        e.copy_buffer_to_buffer(&self.resolved, 0, &self.staging, 0, 16);
        g.q.submit([e.finish()]);
        let cpu = start.elapsed().as_secs_f64() * 1000.;
        let t = read(g, &self.staging);
        let a = u64::from_ne_bytes(t[..8].try_into().unwrap());
        let b = u64::from_ne_bytes(t[8..].try_into().unwrap());
        assert!(b > a);
        (
            cpu,
            (b - a) as f64 * f64::from(g.q.get_timestamp_period()) / 1e6,
        )
    }
}

fn quantiles(mut a: Vec<f64>) -> (f64, f64) {
    a.sort_by(f64::total_cmp);
    (a[a.len() / 2 - 1], a[(a.len() * 95).div_ceil(100) - 1])
}

fn bench(g: &Gpu, s: &Scene, label: &str, table: &mut File, raw: &mut File) {
    let target = g.texture(s.size, false);
    let view = target.create_view(&Default::default());
    let rows = g.vertex(bytemuck::cast_slice(&s.rows));
    let f = Frame {
        gpu: g,
        scene: s,
        target: &target,
        view: &view,
        rows: &rows,
    };
    let timer = Timer::new(g);
    let mut reference = Vec::new();
    let mut middle = Vec::new();
    for mode in [
        Mode::Mono,
        Mode::Alpha,
        Mode::Serial,
        Mode::Atlas,
        Mode::Live,
    ] {
        g.sync();
        let base = g.allocated();
        let plan = Plan::new(g, s, mode);
        let bytes = g.allocated().saturating_sub(base);
        let mut cpu = vec![];
        let mut gpu = vec![];
        let mut max_delta = 0;
        let mut count = 0;
        if mode == Mode::Live {
            timer.measure(g, |e| plan.prepare(&f, e, 40));
        }
        for end in 41..=96 {
            let (c, t) = timer.measure(g, |e| plan.encode(&f, e, end));
            if end > 48 {
                writeln!(raw, "{label},{mode:?},{end},{c:.6},{t:.6}").unwrap();
                cpu.push(c);
                gpu.push(t);
            }
            if (end == 48 || end == 96) && matches!(mode, Mode::Serial | Mode::Atlas | Mode::Live) {
                let result = snapshot(&f);
                let expected = if end == 48 {
                    &mut middle
                } else {
                    &mut reference
                };
                if mode == Mode::Serial {
                    *expected = result;
                } else {
                    let (delta, n) = difference(expected, &result);
                    max_delta = max_delta.max(delta);
                    count += n;
                }
            }
        }
        let (c50, c95) = quantiles(cpu);
        let (g50, g95) = quantiles(gpu);
        let pages = if mode == Mode::Live {
            1
        } else {
            plan.pages.len()
        };
        let line = format!(
            "{label},{mode:?},{pages},{c50:.5},{c95:.5},{g50:.5},{g95:.5},{bytes},{max_delta},{count}"
        );
        assert_eq!(count, 0, "{line}");
        println!("{line}");
        writeln!(table, "{line}").unwrap();
    }
}

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "dx12".into());
    let backend = match name.as_str() {
        "dx12" => Backends::DX12,
        "vulkan" => Backends::VULKAN,
        _ => panic!("dx12 or vulkan"),
    };
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("results")
        .join(name);
    fs::create_dir_all(&out).unwrap();
    let g = Gpu::new(backend);
    diagnostic(&g, &out);

    let mut table = File::create(out.join("summary.csv")).unwrap();
    let mut raw = File::create(out.join("frames.csv")).unwrap();
    writeln!(table,"case,mode,pages,cpu50_ms,cpu95_ms,gpu50_ms,gpu95_ms,plan_alloc_bytes,max_delta,channels_gt_1").unwrap();
    writeln!(raw, "case,mode,end,cpu_ms,gpu_ms").unwrap();
    for (label, size, n, dense) in [
        ("1080p-100", [1920, 1080], 100, false),
        ("1080p-1000", [1920, 1080], 1000, false),
        ("1080p-wide-100", [1920, 1080], 100, true),
        ("4k-1000", [3840, 2160], 1000, false),
    ] {
        bench(
            &g,
            &Scene::writing(size, n, dense),
            label,
            &mut table,
            &mut raw,
        );
    }
}
