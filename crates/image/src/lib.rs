//! Đọc bộ cài Windows: ISO và WIM/ESD.
pub mod iso;
pub mod wim;

pub(crate) fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
