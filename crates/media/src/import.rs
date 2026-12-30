//! File probing is detached from both the edit session and the tile worker.
use crate::{Error, Limits, decode, pdf};
use hayro::hayro_syntax::Pdf;
use std::{fs::File, io::Read, path::Path, sync::Arc};
use stonenote_core::media::{Import, Kind, Resource};

pub fn read_import(path: &Path) -> Result<Import, String> {
    let limits = Limits::default();
    let mut data = Vec::new();
    File::open(path)
        .and_then(|f| f.take(limits.input_bytes as u64 + 1).read_to_end(&mut data))
        .map_err(|e| format!("无法读取媒体文件。{e}"))?;
    if data.len() > limits.input_bytes {
        return Err("原件超过 128 MiB，无法插入。".into());
    }
    probe(data, limits).map_err(|e| {
        match e {
            Error::Unsupported => "请选择 PNG、JPEG 或 PDF 文件。",
            Error::Limit => "图片超过解码限制（最长边 8192 像素，像素数据 64 MiB）。",
            _ => "无法解析图片或 PDF，请检查文件是否完整、是否加密。",
        }
        .into()
    })
}

fn probe(data: Vec<u8>, limits: Limits) -> Result<Import, Error> {
    if data.starts_with(b"%PDF-") {
        let data = Arc::new(data);
        let pdf = Pdf::new(data.clone()).map_err(|_| Error::Invalid)?;
        let pages = u32::try_from(pdf.pages().len()).map_err(|_| Error::PageCount)?;
        let extents = (0..pages)
            .map(|i| pdf::page_extent(&pdf, i))
            .collect::<Result<_, _>>()?;
        drop(pdf);
        let bytes = Arc::try_unwrap(data).map_err(|_| Error::Invalid)?;
        let original = Resource::new(Kind::Pdf { pages }, bytes).ok_or(Error::Invalid)?;
        Ok(Import::new(original, extents))
    } else {
        let original = Resource::new(Kind::Image, data).ok_or(Error::Invalid)?;
        let extent = decode(&original.source(0).unwrap(), 1., limits)?.extent();
        Ok(Import::new(original, vec![extent]))
    }
}
