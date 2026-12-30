mod fixture;
mod fonts;
mod gpu;
mod navigation;
mod raster;

use hayro::hayro_syntax::Pdf;
use raster::{EDGE, Raster, TILE, compare};
use std::{
    error::Error,
    fs,
    path::Path,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn stats(v: &mut [Duration]) -> String {
    v.sort_unstable();
    let ms = |p: usize| v[(v.len() * p).div_ceil(100) - 1].as_secs_f64() * 1000.;
    format!(
        "p50_ms={:.3} p95_ms={:.3} max_ms={:.3}",
        ms(50),
        ms(95),
        ms(100)
    )
}

fn save(dir: &Path, name: &str, [w, h]: [usize; 2], bytes: &[u8]) -> Result<()> {
    fs::create_dir_all(dir)?;
    let f = fs::File::create_new(dir.join(format!("{name}.png")))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(bytes)?;
    writer.finish()?;
    Ok(())
}

fn bench(page: &Raster<'_>, rounds: usize, dir: Option<&Path>) -> Result<()> {
    let [w, h] = page.size();
    let mut reference = vec![0; w * h * 4];
    let mut buf = reference.clone();
    let start = Instant::now();
    page.draw(EDGE, &mut reference);
    println!(
        "size={w}x{h} cold_full_ms={:.3}",
        start.elapsed().as_secs_f64() * 1000.
    );
    if let Some(dir) = dir {
        save(dir, "whole", [w, h], &reference)?;
    }
    let modes = [("whole", EDGE), ("single", TILE), ("merged", TILE * 2)];
    for (name, step) in modes.into_iter().skip(1) {
        page.draw(step, &mut buf);
        println!("{name} {:?}", compare(&reference, &buf, [w, h], step));
        if let Some(dir) = dir {
            save(dir, name, [w, h], &buf)?;
        }
    }
    let mut times = [vec![], vec![], vec![]];
    for round in 0..rounds {
        for slot in 0..3 {
            let i = (slot + round) % 3;
            let start = Instant::now();
            page.draw(modes[i].1, &mut buf);
            times[i].push(start.elapsed());
            std::hint::black_box(&buf);
        }
    }
    for ((name, step), mut values) in modes.into_iter().zip(times) {
        println!(
            "{name} calls={} rounds={rounds} {}",
            w.div_ceil(step) * h.div_ceil(step),
            stats(&mut values)
        );
    }
    Ok(())
}

fn sweep(pdf: &Pdf, settings: hayro::hayro_interpret::InterpreterSettings) {
    let mut changed = [0; 2];
    let mut worst = [0; 2];
    let mut warnings = 0;
    for (i, p) in pdf.pages().iter().enumerate() {
        let page = Raster::new(p, settings.clone());
        let [w, h] = page.size();
        let mut a = vec![0; w * h * 4];
        let mut b = a.clone();
        page.draw(EDGE, &mut a);
        for (k, step) in [TILE, 2 * TILE].into_iter().enumerate() {
            page.draw(step, &mut b);
            let diff = compare(&a, &b, [w, h], step);
            if diff.changed > 0 {
                println!("page={} step={step} {diff:?}", i + 1);
                changed[k] += 1;
                worst[k] = worst[k].max(diff.max);
            }
        }
        warnings += page.warnings();
    }
    println!(
        "pages={} changed_pages_512_1024={changed:?} max_delta_512_1024={worst:?} warning_events={warnings}",
        pdf.pages().len()
    );
}

const USAGE: &str = "media-bench fonts [NEW_DIR]\nmedia-bench [--system-fonts] <cpu|nav|gpu|sweep> <zh|text|vector|rotated|FILE.pdf> [PAGE=1] [ROUNDS] [NEW_PNG_DIR for cpu]";
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() || args[0] == "--help" {
        println!("{USAGE}");
        return Ok(());
    }
    if args[0] == "fonts" && args.len() <= 2 {
        return fonts::benchmark(args.get(1).map(Path::new));
    }
    let system = args[0] == "--system-fonts";
    let args = &args[usize::from(system)..];
    let mode = args.first().ok_or(USAGE)?.as_str();
    if !(2..=5).contains(&args.len())
        || !matches!(mode, "cpu" | "nav" | "gpu" | "sweep")
        || (mode == "sweep" && args.len() != 2)
        || (mode == "nav" && args.len() > 3)
        || (mode == "gpu" && args.len() > 4)
    {
        return Err(USAGE.into());
    }
    let idx = args
        .get(2)
        .map_or(Ok(1), |s| s.parse::<usize>())?
        .checked_sub(1)
        .ok_or("page numbers start at 1")?;
    let rounds = args
        .get(3)
        .map_or(Ok(if mode == "gpu" { 240 } else { 20 }), |s| {
            s.parse::<usize>()
        })?;
    if !(1..=10000).contains(&rounds) {
        return Err("rounds must be 1..=10000".into());
    }
    let bytes = match fixture::sample(&args[1]) {
        Some(data) => data,
        None => fs::read(&args[1])?,
    };
    let bytes = std::sync::Arc::new(bytes);
    let start = Instant::now();
    let pdf = Pdf::new(bytes.clone())?;
    let selected = pdf.pages().get(idx).ok_or("page outside document")?;
    println!(
        "page={}/{} parse_ms={:.3}",
        idx + 1,
        pdf.pages().len(),
        start.elapsed().as_secs_f64() * 1000.
    );
    let mut settings = if system {
        if std::env::var_os("STONENOTE_BENCH_ZH_FONT").is_some() {
            return Err("Unset STONENOTE_BENCH_ZH_FONT before using --system-fonts".into());
        }
        Default::default()
    } else {
        raster::settings()?
    };
    if system {
        fonts::attach(&mut settings);
    }
    if mode == "sweep" {
        sweep(&pdf, settings);
        return Ok(());
    }
    let page = Raster::new(selected, settings.clone());
    match mode {
        "cpu" => bench(&page, rounds, args.get(4).map(Path::new))?,
        "nav" => navigation::run(&page),
        "gpu" => gpu::run(&page, bytes, idx, rounds, settings)?,
        _ => unreachable!(),
    }
    if mode != "gpu" {
        println!("warning_events={}", page.warnings());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotated_crop_matches_whole_and_is_not_blank() {
        let pdf = Pdf::new(fixture::sample("rotated").unwrap()).unwrap();
        let r = Raster::new(&pdf.pages()[0], Default::default());
        assert_eq!(r.size(), [1902, 2048]);
        let mut a = vec![0; 1902 * 2048 * 4];
        let mut b = a.clone();
        r.draw(EDGE, &mut a);
        assert!(a.as_chunks::<4>().0.contains(&[255, 0, 0, 255]));
        for step in [TILE, 2 * TILE] {
            r.draw(step, &mut b);
            assert_eq!(compare(&a, &b, r.size(), step).over_one, 0);
        }
    }
    #[test]
    fn diff_counts_pixels_and_internal_seams() {
        let a = vec![0; 16 * 4];
        let mut b = a.clone();
        b[0] = 8;
        b[7 * 4] = 9;
        b[7 * 4 + 1] = 5;
        b[15 * 4] = 1;
        let d = compare(&a, &b, [16, 1], 8);
        assert_eq!(
            (d.changed, d.over_one, d.seam_over_one, d.max),
            (3, 2, 1, 9)
        );
    }
}
