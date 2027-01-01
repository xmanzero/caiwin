//! Kiểu dữ liệu và quy tắc an toàn dùng chung. Không gọi Windows API nên test được ở mọi nơi.
/// Có trong mọi chương trình của caiwin, để không ghép nhầm các file khác bản với nhau.
pub static BUILD: &str = concat!("CaiWinBuild:", env!("CAIWIN_BUILD"));
/// Chương trình này có cùng bản build không, xét theo nội dung file.
pub fn same_build(exe: &[u8]) -> bool { exe.windows(BUILD.len()).any(|w| w == BUILD.as_bytes()) }

pub mod catalog;
pub mod disk;
pub mod dism;
pub mod drive;
pub mod hive;
pub mod inf;
pub mod job;
pub mod unattend;
pub mod update;
