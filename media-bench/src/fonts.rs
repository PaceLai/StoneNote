//! Optional local CID font resolver for the benchmark. Keep embedded and
//! standard PDF fonts on Hayro's original path.
use crate::fixture;
use fontique::{
    Attributes, Collection, FallbackKey, FontStyle, FontWeight, Language, QueryStatus, Script,
    SourceCache,
};
use hayro::hayro_interpret::{
    InterpreterSettings,
    font::{FallbackFontQuery, FontData, FontQuery},
    hayro_cmap::CidFamily,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};

type Face = (FontData, u32);

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Request {
    names: Vec<String>,
    traditional: bool,
    serif: bool,
    weight: u32,
    italic: bool,
}

impl Request {
    fn from_pdf(f: &FallbackFontQuery) -> Option<Self> {
        let traditional = match f.character_collection.as_ref()?.family {
            CidFamily::AdobeGB1 => false,
            CidFamily::AdobeCNS1 => true,
            _ => return None,
        };
        let mut names = Vec::new();
        for name in [&f.post_script_name, &f.font_name, &f.font_family]
            .into_iter()
            .flatten()
        {
            if !name.is_empty() && !names.contains(name) {
                names.push(name.clone());
            }
        }
        let weight = f.font_weight.clamp(1, 1000);
        Some(Self {
            names,
            traditional,
            serif: f.is_serif,
            weight: if f.is_bold { weight.max(700) } else { weight },
            italic: f.is_italic,
        })
    }
    fn candidates(&self) -> Vec<&str> {
        let mut names: Vec<_> = self.names.iter().map(String::as_str).collect();
        let mut serif = self.serif;
        for name in &self.names {
            let compact = name.to_ascii_lowercase().replace([' ', '-', '_'], "");
            let base = compact
                .strip_suffix("bold")
                .or_else(|| compact.strip_suffix("regular"))
                .unwrap_or(&compact);
            if self.traditional {
                if matches!(base, "simsun" | "songti" | "stsong" | "宋体" | "宋體") {
                    serif = true;
                }
                continue;
            }
            match base {
                "simsun" | "songti" | "stsong" | "宋体" | "宋體" => {
                    serif = true;
                    names.extend(["SimSun", "Songti SC"]);
                }
                "nsimsun" | "新宋体" => {
                    serif = true;
                    names.extend(["NSimSun", "SimSun"]);
                }
                "heiti" | "simhei" | "黑体" => names.extend(["SimHei", "Heiti SC"]),
                "kaiti" | "kaitigb2312" | "楷体" | "楷体gb2312" => {
                    serif = true;
                    names.extend(["KaiTi", "Kaiti SC"]);
                }
                "microsoftyahei" | "微软雅黑" => names.push("Microsoft YaHei"),
                _ => {}
            }
        }
        let defaults: &[&str] = match (self.traditional, serif) {
            (false, true) => &["Noto Serif CJK SC", "Songti SC", "SimSun"],
            (false, false) => &[
                "Noto Sans CJK SC",
                "PingFang SC",
                "Microsoft YaHei",
                "SimHei",
            ],
            (true, true) => &["Noto Serif CJK TC", "Songti TC", "PMingLiU"],
            (true, false) => &["Noto Sans CJK TC", "PingFang TC", "Microsoft JhengHei"],
        };
        names.extend_from_slice(defaults);
        names
    }
}

#[derive(Default)]
pub struct Resolver {
    library: Option<Collection>,
    sources: SourceCache,
    matches: HashMap<Request, Option<Face>>,
    hits: usize,
    misses: usize,
}
impl Resolver {
    fn init(&mut self) -> &mut Collection {
        self.library.get_or_insert_with(|| {
            let t = Instant::now();
            let mut collection = Collection::new(Default::default());
            let count = collection.family_names().count();
            println!(
                "system_families={count} init_ms={:.3}",
                t.elapsed().as_secs_f64() * 1000.
            );
            collection
        })
    }

    fn resolve(&mut self, key: Request) -> Option<Face> {
        if let Some(found) = self.matches.get(&key) {
            self.hits += 1;
            return found.clone();
        }
        self.misses += 1;
        self.init();
        let start = Instant::now();
        let library = self.library.as_mut().unwrap();
        let lang = Language::parse(if key.traditional { "zh-TW" } else { "zh-CN" }).unwrap();
        let mut query = library.query(&mut self.sources);
        query.set_families(key.candidates());
        query.set_attributes(Attributes {
            weight: FontWeight::new(key.weight as f32),
            style: if key.italic {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
            ..Default::default()
        });
        query.set_fallbacks(FallbackKey::new(Script::from_bytes(*b"Hani"), Some(&lang)));
        let mut best = None;
        let mut skipped = 0;
        query.matches_with(|font| {
            if let Some(map) = font.charmap() {
                // A guard against a Latin-only match. The callback does not
                // supply the actual text, so this is not full coverage proof.
                let probe = if key.traditional {
                    "中文學"
                } else {
                    "中文学"
                };
                if probe.chars().all(|c| map.map(c).is_some_and(|id| id != 0)) {
                    best = Some(font.clone());
                    return QueryStatus::Stop;
                }
            }
            skipped += 1;
            QueryStatus::Continue
        });
        drop(query);
        let elapsed = start.elapsed();
        let face = best.map(|font| {
            let family = library.family(font.family.0).unwrap();
            let weight = family.fonts()[font.family.1].weight().value();
            let map = font.charmap().unwrap();
            let missing: String = fixture::PROBE
                .chars()
                .filter(|&c| map.map(c).unwrap_or(0) == 0)
                .collect();
            println!(
                "request={:?} selected={:?} weight={weight} index={} rejected={skipped} \
                 probe_missing={missing:?} lookup_us={:.1}",
                key.names,
                family.name(),
                font.index,
                elapsed.as_secs_f64() * 1e6
            );
            (Arc::new(font.blob) as FontData, font.index)
        });
        if face.is_none() {
            eprintln!("No Chinese match for {:?}. Using Hayro default.", key.names);
        }
        // Bound retained lookup entries. A PDF's own cache can outlive these.
        if self.matches.len() >= 64 {
            self.matches.clear();
        }
        self.sources.prune(8, true);
        self.matches.insert(key, face.clone());
        face
    }
}

pub fn attach(settings: &mut InterpreterSettings) -> Arc<Mutex<Resolver>> {
    let resolver = Arc::new(Mutex::new(Resolver::default()));
    let shared = resolver.clone();
    let default = settings.font_resolver.clone();
    settings.font_resolver = Arc::new(move |query| {
        if let FontQuery::Fallback(f) = query
            && let Some(key) = Request::from_pdf(f)
            && let Some(face) = shared.lock().unwrap().resolve(key)
        {
            return Some(face);
        }
        default(query)
    });
    resolver
}

#[cfg(windows)]
fn memory(stage: &str) {
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::GetCurrentProcess,
    };
    let mut info = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&info) as u32;
    // SAFETY: GetProcessMemoryInfo accepts the extended struct via its common
    // prefix and uses the supplied byte size. The output lives through the call.
    if unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut info).cast(), size) } != 0 {
        println!(
            "stage={stage} working_kib={} private_kib={}",
            info.WorkingSetSize / 1024,
            info.PrivateUsage / 1024
        );
    }
}
#[cfg(not(windows))]
fn memory(stage: &str) {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status")
        && let Some(line) = status.lines().find(|l| l.starts_with("VmRSS:"))
    {
        println!("stage={stage} {line}");
    }
}

pub fn benchmark(dir: Option<&std::path::Path>) -> crate::Result<()> {
    use crate::raster::Raster;
    let data = fixture::sample("zh").unwrap();
    let pdf = hayro::hayro_syntax::Pdf::new(data.clone())?;
    let mut settings = InterpreterSettings::default();
    let resolver = attach(&mut settings);
    memory("before");
    resolver.lock().unwrap().init();
    memory("index");
    let mut previous = None;
    for (name, config) in [
        ("auto", settings.clone()),
        ("warm", settings),
        ("default", InterpreterSettings::default()),
    ] {
        let page = Raster::new(&pdf.pages()[0], config);
        let [w, h] = page.size();
        let mut bytes = vec![0; w * h * 4];
        let start = Instant::now();
        page.draw(crate::raster::EDGE, &mut bytes);
        let ms = start.elapsed().as_secs_f64() * 1000.;
        let stats = resolver.lock().unwrap();
        println!(
            "{name} draw_ms={ms:.3} cumulative_hits={} cumulative_misses={} warnings={}",
            stats.hits,
            stats.misses,
            page.warnings()
        );
        drop(stats);
        memory(name);
        if name == "warm" {
            if previous.take().as_ref() != Some(&bytes) {
                return Err("cached image differs".into());
            }
            continue;
        }
        if let Some(dir) = dir {
            crate::save(dir, name, [w, h], &bytes)?;
        }
        report_cells(&bytes, w, name);
        if name == "auto" {
            previous = Some(bytes);
        }
    }
    if let Some(dir) = dir {
        use std::io::Write;
        std::fs::File::create_new(dir.join("zh.pdf"))?.write_all(&data)?;
    }
    let mut stats = resolver.lock().unwrap();
    let keys: Vec<_> = stats.matches.keys().cloned().collect();
    if !keys.is_empty() {
        let count = keys.len() * 1000;
        let start = Instant::now();
        for _ in 0..1000 {
            for k in &keys {
                std::hint::black_box(stats.resolve(k.clone()));
            }
        }
        println!(
            "cached_queries={count} mean_ns={:.1}",
            start.elapsed().as_nanos() as f64 / count as f64
        );
    }
    Ok(())
}

fn report_cells(bytes: &[u8], width: usize, mode: &str) {
    let px = |v: usize| v * width / fixture::WIDTH;
    for (row, name) in fixture::NAMES.iter().enumerate() {
        let mut blanks = String::new();
        for (col, ch) in fixture::PROBE.chars().enumerate() {
            let x = fixture::LEFT + col * fixture::CELL;
            let y = row * fixture::ROW;
            let drawn = (px(y + 4)..px(y + 54)).any(|r| {
                let base = r * width;
                bytes[(base + px(x + 2)) * 4..(base + px(x + fixture::CELL - 2)) * 4]
                    .iter()
                    .any(|v| *v < 192)
            });
            if !drawn {
                blanks.push(ch);
            }
        }
        println!("{mode} row={name} blank_cells={blanks:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hayro::hayro_interpret::{font::StandardFont, hayro_cmap::CharacterCollection};

    fn query(family: CidFamily, name: &str) -> FallbackFontQuery {
        FallbackFontQuery {
            post_script_name: Some(name.into()),
            character_collection: Some(CharacterCollection {
                family,
                supplement: 5,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn non_chinese_queries_do_not_initialize_fontique() {
        let mut settings = InterpreterSettings::default();
        let resolver = attach(&mut settings);
        for f in [
            FontQuery::Standard(StandardFont::Helvetica),
            FontQuery::Fallback(query(CidFamily::AdobeJapan1, "Arial")),
            FontQuery::Fallback(FallbackFontQuery::default()),
        ] {
            assert!((settings.font_resolver)(&f).is_some());
        }
        assert!(resolver.lock().unwrap().library.is_none());
    }

    #[test]
    fn cache_separates_locale_and_style_and_preserves_ttc_index() {
        let f = query(CidFamily::AdobeGB1, "MicrosoftYaHei");
        let normal = Request::from_pdf(&f).unwrap();
        let mut bold = f.clone();
        bold.is_bold = true;
        let bold = Request::from_pdf(&bold).unwrap();
        assert_eq!(bold.weight, 700);
        assert_eq!(normal.candidates()[1], "Microsoft YaHei");
        let tc = Request::from_pdf(&query(CidFamily::AdobeCNS1, "MicrosoftYaHei")).unwrap();
        assert!(tc.candidates().contains(&"PingFang TC"));
        let mut resolver = Resolver::default();
        resolver
            .matches
            .insert(normal.clone(), Some((Arc::new(vec![1u8]), 1)));
        assert!(!resolver.matches.contains_key(&tc));
        assert!(!resolver.matches.contains_key(&bold));
        assert_eq!(resolver.resolve(normal).unwrap().1, 1);
        assert_eq!((resolver.hits, resolver.misses), (1, 0));
    }

    #[test]
    fn missing_font_sample_exercises_cid_and_standard_paths() {
        // Intercept the real PDF interpretation without requiring host fonts.
        let data = fixture::sample("zh").unwrap();
        let pdf = hayro::hayro_syntax::Pdf::new(data).unwrap();
        let mut settings = InterpreterSettings::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let fallback = settings.font_resolver;
        settings.font_resolver = Arc::new(move |q| {
            if let FontQuery::Fallback(f) = q
                && let Some(key) = Request::from_pdf(f)
            {
                log.lock().unwrap().push(key);
            }
            fallback(q)
        });
        let r = crate::raster::Raster::new(&pdf.pages()[0], settings);
        r.region(1, [0, 0], r.size(), 0);
        let requests = seen.lock().unwrap();
        for name in &fixture::NAMES[..8] {
            assert!(
                requests.iter().any(|r| r.names.iter().any(|s| s == name)),
                "{name}"
            );
        }
        assert!(requests.iter().any(|r| r.weight == 700));
        // hayro-font 0.6 maps Arial to Helvetica before invoking our resolver.
        assert!(
            !requests
                .iter()
                .any(|r| r.names.iter().any(|s| s == "Arial"))
        );
    }
}
