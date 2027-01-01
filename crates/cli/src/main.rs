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
//!       caiwin-cli bitlocker [--save THU-MUC | --decrypt E] [--target C]
//!                    ổ dữ liệu đang bật BitLocker: lưu mã khôi phục, hoặc tắt hẳn. Lưu rồi thì thêm
//!                    --bitlocker-keys FILE vào plan, prepare
//!       caiwin-cli unlock --drive C --key 48-SO   (trong WinPE) mở khoá ổ BitLocker để sao lưu
//!       caiwin-cli cancel --stage D
//!       caiwin-cli disks [--iso F]      các ổ cứng, và ổ nào cài được để mang sang máy khác
//!       caiwin-cli plan-disk|install-disk --disk ID --iso F --index N [--boot uefi|bios] [--unattend F] [--driver-dir D] [--pick ...]
//!                    XOÁ CẢ Ổ rồi cài Windows lên đó, không khởi động lại máy này. ID lấy từ lệnh disks
//!       caiwin-cli parts [--iso F]      (trong WinPE) các phân vùng, và phân vùng nào cài được
//!       caiwin-cli plan-disk|install-disk --part ID --iso F --index N [--drivers all|storage|none] ...
//!                    (trong WinPE) chỉ xoá phân vùng đó rồi cài Windows cho máy này. Trong WinPE, --disk và --part đều
//!                    lấy lại driver của Windows cũ theo --drivers
//!       --pick MA,MA,...   phần mềm, tuỳ chỉnh, ứng dụng rác trong danh-muc.json, làm ngay sau khi cài Windows
//!                          Office: ltsc2024:Word+Excel+Outlook (không ghi thì cài Word, Excel, PowerPoint)
//!       caiwin-cli windows [--id MA]    bộ cài Windows tải được; có --id thì tải vào kho và in đường dẫn, dùng cho --iso
//!       caiwin-cli list                 các mã có trong danh mục, và file nào đã có trong kho
//!       caiwin-cli download --pick ...  tải trước vào kho
//!       caiwin-cli apply --pick ...     làm ngay trên Windows đang chạy, không cài lại
//!       caiwin-cli backup [--to THU-MUC --pick MA,...]   không có --to: chỉ liệt kê và tính dung lượng
//!                    (trong WinPE) lấy từ Windows cũ: thêm [--windows ID] [--user TEN], không ghi thì lấy tài khoản dùng gần đây nhất
//!       caiwin-cli restore --from THU-MUC-SAO-LUU [--pick MA,...]
//!       (prepare --restore THU-MUC-SAO-LUU: tự khôi phục vào Windows mới)
//!       caiwin-cli sau-cai   (chạy từ ProgramData\CaiWin, trong Windows mới)
//!       caiwin-cli update [--check yes]
//!       caiwin-cli version
//!       caiwin-cli finish   (chạy từ ProgramData\CaiWin, trong Windows mới)
use caiwin_setup::{after, backup, bitlocker, other, pe, prepare, store, update};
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
        "disks" => other::disks(&opt).map(|all| for d in all {
            println!("{}  {:.1} GB  {}\n    {}\n    --disk \"{}\"", d.disk.model, d.disk.size as f64 / 1e9, d.contents(), d.locked.as_deref().or(d.conflict.as_deref()).unwrap_or("dùng được"), d.disk.id());
        }),
        "parts" => pe::places(&opt).map(|all| for d in all {
            println!("{}  {:.1} GB  {}", d.disk.model, d.disk.size as f64 / 1e9, d.locked.unwrap_or_default());
            if let Some(b) = d.blank { println!("    ổ trắng, dùng cả ổ\n    --part \"{b}\""); }
            for p in d.places { println!("    {}  {:.1} GB  windows={} {}  {}\n    --part \"{}\"", p.letter.map_or("-".into(), |l| format!("{l}:")), p.partition.reference.size as f64 / 1e9, p.windows, p.users.join(","), p.locked.as_deref().or(p.conflict.as_deref()).unwrap_or("dùng được"), p.id); }
        }),
        "plan-disk" => other::Plan::new(&opt).map(|p| println!("{p}")),
        "install-disk" => { let p = other::Plan::new(&opt)?; println!("{p}");
            let last = RefCell::new(String::new());
            let notes = p.execute(&|step, _| { if *last.borrow() != step { println!("{step}"); step.clone_into(&mut last.borrow_mut()); } true })?;
            for n in notes { println!("CHÚ Ý: {n}"); }
            println!("XONG: {}", if caiwin_winsys::machine::is_winpe() { "khởi động lại để vào Windows mới" } else { "tắt máy, tháo ổ, lắp sang máy khác" });
            Ok(()) }
        "drives" => prepare::drives(&opt).map(|all| for d in all {
            println!("{}:  trống {:.1} GB  {}", d.letter, d.free as f64 / (1u64 << 30) as f64, d.problem(0).unwrap_or("dùng được".into()));
        }),
        "unlock" => pe::unlock(opt.get("drive").and_then(|d| d.chars().next()).ok_or("thiếu --drive")?, opt.get("key").ok_or("thiếu --key")?),
        "bitlocker" => {
            let letter = |k: &str| opt.get(k).and_then(|v| v.chars().next()).map(|c| c.to_ascii_uppercase());
            let target = letter("target").unwrap_or('C');
            if let Some(dir) = opt.get("save") { println!("{}", bitlocker::save(std::path::Path::new(dir), target)?.display()); }
            if let Some(l) = letter("decrypt") { bitlocker::decrypt(l, &|_, _| true)?; }
            for d in bitlocker::drives()? { println!("{}  {:?}", d.name(), d.state()); }
            Ok(()) }
        "windows" => { let c = store::catalog()?;
            let Some(id) = opt.get("id") else { for w in &c.windows { println!("{:<12} {} ({} MB){}", w.id, w.name, w.mb, if store::windows_file(w)?.is_file() { "  (có trong kho)" } else { "" }); } return Ok(()) };
            let last = RefCell::new(String::new());
            let to = store::fetch_windows(c.windows.iter().find(|w| w.id == *id).ok_or(format!("danh mục không có {id}"))?, &|step, _| { if *last.borrow() != step { println!("{step}"); step.clone_into(&mut last.borrow_mut()); } true })?;
            println!("{}", to.display());
            Ok(()) }
        "list" => { let (c, kho) = (store::catalog()?, store::dir()?);
            for a in &c.apps { println!("{:<16} {}{}", a.id, a.name, if store::has_app(&kho, a) { "  (có trong kho)" } else { "" }); }
            for o in &c.office { println!("{:<16} {} [{}]{}", o.id, o.name, o.parts.join("+"), if store::has_office(&kho, o) { "  (có trong kho)" } else { "" }); }
            for (id, name) in c.tweaks.iter().map(|t| (&t.id, &t.name)).chain(c.bloat.iter().map(|b| (&b.id, &b.name))) { println!("{id:<16} {name}"); }
            Ok(()) }
        "download" | "apply" => { let c = store::catalog()?.pick(&opt.get("pick").ok_or("thiếu --pick")?.split(',').collect::<Vec<_>>())?;
            let last = RefCell::new(String::new());
            store::ensure(&c, &|step, _| { if *last.borrow() != step { println!("{step}"); step.clone_into(&mut last.borrow_mut()); } true })?;
            if action == "download" { return Ok(()); }
            let rows = after::rows(&c);
            let kho = store::dir()?;
            let work = std::env::temp_dir().join("caiwin-apply");
            let _ = std::fs::remove_dir_all(&work); // kết quả lần trước không được làm bỏ qua mục nào
            std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
            let out = after::apply(&c, &kho, &work, &|i, s| println!("{}: {s:?}", rows[i].name));
            println!("Lỗi: {}. Cần khởi động lại: {}", out.failed, out.reboot);
            Ok(()) }
        "backup" => {
            let from = backup::origin(opt.get("windows").map(String::as_str), opt.get("user").map(String::as_str))?;
            if let backup::Origin::Old { windows: w, main } = &from { println!("Windows cũ: {} máy {} ({}), tài khoản chính {main}, có {}", w.root.display(), w.pc, w.id, w.accounts.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")); }
            let all = backup::sources(&from, 'C');
            let ids: Vec<&str> = all.iter().map(|s| s.id.as_str()).filter(|i| opt.get("pick").is_none_or(|p| p.split(',').any(|x| x == *i))).collect();
            let Some(to) = opt.get("to") else {
                let sizes = backup::sizes(&from, &all.iter().map(|s| s.id.as_str()).collect::<Vec<_>>());
                for s in &all { println!("{:<12} {:>8} MB  {}{}  {}", s.id, sizes[&s.id] >> 20, if s.recommend { "* " } else { "  " }, s.name, s.note); }
                return Ok(());
            };
            let last = RefCell::new(String::new());
            let (dir, m) = backup::backup(&from, std::path::Path::new(to), &ids, &|step, _| { if *last.borrow() != step { println!("{step}"); step.clone_into(&mut last.borrow_mut()); } true })?;
            for i in &m.items { println!("{:<12} {} file, {} MB", i.id, i.files, i.bytes >> 20); }
            for f in &m.missed { println!("THIEU: {f}"); }
            println!("SAO LUU XONG: {} (thiếu {}, trên đám mây {})", dir.display(), m.missed.len(), m.cloud);
            Ok(()) }
        "restore" => { let dir = std::path::PathBuf::from(opt.get("from").ok_or("thiếu --from")?);
            let m = backup::open(&dir)?;
            let mut bad = 0;
            for i in m.items.iter().filter(|i| i.files > 0 && !i.by_hand && opt.get("pick").is_none_or(|p| p.split(',').any(|x| x == i.id))) {
                match backup::restore(&dir, &i.id, &|_, _| true) { Ok(n) => println!("{}: xong {n}", i.id), Err(e) => { bad += 1; println!("{}: LOI {e}", i.id); } }
            }
            println!("KHOI PHUC XONG: {bad} lỗi");
            Ok(()) }
        "sau-cai" => { let (_, c) = after::chosen()?; let rows = after::rows(&c);
            after::resume(&|i, s| println!("{}: {s:?}", rows[i].name)).map(|_| ()) }
        "version" => { println!("caiwin.net {} {}", env!("CARGO_PKG_VERSION"), caiwin_core::BUILD); Ok(()) }
        "update" => { update::tidy();
            let Some(r) = update::check() else { println!("không có bản mới hơn {}, hoặc không có mạng", env!("CARGO_PKG_VERSION")); return Ok(()) };
            println!("có bản {} ({} MB)\n{}", r.version, r.bytes >> 20, r.notes);
            if !opt.contains_key("check") { update::apply(&r, &|_, _| true)?; println!("DA CAP NHAT: {}", r.version); }
            Ok(()) }
        "finish" => prepare::finish(),
        "cancel" => prepare::cancel(&opt).map(|m| println!("{m}")),
        _ => Err("lệnh phải là info, drives, disks, parts, plan-disk, install-disk, list, plan, prepare, cancel, backup, restore, download, apply, sau-cai, update hoặc finish".into()),
    }
}

fn main() -> ExitCode {
    match run() { Ok(()) => ExitCode::SUCCESS, Err(e) => { eprintln!("LOI: {e}"); ExitCode::FAILURE } }
}
