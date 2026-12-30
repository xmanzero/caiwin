//! Chuẩn bị cài lại, chạy trong Windows cũ. Không format gì: chỉ ghi vùng tạm và hẹn khởi động.
//! Dùng: caiwin-cli plan|prepare --target C --stage D|new --iso F --index N [--unattend F]
//!         [--drivers all|storage|none]  driver của Windows đang chạy nạp lại vào Windows mới:
//!                                       tất cả (mặc định), chỉ driver ổ cứng, hoặc không
//!         [--driver-dir THU-MUC]   thêm driver ngoài, ví dụ Intel VMD/RST
//!       (thay --iso bằng --image F --pe boot.wim --sdi boot.sdi nếu đã tách sẵn)
//!       caiwin-cli info --iso F | --image F
//!       --stage new: tạo ổ cài đặt bằng cách thu nhỏ ổ sẽ cài Windows. Cài xong tự xoá và trả lại dung lượng,
//!                    trừ khi có --keep-stage yes
//!       caiwin-cli drives --target C   các ổ có thể chứa file cài, kèm lý do nếu không dùng được
//!       caiwin-cli cancel --stage D
//!       caiwin-cli finish   (chạy từ ProgramData\CaiWin, trong Windows mới)
use caiwin_setup::prepare;
use std::{cell::RefCell, collections::HashMap, process::ExitCode};

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let action = args.next().unwrap_or_default();
    let mut opt = HashMap::new();
    while let Some(k) = args.next() {
        let key = k.strip_prefix("--").ok_or(format!("tham số lạ: {k}"))?.to_owned();
        opt.insert(key, args.next().ok_or(format!("{k} thiếu giá trị"))?);
    }
    match action.as_str() {
        "info" => prepare::images(&opt).map(|all| for i in all {
            println!("{:>2}  {}  build {}  {}  {:.1} GB", i.index, i.name, i.build, if i.arch == "9" { "x64" } else { "không phải x64" }, i.bytes as f64 / (1u64 << 30) as f64);
        }),
        "plan" => prepare::Plan::new(&opt).map(|p| println!("{p}")),
        "prepare" => { let p = prepare::Plan::new(&opt)?; println!("{p}");
            let last = RefCell::new(String::new());
            p.execute(&|step, _| { if *last.borrow() != step { println!("{step}"); step.clone_into(&mut last.borrow_mut()); } true })
                .map(|l| println!("SAN SANG: khởi động lại để cài. Huỷ: caiwin-cli cancel --stage {l}")) }
        "drives" => prepare::drives(&opt).map(|all| for d in all {
            println!("{}:  trống {:.1} GB  {}", d.letter, d.free as f64 / (1u64 << 30) as f64, d.problem(0).unwrap_or("dùng được".into()));
        }),
        "finish" => prepare::finish(),
        "cancel" => prepare::cancel(&opt).map(|m| println!("{m}")),
        _ => Err("lệnh phải là info, drives, plan, prepare, cancel hoặc finish".into()),
    }
}

fn main() -> ExitCode {
    match run() { Ok(()) => ExitCode::SUCCESS, Err(e) => { eprintln!("LOI: {e}"); ExitCode::FAILURE } }
}
