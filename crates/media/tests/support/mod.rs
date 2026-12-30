//! Valid two-page PDF. Page 0 is 80 x 160 document units after rotation,
//! crop and UserUnit. Page 1 is an opaque 160 x 80 cyan rectangle.
pub fn pdf() -> Vec<u8> {
    let stream = |ops: &str| format!("<< /Length {} >>\nstream\n{ops}endstream", ops.len());
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /CropBox [10 20 70 50] /Rotate 90 /UserUnit 2 /Resources << >> /Contents 5 0 R >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 120 60] /Resources << >> /Contents 6 0 R >>".into(),
        stream("1 0 0 rg 10 20 30 15 re f\n0 1 0 rg 10 35 30 15 re f\n0 0 1 rg 40 20 30 15 re f\n1 1 0 rg 40 35 30 15 re f\n0 0 0 rg 20 25 5 5 re f\n"),
        stream("0 1 1 rg 0 0 120 60 re f\n"),
    ];
    encode(&objects)
}

pub fn encode(objects: &[String]) -> Vec<u8> {
    let mut pdf = String::from("%PDF-1.7\n");
    let count = objects.len() + 1;
    let mut xref = format!("xref\n0 {count}\n0000000000 65535 f \n");
    for (i, obj) in objects.iter().enumerate() {
        xref += &format!("{:010} 00000 n \n", pdf.len());
        pdf += &format!("{} 0 obj\n{obj}\nendobj\n", i + 1);
    }
    let end = pdf.len();
    pdf += &format!("{xref}trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{end}\n%%EOF\n");
    pdf.into_bytes()
}
