use super::{Kind, Limits, decode, source, support};
use hayro::{
    RenderCache,
    hayro_interpret::{InterpreterSettings, font::FontQuery},
    hayro_syntax::Pdf,
};
use std::sync::{Arc, Mutex};

fn mixed_page(name: &str, ordering: &str, encoding: &str) -> Vec<u8> {
    let ops = "BT /Latin 18 Tf 12 126 Td (StoneNote 123) Tj ET\n\
               BT /CID 24 Tf 12 72 Td <4E2D65870041003903C0> Tj ET\n\
               BT /Std 18 Tf 12 18 Td (StoneNote 123) Tj ET\n";
    support::encode(&[
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 160] /Resources << /Font << /Latin 4 0 R /CID 5 0 R /Std 6 0 R >> >> /Contents 7 0 R >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Arial /Encoding /WinAnsiEncoding >>".into(),
        format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /{encoding} /DescendantFonts [<< /Type /Font /Subtype /CIDFontType0 /BaseFont /{name} /DW 1000 /CIDSystemInfo << /Registry (Adobe) /Ordering ({ordering}) /Supplement 5 >> /FontDescriptor << /Type /FontDescriptor /FontName /{name} /Flags 4 /FontWeight 400 >> >>] >>"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
        format!("<< /Length {} >>\nstream\n{ops}endstream",ops.len()),
    ])
}

// Record actual resolver queries before platform font matching. This also
// catches accidental sharing of the Latin and Chinese font program cache keys.
fn queries(name: &str, ordering: &str, encoding: &str) -> Vec<String> {
    let pdf = Pdf::new(mixed_page(name, ordering, encoding)).unwrap();
    let mut settings = InterpreterSettings::default();
    let default = settings.font_resolver;
    let seen = Arc::new(Mutex::new(vec![]));
    let log = seen.clone();
    settings.font_resolver = Arc::new(move |q| {
        let entry = match q {
            FontQuery::Standard(f) => f.postscript_name().to_owned(),
            FontQuery::Fallback(f) => format!(
                "{}:{:?}:{}",
                f.post_script_name.as_deref().unwrap_or(""),
                f.character_collection.as_ref().unwrap().family,
                f.is_bold
            ),
        };
        log.lock().unwrap().push(entry);
        default(q)
    });
    hayro::render(
        &pdf.pages()[0],
        &RenderCache::new(),
        &settings,
        &Default::default(),
        &Default::default(),
    );
    seen.lock().unwrap().clone()
}

#[test]
fn chinese_arial_keeps_collection_and_style_alongside_latin_text() {
    for (name, ordering, encoding, expected) in [
        ("Arial", "GB1", "UniGB-UTF16-H", "Arial:AdobeGB1:false"),
        (
            "ABCDEF+Arial-BoldMT",
            "CNS1",
            "UniCNS-UTF16-H",
            "Arial-BoldMT:AdobeCNS1:true",
        ),
        ("ArialMT", "GB1", "Identity-H", "ArialMT:AdobeGB1:false"),
    ] {
        let seen = queries(name, ordering, encoding);
        assert!(seen.iter().any(|s| s == expected), "{seen:?}");
        assert!(seen.iter().any(|s| s == "Helvetica"));
    }
}

#[test]
fn other_standard_font_requests_are_unchanged() {
    for (name, ordering) in [
        ("ArialMT", "Japan1"),
        ("Arial", "Identity"),
        ("Arial", "Korea1"),
        ("Helvetica", "GB1"),
    ] {
        assert_eq!(queries(name, ordering, "Identity-H"), ["Helvetica"]);
    }
    assert_eq!(
        queries("TimesNewRomanPSMT", "GB1", "Identity-H"),
        ["Helvetica", "Times-Roman"]
    );
}

#[test]
fn mixed_page_keeps_english_arial_and_helvetica_identical() {
    let src = source(
        mixed_page("Arial", "GB1", "UniGB-UTF16-H"),
        Kind::Pdf { pages: 1 },
    );
    let raster = decode(&src, 1.5, Limits::default()).unwrap();
    assert_eq!(raster.size(), [400, 320]);
    let line = |top: usize| &raster.pixels()[top * 1600..(top + 64) * 1600];
    assert!(line(20).contains(&0));
    assert!(
        line(20) == line(236),
        "Latin text changed across CID font selection"
    );
}
