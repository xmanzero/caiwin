//! Phần chuẩn bị cài lại Windows, dùng chung cho dòng lệnh và giao diện.
pub mod after;
pub mod backup;
pub mod bitlocker;
pub mod drivers;
pub mod old;
pub mod other;
pub mod pe;
pub mod prepare;
mod stage;
pub mod store;
pub mod update;

/// Chạy chương trình của Windows mà không hiện cửa sổ đen: người dùng có thể tắt nhầm lúc đang chia ổ.
pub fn hidden(program: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(program);
    c.creation_flags(0x0800_0000 /* CREATE_NO_WINDOW */).stdin(std::process::Stdio::null());
    c
}
