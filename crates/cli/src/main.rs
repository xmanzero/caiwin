//! Chuẩn bị cài lại, chạy trong Windows cũ. Không format gì: chỉ ghi vùng tạm và hẹn khởi động.
//! Dùng: caiwin-cli plan|prepare --target C --stage D|auto --iso F --index N [--unattend F]
//!         [--drivers all|storage|none]  driver của Windows đang chạy nạp lại vào Windows mới:
//!                                       tất cả (mặc định), chỉ driver ổ cứng, hoặc không
//!         [--driver-dir THU-MUC]   thêm driver ngoài, ví dụ Intel VMD/RST
//!       (thay --iso bằng --image F --pe boot.wim --sdi boot.sdi nếu đã tách sẵn)
//!       caiwin-cli info --iso F | --image F
//!       --stage auto: thu nhỏ ổ cài để tạo vùng tạm, cài xong tự xoá và trả lại dung lượng
//!       caiwin-cli cancel --stage D
//!       caiwin-cli finish   (chạy từ ProgramData\CaiWin, trong Windows mới)
mod drivers;
mod prepare;
mod stage;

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
