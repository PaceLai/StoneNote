use crate::sample::PenSample;
use std::{
    fs::File,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
pub fn save(samples: &[PenSample]) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = std::env::current_dir()?.join(format!(
        "tablet-{:?}-{}.csv",
        samples[0].backend,
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis()
    ));
    let mut writer = csv::Writer::from_writer(File::create_new(&path)?);
    for s in samples {
        writer.serialize(s)?
    }
    writer.flush()?;
    Ok(path)
}
#[test]
fn csv_preserves_identical_samples_and_integer_ticks() {
    let s = PenSample {
        recv_qpc: 9007199254740993,
        pressure: Some(0),
        hid_properties: Some("x,1|".into()),
        ..Default::default()
    };
    let path = save(&[s.clone(), s]).unwrap();
    let mut reader = csv::Reader::from_path(&path).unwrap();
    let names = reader.headers().unwrap().clone();
    let rows = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
    drop(reader);
    std::fs::remove_file(path).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], rows[1]);
    for (name, value) in [
        ("recv_qpc", "9007199254740993"),
        ("pressure", "0"),
        ("serial", ""),
        ("hid_properties", "x,1|"),
    ] {
        assert_eq!(
            &rows[0][names.iter().position(|n| n == name).unwrap()],
            value
        )
    }
}
