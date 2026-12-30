//! Chuẩn bị cài lại, chạy trong Windows cũ. Không format gì: chỉ ghi vùng tạm và hẹn khởi động.
//! Dùng: caiwin-cli plan|prepare --target C --stage D --iso F --index N [--unattend F]
//!         [--drivers backup|none]  mặc định sao lưu driver đang có và nạp lại vào Windows mới
//!         [--driver-dir THU-MUC]   thêm driver ngoài, ví dụ Intel VMD/RST
//!       (thay --iso bằng --image F --pe boot.wim --sdi boot.sdi nếu đã tách sẵn)
//!       caiwin-cli info --iso F | --image F
//!       caiwin-cli cancel --stage D
//!       caiwin-cli finish   (chạy từ vùng tạm, trong Windows mới)
mod drivers;
mod prepare;

use std::{collections::HashMap, process::ExitCode};

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let action = args.next().unwrap_or_default();
    let mut opt = HashMap::new();
    while let Some(k) = args.next() {
        let key = k.strip_prefix("--").ok_or(format!("tham số lạ: {k}"))?.to_owned();
        opt.insert(key, args.next().ok_or(format!("{k} thiếu giá trị"))?);
    }
    match action.as_str() {
        "info" => prepare::info(&opt),
        "plan" => prepare::Plan::new(&opt).map(|p| println!("{p}")),
        "prepare" => { let p = prepare::Plan::new(&opt)?; println!("{p}"); p.execute() }
        "finish" => prepare::finish(),
        "cancel" => prepare::cancel(&opt),
        _ => Err("lệnh phải là info, plan, prepare, cancel hoặc finish".into()),
    }
}

fn main() -> ExitCode {
    match run() { Ok(()) => ExitCode::SUCCESS, Err(e) => { eprintln!("LOI: {e}"); ExitCode::FAILURE } }
}
