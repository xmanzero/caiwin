//! Lớp mỏng bọc Windows API: đĩa, volume, trạng thái máy.
pub mod disk;
pub mod efi;
pub mod file;
pub mod machine;
pub mod volume;

pub(crate) fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
