//! Self-contained, deterministic fixtures. No font or file input.
fn test_pdf(cmd: String, props: &str) -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 1024 1024] {props} \
            /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        format!("<< /Length {} >>\nstream\n{}endstream", cmd.len(), cmd),
    ];
    encode(&objects)
}

fn encode(objects: &[String]) -> Vec<u8> {
    let mut s = String::from("%PDF-1.4\n");
    let count = objects.len() + 1;
    let mut xref = format!("xref\n0 {count}\n0000000000 65535 f \n");
    for (idx, st) in objects.iter().enumerate() {
        xref += &format!("{:010} 00000 n \n", s.len());
        s += &format!("{} 0 obj\n{}\nendobj\n", idx + 1, st);
    }
    let start = s.len();
    s += &format!("{xref}trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n");
    s.into_bytes()
}

// All CID glyphs advance 1000 units. This gives every probe a known cell
// independent of the fallback font, including punctuation and Latin text.
pub const NAMES: [&str; 9] = [
    "SimSun",
    "Heiti",
    "KaiTi_GB2312",
    "MicrosoftYaHei",
    "MicrosoftYaHei-Bold",
    "NSimSun",
    "AbsentSong",
    "Verdana",
    "Arial",
];
pub const PROBE: &str = "中文试卷Aa09π∑√∞≤≥±∫";
pub const CELL: usize = 32;
pub const LEFT: usize = 232;
pub const ROW: usize = 60;
pub const WIDTH: usize = 768;

fn zh() -> Vec<u8> {
    use std::fmt::Write;
    let hex = PROBE
        .encode_utf16()
        .map(|v| format!("{v:04X}"))
        .collect::<String>();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".to_owned(),
        String::new(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        String::new(),
    ];
    let mut fonts = String::from("/Label 4 0 R ");
    let mut ops = String::new();
    let height = ROW * NAMES.len();
    for (i, &name) in NAMES.iter().enumerate() {
        let id = objects.len() + 1;
        write!(fonts, "/F{i} {id} 0 R ").unwrap();
        let y = height - i * ROW - 41;
        writeln!(ops, "BT /Label 17 Tf 12 {y} Td ({name}) Tj ET").unwrap();
        writeln!(ops, "BT /F{i} {CELL} Tf {LEFT} {y} Td <{hex}> Tj ET").unwrap();
        objects.push(format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /UniGB-UTF16-H /DescendantFonts [{} 0 R] >>",id+1));
        objects.push(format!("<< /Type /Font /Subtype /CIDFontType0 /BaseFont /{name} /DW 1000 /CIDSystemInfo << /Registry (Adobe) /Ordering (GB1) /Supplement 5 >> /FontDescriptor {} 0 R >>",id+2));
        let flags = if name.ends_with("Song") || name == "SimSun" {
            6
        } else {
            4
        };
        let weight = if name.ends_with("-Bold") { 700 } else { 400 };
        objects.push(format!("<< /Type /FontDescriptor /FontName /{name} /FontWeight {weight} /FontBBox [-200 -200 1200 1200] /Flags {flags} /ItalicAngle 0 /Ascent 1000 /Descent -200 /StemV 80 >>"));
    }
    objects[2] = format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {WIDTH} {height}] /Resources << /Font << {fonts} >> >> /Contents 5 0 R >>"
    );
    objects[4] = format!("<< /Length {} >>\nstream\n{ops}endstream", ops.len());
    encode(&objects)
}

pub fn sample(name: &str) -> Option<Vec<u8>> {
    match name {
        "zh" => Some(zh()),
        "text" => {
            let line = "Linear algebra P = A x B  1234567890  The quick brown fox jumps over the lazy dog.";
            let ops = (0..64).map(|i| {
                format!(
                    "BT /F1 12 Tf 24 {} Td ({i} {line}  {line}) Tj ET\n",
                    15 + i * 15
                )
            });
            Some(test_pdf(ops.collect(), ""))
        }
        "vector" => {
            let ops =
                (0..10000).map(|i| format!("{} {} 6 6 re f\n", i % 100 * 10 + 7, i / 100 * 10 + 7));
            Some(test_pdf(ops.collect(), ""))
        }
        "rotated" => Some(test_pdf(
            "0.1 0.5 0.9 rg 100 160 290 760 re f\n1 0 0 rg 330 200 480 80 re f\n".into(),
            "/CropBox [32 64 928 896] /Rotate 90",
        )),
        _ => None,
    }
}
