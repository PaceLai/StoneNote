//! Lazy local substitution only for missing GB1/CNS1 fonts. Keep embedded
//! and standard PDF fonts on Hayro's original path.
use fontique::{
    Attributes, Collection, FallbackKey, FontStyle, FontWeight, Language, QueryStatus, Script,
    SourceCache,
};
use hayro::hayro_interpret::{
    InterpreterSettings,
    font::{FallbackFontQuery, FontData, FontQuery},
    hayro_cmap::CidFamily,
};
use std::sync::{Arc, Mutex};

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
struct Resolver {
    library: Collection,
    sources: SourceCache,
}
impl Resolver {
    fn resolve(&mut self, key: Request) -> Option<(FontData, u32)> {
        let library = &mut self.library;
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
            QueryStatus::Continue
        });
        drop(query);
        self.sources.prune(8, true);
        best.map(|font| (Arc::new(font.blob) as FontData, font.index))
    }
}

pub(super) fn settings() -> InterpreterSettings {
    let mut settings = InterpreterSettings::default();
    let local = Mutex::new(None);
    let default = settings.font_resolver;
    settings.font_resolver = Arc::new(move |query| {
        if let FontQuery::Fallback(f) = query
            && let Some(key) = Request::from_pdf(f)
            && let Ok(mut state) = local.lock()
            && let Some(face) = state.get_or_insert_with(Resolver::default).resolve(key)
        {
            return Some(face);
        }
        default(query)
    });
    settings
}
