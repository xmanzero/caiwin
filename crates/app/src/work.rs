//! Luồng làm việc: đọc máy, kiểm tra lựa chọn, chuẩn bị cài.
use crate::{DiskRow, DriveRow, MainWindow, PartRow, S};
use caiwin_core::unattend::{FINISH, Unattend, check_names};
use caiwin_setup::{drivers::{self, Keep}, prepare::{self, Opt, Plan}};
use caiwin_winsys::{disk, machine, volume};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};
use std::{path::PathBuf, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::Receiver}};

#[derive(Clone)]
pub struct Choice {
    pub iso: String, pub edition: u32, pub target: String, pub stage: String, pub keep: bool,
    pub drivers: String, pub driver_dir: String,
    pub pc: String, pub user: String, pub password: String, pub no_encrypt: bool,
}

pub enum Task { Machine(Choice), Open(Choice), Check(Choice), Prepare(Choice), Cancel, Reboot, Quit }

impl Choice {
    fn options(&self) -> Opt {
        let mut o: Opt = [("iso", &self.iso), ("target", &self.target), ("stage", &self.stage), ("drivers", &self.drivers)].map(|(k, v)| (k.to_owned(), v.clone())).into();
        o.insert("index".into(), self.edition.to_string());
        if !self.driver_dir.is_empty() { o.insert("driver-dir".into(), self.driver_dir.clone()); }
        if self.keep && self.stage == "new" { o.insert("keep-stage".into(), "yes".into()); }
        o
    }
}

fn gb(bytes: u64) -> String { format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64).replace('.', ",") }
fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> { ModelRc::new(VecModel::from(v)) }

/// Sửa giao diện từ luồng này.
fn show(ui: &Weak<MainWindow>, f: impl FnOnce(S<'_>) + Send + 'static) { let _ = ui.upgrade_in_event_loop(move |ui| f(ui.global::<S>())); }

fn fail(ui: &Weak<MainWindow>, message: String) { show(ui, move |s| { s.set_message(message.into()); s.set_dialog("error".into()); }); }

pub fn run(tasks: Receiver<Task>, ui: Weak<MainWindow>, stop: Arc<AtomicBool>) {
    while let Ok(mut task) = tasks.recv() {
        // Người dùng bấm nhanh nhiều lựa chọn: chỉ kiểm tra lựa chọn cuối.
        if matches!(task, Task::Check(_)) { while let Ok(next) = tasks.try_recv() { let last = !matches!(next, Task::Check(_)); task = next; if last { break; } } }
        match task {
            Task::Quit => return,
            Task::Machine(c) => { describe(&ui); if c.iso.is_empty() { check(&ui, c) } else { open(&ui, c) } }
            Task::Open(c) => open(&ui, c),
            Task::Check(c) => check(&ui, c),
            Task::Prepare(c) => match start(&ui, &c, &stop) {
                Ok(letter) => ready(&ui, letter),
                Err(e) => { fail(&ui, e); check(&ui, c); }
            },
            Task::Cancel => match prepare::pending().ok_or("không còn lần cài nào đang chờ".to_string()).and_then(|l| prepare::cancel(&[("stage".to_owned(), l.to_string())].into())) {
                Ok(m) => show(&ui, move |s| { s.set_message(m.into()); s.set_dialog("info".into()); s.invoke_changed(); }),
                Err(e) => fail(&ui, format!("Không huỷ được: {e}")),
            },
            Task::Reboot => if !caiwin_setup::hidden("shutdown.exe").args(["/r", "/t", "0"]).status().is_ok_and(|s| s.success()) { fail(&ui, "Không khởi động lại được. Hãy tự khởi động lại máy, quá trình cài sẽ bắt đầu.".into()); },
        }
    }
}

fn ready(ui: &Weak<MainWindow>, letter: char) {
    show(ui, move |s| {
        s.set_message(format!("File cài đã nằm ở ổ {letter}:. Lưu và đóng mọi việc đang làm, rồi khởi động lại. Máy sẽ tự cài, không cần thao tác. Nếu để sau, lần khởi động lại kế tiếp sẽ bắt đầu cài.").into());
        s.set_dialog("ready".into());
    });
}

fn describe(ui: &Weak<MainWindow>) {
    let (cpu, ram, gpu, secure, vmd, oem) = (machine::cpu(), machine::ram_gb(), machine::gpu(), machine::secure_boot(), machine::has_vmd(), machine::has_oem_key());
    // Bỏ phần thừa trong tên CPU của hãng, ví dụ "12th Gen Intel(R) Core(TM) i5-12400F".
    let cpu = cpu.replace("(R)", "").replace("(TM)", "").split(" @").next().unwrap_or_default().trim().to_owned();
    let pc = machine::computer_name();
    let size = drivers::estimate(Keep::All).map_or("Không đọc được kho driver".into(), |b| format!("Khoảng {}", gb(b)));
    show(ui, move |s| {
        s.set_cpu(cpu.into()); s.set_ram(format!("{ram} GB").into()); s.set_gpu(gpu.into());
        s.set_secure(match secure { Some(true) => "Đang bật", Some(false) => "Đang tắt", None => "Không hỗ trợ" }.into());
        s.set_vmd(vmd); s.set_oem(if oem { "Có" } else { "Không có" }.into());
        s.set_driver_size(size.into());
        if s.get_pc().is_empty() { s.set_pc(pc.into()); }
    });
    if let Some(l) = prepare::pending() { ready(ui, l); }
}

fn open(ui: &Weak<MainWindow>, mut c: Choice) {
    match prepare::images(&c.options()) {
        Ok(all) => {
            // Ưu tiên bản Pro, vì tiệm hay dùng; người dùng đổi được.
            let first = all.iter().position(|i| i.name.ends_with(" Pro")).unwrap_or(0);
            c.edition = first as u32 + 1;
            let names: Vec<SharedString> = all.iter().map(|i| format!("{} (build {})", i.name, i.build).into()).collect();
            show(ui, move |s| { s.set_editions(model(names)); s.set_edition(first as i32); });
            check(ui, c);
        }
        Err(e) => show(ui, move |s| { s.set_editions(model(vec![])); s.set_busy(false); s.set_problem(format!("Không đọc được bộ cài: {e}").into()); }),
    }
}

/// Mọi đĩa trong máy, trừ USB. Chỉ phân vùng có ký tự mới chọn được.
fn disks(target: char) -> Vec<DiskRow> {
    let all = disk::partitions();
    let mut numbers: Vec<_> = all.iter().map(|p| p.disk_number).collect();
    numbers.dedup();
    numbers.into_iter().filter(|&n| !disk::is_external(n)).map(|n| {
        let mine: Vec<_> = all.iter().filter(|p| p.disk_number == n).collect();
        let total: u64 = mine.iter().map(|p| p.reference.size).sum();
        // Phân vùng MSR 16 MB không có gì để xem.
        let parts = mine.iter().filter(|p| p.is_efi || p.reference.size > 32 << 20).map(|p| {
            let letter = volume::find(p).and_then(|v| volume::letter(&v)).and_then(|l| l.chars().next());
            let size = if p.reference.size < 1 << 30 { format!("{} MB", p.reference.size >> 20) } else { gb(p.reference.size) };
            PartRow { letter: letter.map(String::from).unwrap_or_default().into(), name: letter.map_or(if p.is_efi { "EFI".into() } else { "Ẩn".into() }, |l| format!("{l}:")).into(), info: size.into(),
                // Căn bậc hai: ổ nhỏ vẫn đủ rộng để đọc.
                weight: (p.reference.size as f32 / total as f32).sqrt(), target: letter == Some(target) }
        }).collect();
        DiskRow { title: format!("Đĩa {n}, {}", gb(total)).into(), parts: model(parts) }
    }).collect()
}

/// Đọc lại máy và nói rõ vì sao chưa cài được.
fn check(ui: &Weak<MainWindow>, mut c: Choice) {
    let target = c.target.chars().next().unwrap_or('C');
    let mut opt = c.options();
    let need = if c.iso.is_empty() { Ok(0) } else { prepare::need(&opt) };
    let rows = prepare::drives(&opt);
    let bitlocker = rows.as_ref().ok().and_then(|d| d.iter().find(|d| d.target)).map_or("Không rõ", |d| if d.bitlocker { "Đang bật" } else { "Đang tắt" });
    let size = *need.as_ref().unwrap_or(&0);
    let list = rows.as_ref().map(|d| d.iter().map(|d| (d.letter, d.free, d.problem(size))).collect::<Vec<_>>()).unwrap_or_default();
    // Chỉ gợi ý sẵn khi người dùng chưa chọn hoặc lựa chọn cũ không còn dùng được.
    let usable = |l: &str| l == "new" || list.iter().any(|(d, _, p)| l == d.to_string() && p.is_none());
    if !usable(&c.stage) {
        c.stage = String::new();
        opt.insert("stage".into(), String::new());
    }
    let result = if c.iso.is_empty() { Err("Chọn file ISO để bắt đầu".into()) }
        else if let Err(e) = &need { Err(e.clone()) }
        else if let Err(e) = &rows { Err(e.clone()) }
        else if c.stage.is_empty() { Err("Chọn nơi chứa file cài ở mục 3".into()) }
        else { Plan::new(&opt).map(|p| (summary(&c, &p), p.source_lost())) };
    let drives: Vec<_> = list.into_iter().filter(|(l, ..)| *l != target).map(|(l, free, p)| DriveRow { letter: l.to_string().into(), detail: format!("Trống {}", gb(free)).into(), reason: p.unwrap_or_default().into() }).collect();
    let warn_bitlocker = bitlocker == "Đang bật";
    show(ui, move |s| {
        s.set_disks(model(disks(target)));
        s.set_drives(model(drives));
        s.set_bitlocker(bitlocker.into());
        s.set_need(if size == 0 { String::new() } else { gb(size) }.into());
        s.set_stage(c.stage.into());
        let mut warnings = Vec::new();
        match result {
            Ok((summary, lost)) => {
                if lost { warnings.push(format!("File ISO đang nằm trên ổ {target}:, file này sẽ mất sau khi cài.")); }
                s.set_summary(summary.into()); s.set_problem("".into());
            }
            Err(e) => { let mut e = e; if let Some(f) = e.get(..1) { let up = f.to_uppercase(); e.replace_range(..1, &up); } s.set_problem(e.into()); }
        }
        if warn_bitlocker { warnings.push(format!("Ổ {target}: đang bật BitLocker.")); }
        s.set_warning(warnings.join(" ").into());
        s.set_busy(false);
    });
}

/// Nội dung hộp xác nhận, viết cho người không rành kỹ thuật.
fn summary(c: &Choice, p: &Plan) -> String {
    let store = if c.stage == "new" { format!("Tạo ổ cài đặt {} lấy từ ổ {}:, cài xong {}.", gb(p.need()), c.target, if c.keep { "giữ lại" } else { "tự trả lại" }) }
        else { format!("File cài để tạm ở ổ {}:, dữ liệu trên ổ này giữ nguyên.", c.stage) };
    let drivers = match c.drivers.as_str() { "all" => "nạp lại tất cả driver của máy", "storage" => "chỉ nạp driver ổ cứng", _ => "không nạp driver của máy" };
    format!("Mọi thứ trên ổ {}: ({}) sẽ mất, gồm Desktop, Documents, Downloads và phần mềm đã cài.\n\nCài: {}\nTừ file: {}\nDriver: {drivers}\n{store}", c.target, gb(p.target_size()), p.edition(), c.iso)
}

fn start(ui: &Weak<MainWindow>, c: &Choice, stop: &AtomicBool) -> Result<char, String> {
    check_names(&c.pc, &c.user)?;
    let xml = Unattend { computer_name: &c.pc, user: &c.user, password: &c.password, time_zone: "SE Asia Standard Time", prevent_encryption: c.no_encrypt, first_logon: &[FINISH] }.to_xml();
    let file: PathBuf = std::env::temp_dir().join(format!("caiwin-{}.xml", std::process::id()));
    std::fs::write(&file, xml).map_err(|e| format!("ghi thiết lập: {e}"))?;
    let mut opt = c.options();
    opt.insert("unattend".into(), file.to_string_lossy().into_owned());
    let result = Plan::new(&opt).and_then(|p| p.execute(&|step, ratio| {
        let step = step.to_owned();
        show(ui, move |s| { s.set_step(step.into()); s.set_ratio(ratio); });
        !stop.load(Ordering::Relaxed)
    }));
    let _ = std::fs::remove_file(&file); // có mật khẩu dạng chữ thường
    result
}
