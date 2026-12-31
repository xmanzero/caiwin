//! Luồng làm việc: đọc máy, kiểm tra lựa chọn, chuẩn bị cài.
use crate::{DiskRow, DriveRow, Item, MainWindow, PartRow, S};
use caiwin_core::catalog::OFFICE_DEFAULT;
use caiwin_core::unattend::{AFTER, FINISH, Unattend, check_names};
use caiwin_setup::{backup::{self, Group}, bitlocker, drivers::{self, Keep}, other, pe, prepare::{self, Opt, Plan}, store};
use caiwin_winsys::{disk, machine, volume};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};
use std::{path::PathBuf, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::Receiver}};

#[derive(Clone)]
pub struct Choice {
    pub iso: String, pub edition: u32, pub target: String, pub stage: String, pub keep: bool,
    pub drivers: String, pub driver_dir: String,
    /// File mã khôi phục BitLocker đã lưu.
    pub keys: String,
    /// Cài lên cả một ổ khác để mang đi: mã ổ, và máy nhận ổ có phải BIOS cũ không.
    pub other: bool, pub disk: String, pub bios: bool,
    /// Đang chạy trong WinPE, và mã phân vùng đã chọn để cài.
    pub pe: bool, pub place: String,
    pub pc: String, pub user: String, pub password: String, pub no_encrypt: bool,
    /// Các mã đã chọn ở Tab 3.
    pub pick: String,
    /// Tab 2: các mục, nơi lưu, và có sao lưu rồi tự khôi phục khi cài hay không.
    pub copy: Vec<String>, pub copy_to: String, pub auto_copy: bool,
}

pub enum Task { Machine(Choice), Open(Choice), Check(Choice), Prepare(Choice), Download(Choice), Windows(String, Choice), SaveKeys(PathBuf, Choice), Decrypt(char, Choice), Backup(Choice), Restore(PathBuf), Cancel, Reboot, PowerOff, Quit }

impl Choice {
    fn options(&self) -> Opt {
        let mut o: Opt = [("iso", &self.iso), ("target", &self.target), ("stage", &self.stage), ("drivers", &self.drivers)].map(|(k, v)| (k.to_owned(), v.clone())).into();
        if self.other { o = [("iso".into(), self.iso.clone()), ("disk".into(), self.disk.clone()), ("boot".into(), if self.bios { "bios" } else { "uefi" }.into())].into(); }
        if self.pe {
            o.insert("drivers".into(), self.drivers.clone());
            if !self.other { for k in ["target", "stage"] { o.remove(k); } o.insert("part".into(), self.place.clone()); }
        }
        o.insert("index".into(), self.edition.to_string());
        o.insert("pick".into(), self.pick.clone());
        if !self.driver_dir.is_empty() { o.insert("driver-dir".into(), self.driver_dir.clone()); }
        if !self.other && !self.keys.is_empty() { o.insert("bitlocker-keys".into(), self.keys.clone()); }
        if !self.other && self.keep && self.stage == "new" { o.insert("keep-stage".into(), "yes".into()); }
        o
    }
}

fn gb(bytes: u64) -> String { format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64).replace('.', ",") }
fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> { ModelRc::new(VecModel::from(v)) }

/// Sửa giao diện từ luồng này.
fn show(ui: &Weak<MainWindow>, f: impl FnOnce(S<'_>) + Send + 'static) { let _ = ui.upgrade_in_event_loop(move |ui| f(ui.global::<S>())); }

fn fail(ui: &Weak<MainWindow>, message: String) { fail_as(ui, "Chưa cài được", message); }
fn fail_as(ui: &Weak<MainWindow>, title: &str, message: String) { let title = title.to_owned(); show(ui, move |s| { s.set_title(title.into()); s.set_message(message.into()); s.set_dialog("error".into()); }); }

pub fn run(tasks: Receiver<Task>, ui: Weak<MainWindow>, stop: Arc<AtomicBool>) {
    while let Ok(mut task) = tasks.recv() {
        // Người dùng bấm nhanh nhiều lựa chọn: chỉ kiểm tra lựa chọn cuối.
        if matches!(task, Task::Check(_)) { while let Ok(next) = tasks.try_recv() { let last = !matches!(next, Task::Check(_)); task = next; if last { break; } } }
        match task {
            Task::Quit => return,
            Task::Machine(mut c) => { catalog(&ui, &mut c); windows(&ui); if !c.pe { data(&ui, &mut c); } describe(&ui); if c.iso.is_empty() { check(&ui, c) } else { open(&ui, c) } }
            Task::Open(c) => open(&ui, c),
            Task::Check(c) => check(&ui, c),
            Task::Prepare(c) if c.pe => {
                match start_other(&ui, &c, &stop) {
                    Ok(text) => show(&ui, move |s| { s.set_title("Đã cài xong Windows".into()); s.set_message(text.into()); s.set_wait(15); s.set_dialog("restart".into()); }),
                    Err(e) => { fail(&ui, upper(e)); check(&ui, c); }
                }
            }
            Task::Prepare(c) if c.other => {
                match start_other(&ui, &c, &stop) {
                    Ok(text) => show(&ui, move |s| { s.set_title("Đã cài xong lên ổ".into()); s.set_message(text.into()); s.set_dialog("done".into()); }),
                    Err(e) => fail(&ui, upper(e)),
                }
                check(&ui, c);
            }
            Task::Prepare(c) => match start(&ui, &c, &stop) {
                Ok(letter) => ready(&ui, letter),
                Err(e) => { fail(&ui, e); check(&ui, c); }
            },
            Task::Backup(c) => match save(&ui, &c, &stop) {
                Ok((dir, m)) => {
                    let gone = m.missed.len();
                    let mut text = format!("Đã lưu và đọc lại kiểm tra {} file ({}) vào:\n{}", m.items.iter().map(|i| i.files).sum::<u64>(), gb(m.items.iter().map(|i| i.bytes).sum()), dir.display());
                    if gone > 0 { text += &format!("\n\nCòn {gone} file không đọc được, ví dụ:\n{}", m.missed.iter().take(4).cloned().collect::<Vec<_>>().join("\n")); }
                    if m.cloud > 0 { text += &format!("\n\n{} file OneDrive chỉ có trên đám mây nên không chép.", m.cloud); }
                    let title = if gone > 0 { "Sao lưu chưa đủ" } else { "Đã sao lưu xong" };
                    show(&ui, move |s| { s.set_title(title.into()); s.set_message(text.into()); s.set_dialog("info".into()); });
                    check(&ui, c);
                }
                Err(e) => fail_as(&ui, "Chưa sao lưu được", upper(e)),
            },
            Task::Restore(dir) => match restore(&ui, &dir, &stop) {
                Ok(text) => show(&ui, move |s| { s.set_title("Kết quả khôi phục".into()); s.set_message(text.into()); s.set_dialog("info".into()); }),
                Err(e) => fail_as(&ui, "Chưa khôi phục được", upper(e)),
            },
            Task::Download(c) => {
                let result = store::catalog().and_then(|all| all.pick(&c.pick.split(',').filter(|p| !p.is_empty()).collect::<Vec<_>>())).and_then(|p| store::ensure(&p, &|step, ratio| progress(&ui, &stop, step, ratio)));
                match result {
                    Ok(()) => show(&ui, |s| { s.set_title("Đã tải xong".into()); s.set_message("Mọi phần mềm đã chọn đều có trong kho, lần sau không phải tải lại.".into()); s.set_dialog("info".into()); }),
                    Err(e) => fail_as(&ui, "Chưa tải được hết", e),
                }
                check(&ui, c);
            }
            Task::Windows(id, mut c) => {
                let got = store::catalog().and_then(|all| all.windows.iter().find(|w| w.id == id).cloned().ok_or("danh mục không có bộ cài này".into())).and_then(|w| store::fetch_windows(&w, &|step, ratio| progress(&ui, &stop, step, ratio)));
                match got {
                    Ok(f) => {
                        c.iso = f.to_string_lossy().into_owned();
                        let path = c.iso.clone();
                        show(&ui, move |s| { s.set_iso(path.into()); s.set_dialog("".into()); s.set_busy(true); });
                        open(&ui, c);
                    }
                    Err(e) => { fail_as(&ui, "Chưa tải được bộ cài", e); check(&ui, c); }
                }
                windows(&ui);
            }
            Task::SaveKeys(dir, mut c) => {
                match bitlocker::save(&dir, c.target.chars().next().unwrap_or('C')) {
                    Ok(f) => {
                        c.keys = f.to_string_lossy().into_owned();
                        let text = c.keys.clone();
                        show(&ui, move |s| { s.set_keys(text.as_str().into()); s.set_title("Đã lưu mã khôi phục".into()); s.set_message(format!("{text}\n\nCài xong, bấm đúp vào ổ bị khoá, chọn More options, Enter recovery key, rồi nhập 48 số trong file này. Giữ file cẩn thận: mất mã là mất dữ liệu trên ổ đó.").into()); s.set_dialog("info".into()); });
                    }
                    Err(e) => fail_as(&ui, "Chưa lưu được mã khôi phục", upper(e)),
                }
                check(&ui, c);
            }
            Task::Decrypt(l, c) => {
                match bitlocker::decrypt(l, &|step, ratio| progress(&ui, &stop, step, ratio)) {
                    Ok(()) => show(&ui, move |s| { s.set_title("Đã tắt BitLocker".into()); s.set_message(format!("Ổ {l}: không còn mã hoá. Cài xong Windows là dùng được ngay.").into()); s.set_dialog("info".into()); }),
                    Err(e) => fail_as(&ui, "Chưa tắt xong BitLocker", upper(e)),
                }
                check(&ui, c);
            }
            Task::PowerOff => if !caiwin_setup::hidden("shutdown.exe").args(["/s", "/t", "0"]).status().is_ok_and(|s| s.success()) { fail(&ui, "Không tắt máy được. Hãy tự tắt máy rồi tháo ổ.".into()); },
            Task::Cancel => match prepare::pending().ok_or("không còn lần cài nào đang chờ".to_string()).and_then(|l| prepare::cancel(&[("stage".to_owned(), l.to_string())].into())) {
                Ok(m) => show(&ui, move |s| { s.set_title("Đã huỷ".into()); s.set_message(m.into()); s.set_dialog("info".into()); s.invoke_changed(); }),
                Err(e) => fail(&ui, format!("Không huỷ được: {e}")),
            },
            Task::Reboot if machine::is_winpe() => if !pe::reboot() { fail_as(&ui, "Đã cài xong Windows", "Không tự khởi động lại được. Hãy bấm nút khởi động lại của máy.".into()); },
            Task::Reboot => if !caiwin_setup::hidden("shutdown.exe").args(["/r", "/t", "0"]).status().is_ok_and(|s| s.success()) { fail(&ui, "Không khởi động lại được. Hãy tự khởi động lại máy, quá trình cài sẽ bắt đầu.".into()); },
        }
    }
}

fn progress(ui: &Weak<MainWindow>, stop: &AtomicBool, step: &str, ratio: f32) -> bool {
    let step = step.to_owned();
    show(ui, move |s| { s.set_step(step.into()); s.set_ratio(ratio); });
    !stop.load(Ordering::Relaxed)
}

fn upper(mut e: String) -> String {
    if let Some(c) = e.chars().next() { e.replace_range(..c.len_utf8(), &c.to_uppercase().to_string()); }
    e
}

/// Dữ liệu có trên máy, cho Tab 2. Tính dung lượng sau, vì có thể lâu.
fn data(ui: &Weak<MainWindow>, c: &mut Choice) {
    let all = backup::sources(c.target.chars().next().unwrap_or('C'));
    let list = |g: Group, sizes: &std::collections::HashMap<String, u64>| all.iter().filter(|s| s.group == g).map(|s| {
        let size = match sizes.get(s.id) { None => "đang tính".into(), Some(0) if s.id == "wifi" => String::new(), Some(0) => "Trống".into(), Some(&n) if n < 1 << 30 => format!("{} MB", n.div_ceil(1 << 20)), Some(&n) => gb(n) };
        let note = [size, s.note.clone()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(". ");
        Item { id: s.id.into(), name: s.name.into(), note: note.into(), on: s.recommend && sizes.get(s.id) != Some(&0) || s.id == "wifi", recommend: s.recommend, risk: false }
    }).collect::<Vec<_>>();
    let put = |sizes: std::collections::HashMap<String, u64>| {
        let (f, p, d) = (list(Group::Folder, &sizes), list(Group::App, &sizes), list(Group::Driver, &sizes));
        let on: Vec<String> = f.iter().chain(&p).chain(&d).filter(|i| i.on).map(|i| i.id.to_string()).collect();
        show(ui, move |s| { s.set_folders(model(f)); s.set_programs(model(p)); s.set_copy_drivers(model(d)); });
        on
    };
    put(Default::default());
    c.copy = put(backup::sizes(&all.iter().map(|s| s.id).collect::<Vec<_>>()));
}

fn save(ui: &Weak<MainWindow>, c: &Choice, stop: &AtomicBool) -> Result<(PathBuf, backup::Manifest), String> {
    backup::backup(std::path::Path::new(&c.copy_to), &c.copy.iter().map(String::as_str).collect::<Vec<_>>(), &|step, ratio| progress(ui, stop, step, ratio))
}

fn restore(ui: &Weak<MainWindow>, dir: &std::path::Path, stop: &AtomicBool) -> Result<String, String> {
    let m = backup::open(dir)?;
    let mut lines = vec![format!("Bản sao lưu của máy {}, {}", m.pc, m.made)];
    for i in m.items.iter().filter(|i| i.files > 0) {
        if stop.load(Ordering::Relaxed) { lines.push("Đã dừng theo yêu cầu. Khôi phục lại lần nữa sẽ làm tiếp.".into()); break; }
        lines.push(match backup::restore(dir, &i.id, &|step, ratio| progress(ui, stop, step, ratio)) { Ok(n) if n.is_empty() => format!("{}: xong", i.name), Ok(n) => format!("{}: xong. {}", i.name, upper(n)), Err(e) => format!("{}: LỖI, {e}", i.name) });
    }
    Ok(lines.join("\n"))
}

/// Vì sao chưa sao lưu được. None: được.
fn copy_problem(c: &Choice) -> Option<String> {
    if c.copy.is_empty() { return Some("Chưa chọn dữ liệu nào".into()); }
    if c.copy_to.is_empty() { return None; }
    if c.copy_to.to_uppercase().starts_with(&c.target.to_uppercase()) { return Some(format!("Nơi lưu đang ở ổ {}:, ổ này sẽ bị xoá khi cài Windows. Hãy chọn ổ khác hoặc USB", c.target)); }
    None
}

/// Nạp danh mục cho Tab 3, đánh dấu sẵn các mục khuyên dùng.
fn catalog(ui: &Weak<MainWindow>, c: &mut Choice) {
    let all = match store::catalog() { Ok(a) => a, Err(e) => { fail_as(ui, "Danh mục phần mềm có lỗi", format!("{e}. Phần \"Sau khi cài\" tạm thời không dùng được.")); return; } };
    let item = |id: &str, name: &str, note: String, recommend, risk| Item { id: id.into(), name: name.into(), note: note.into(), on: recommend, recommend, risk };
    let apps: Vec<_> = all.apps.iter().map(|a| item(&a.id, &a.name, a.note.clone(), a.recommend, false)).collect();
    let tweaks: Vec<_> = all.tweaks.iter().map(|t| item(&t.id, &t.name, t.note.clone(), t.recommend, t.risk)).collect();
    let bloat: Vec<_> = all.bloat.iter().map(|b| item(&b.id, &b.name, b.note.clone(), b.recommend, false)).collect();
    let mut offices = vec![item("", "Không cài", String::new(), false, false)];
    offices.extend(all.office.iter().map(|o| item(&o.id, &o.name, o.note.clone(), false, false)));
    c.pick = apps.iter().chain(&tweaks).chain(&bloat).filter(|i| i.on).map(|i| i.id.as_str()).collect::<Vec<_>>().join(",");
    show(ui, move |s| { s.set_apps(model(apps)); s.set_tweaks(model(tweaks)); s.set_bloat(model(bloat)); s.set_offices(model(offices)); });
}

/// Danh sách ứng dụng của bản Office đang chọn. Đổi bản thì giữ các ô đã đánh dấu.
pub fn office_parts(s: &S) {
    let id = s.get_offices().row_data(s.get_office() as usize).map(|o| o.id.to_string()).unwrap_or_default();
    let Some(o) = store::catalog().ok().and_then(|c| c.office.into_iter().find(|o| o.id == id)) else { return };
    let mut on: Vec<String> = s.get_parts().iter().filter(|p| p.on && o.parts.contains(&p.id.to_string())).map(|p| p.id.into()).collect();
    if on.is_empty() { on = OFFICE_DEFAULT.map(String::from).to_vec(); }
    s.set_parts(model(o.parts.iter().map(|p| Item { id: p.into(), name: p.into(), on: on.contains(p), ..Item::default() }).collect()));
}

/// Các bộ cài Windows trong menu "Tải về".
fn windows(ui: &Weak<MainWindow>) {
    let Ok(all) = store::catalog() else { return };
    let rows: Vec<_> = all.windows.iter().map(|w| {
        let have = store::windows_file(w).is_ok_and(|f| f.is_file());
        let from = if have { "Có sẵn trong kho".into() } else { format!("Tải {}", gb(u64::from(w.mb) << 20)) };
        Item { id: w.id.as_str().into(), name: w.name.as_str().into(), note: format!("{from}. {}", w.note).into(), ..Item::default() }
    }).collect();
    show(ui, move |s| s.set_windows(model(rows)));
}

/// Ghi dưới từng phần mềm: có sẵn trong kho hay phải tải bao nhiêu. Tính lại câu tổng kết.
fn count(ui: &Weak<MainWindow>, c: &Choice) {
    let (Ok(all), Ok(kho)) = (store::catalog(), store::dir()) else { return };
    let Ok(picked) = all.pick(&c.pick.split(',').filter(|p| !p.is_empty()).collect::<Vec<_>>()) else { return };
    let missing = store::size(&picked).map_or(0, |s| s.1);
    let where_from = |has: bool, mb: u32| if has { "có sẵn trong kho".to_string() } else { format!("tải {mb} MB") };
    let notes: Vec<String> = all.apps.iter().map(|a| if a.url.is_none() { a.note.clone() } else { format!("{}, {}", a.note, where_from(store::has_app(&kho, a), a.mb)) }).collect();
    let offices: Vec<String> = all.office.iter().map(|o| format!("{}. {}", o.note, if store::has_office(&kho, o) { "Có sẵn trong kho".into() } else { format!("Tải khoảng {}", gb(u64::from(o.mb) << 20)) })).collect();
    let (a, t, b) = (picked.apps.len() + picked.office.len(), picked.tweaks.len(), picked.bloat.len());
    let summary = if missing > 0 { format!("Phải tải {}", if missing < 1 << 30 { format!("{} MB", missing >> 20) } else { gb(missing) }) } else { String::new() };
    show(ui, move |s| {
        for (n, note) in notes.into_iter().enumerate() { if let Some(mut i) = s.get_apps().row_data(n) { i.note = note.into(); s.get_apps().set_row_data(n, i); } }
        for (n, note) in offices.into_iter().enumerate() { if let Some(mut i) = s.get_offices().row_data(n + 1) { i.note = note.into(); s.get_offices().set_row_data(n + 1, i); } }
        s.set_app_count(format!("Đã chọn {a}").into()); s.set_tweak_count(format!("Đã chọn {t}").into()); s.set_bloat_count(format!("Đã chọn {b}").into());
        s.set_after_summary(summary.into()); s.set_missing(missing > 0);
    });
}

/// Ứng dụng rác không có trong bộ cài thì bỏ chọn và nói rõ. Vẫn chọn lại được, vì Windows có thể tự tải về sau.
fn scan(ui: &Weak<MainWindow>, c: &mut Choice) {
    let (Ok(have), Ok(all)) = (prepare::packages(&c.options(), c.edition), store::catalog()) else { return };
    let inside: Vec<bool> = all.bloat.iter().map(|b| b.packages.iter().any(|p| have.contains(&p.to_lowercase())) || !b.steps.is_empty()).collect();
    let gone: Vec<&str> = all.bloat.iter().zip(&inside).filter(|(_, i)| !**i).map(|(b, _)| b.id.as_str()).collect();
    c.pick = c.pick.split(',').filter(|p| !gone.contains(p)).collect::<Vec<_>>().join(",");
    let notes: Vec<String> = all.bloat.iter().map(|b| b.note.clone()).collect();
    show(ui, move |s| for (n, (inside, note)) in inside.into_iter().zip(notes).enumerate() {
        let Some(mut i) = s.get_bloat().row_data(n) else { continue };
        if !inside { i.on = false; }
        i.note = if inside { note } else { "Không có trong bộ cài này".into() }.into();
        s.get_bloat().set_row_data(n, i);
    });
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
    let size = if machine::is_winpe() { String::new() } else { drivers::estimate(Keep::All).map_or("Không đọc được kho driver".into(), |b| format!("Khoảng {}", gb(b))) };
    show(ui, move |s| {
        s.set_cpu(cpu.into()); s.set_ram(format!("{ram} GB").into()); s.set_gpu(gpu.into());
        s.set_secure(match secure { Some(true) => "Đang bật", Some(false) => "Đang tắt", None => "Không hỗ trợ" }.into());
        s.set_vmd(vmd); s.set_oem(if oem { "Có" } else { "Không có" }.into());
        s.set_driver_size(size.into());
        if s.get_pc().is_empty() && !s.get_other() && !s.get_pe() { s.set_pc(pc.as_str().into()); }
        s.set_this_pc(pc.into());
    });
    if let Some(l) = prepare::pending().filter(|_| !machine::is_winpe()) { ready(ui, l); }
}

fn open(ui: &Weak<MainWindow>, mut c: Choice) {
    match prepare::images(&c.options()) {
        Ok(all) => {
            // Ưu tiên bản Pro, vì tiệm hay dùng; người dùng đổi được.
            let first = all.iter().position(|i| i.name.ends_with(" Pro")).unwrap_or(0);
            let ids: Vec<i32> = all.iter().map(|i| i.index as i32).collect();
            c.edition = ids.get(first).copied().unwrap_or(1) as u32;
            let names: Vec<SharedString> = all.iter().map(|i| format!("{} (build {})", i.name, i.build).into()).collect();
            show(ui, move |s| { s.set_editions(model(names)); s.set_edition_ids(model(ids)); s.set_edition(first as i32); });
            scan(ui, &mut c);
            check(ui, c);
        }
        Err(e) => {
            show(ui, |s| s.set_editions(model(vec![])));
            // Vẫn hiện các ổ trong máy; lỗi của bộ cài nói sau cùng.
            check(ui, c);
            show(ui, move |s| s.set_problem(format!("Không đọc được bộ cài: {e}").into()));
        }
    }
}

/// Dung lượng ghi trên vỏ ổ cứng: 1 GB = 10^9 byte.
fn label(bytes: u64) -> String { if bytes < 1_000_000_000_000 { format!("{:.0} GB", bytes as f64 / 1e9) } else { format!("{:.1} TB", bytes as f64 / 1e12).replace('.', ",").replace(",0 ", " ") } }

/// Các ổ cho kiểu cài lên cả ổ.
fn whole_disks(all: &[other::Choice]) -> Vec<DiskRow> {
    all.iter().map(|c| {
        let total: u64 = c.partitions.iter().map(|p| p.reference.size).sum::<u64>().max(1);
        let parts = c.partitions.iter().filter(|p| p.boots || p.reference.size > 32 << 20).map(|p| {
            let letter = volume::find(p).and_then(|v| volume::letter(&v)).map(|l| l[..2].to_owned());
            let size = if p.reference.size < 1 << 30 { format!("{} MB", p.reference.size >> 20) } else { gb(p.reference.size) };
            PartRow { name: letter.unwrap_or(if !p.boots { "Ẩn" } else if p.reference.id.is_mbr() { "Khởi động" } else { "EFI" }.into()).into(), info: size.into(), weight: (p.reference.size as f32 / total as f32).sqrt(), ..PartRow::default() }
        }).collect();
        DiskRow { id: c.disk.id().into(), name: format!("{} ({})", c.disk.model, label(c.disk.size)).into(), title: format!("{}{}", c.contents(), if c.disk.external { ", cắm qua USB" } else { "" }).into(), reason: c.locked.clone().unwrap_or_default().into(), parts: model(parts) }
    }).collect()
}

fn check_other(ui: &Weak<MainWindow>, mut c: Choice) {
    // Bộ cài không mở được thì vẫn phải hiện các ổ.
    let all = other::disks(&c.options()).or_else(|_| other::disks(&Opt::new()));
    if !all.as_ref().is_ok_and(|a| a.iter().any(|d| d.disk.id() == c.disk && d.locked.is_none())) { c.disk = String::new(); }
    let result = if let Err(e) = &all { Err(e.clone()) }
        else if c.iso.is_empty() { Err("Chọn hoặc tải bộ cài Windows để bắt đầu".into()) }
        else if c.disk.is_empty() { Err(if c.pe { "Chọn ổ cứng cài Windows ở mục 2" } else { "Chọn ổ cứng nhận Windows ở mục 2" }.into()) }
        else { other::Plan::new(&c.options()).map(|p| (summary_other(&c, &p), p.notes().join(" "), p.old_drivers())) };
    let old = if !c.pe { None } else { let on = all.as_ref().ok().and_then(|a| a.iter().find(|d| d.disk.id() == c.disk)).map(|d| pe::windows_on(d.disk.number, None).is_some()); Some(driver_text(&c, on, result.as_ref().ok().map(|r| r.2))) };
    show(ui, move |s| {
        if let Some(t) = old { s.set_driver_size(t.into()); }
        let rows = whole_disks(&all.unwrap_or_default());
        if let Some(d) = rows.iter().find(|d| d.id == c.disk.as_str()) { s.set_disk_name(d.name.clone()); }
        s.set_disks(model(rows)); s.set_disk(c.disk.into());
        let (problem, warning) = match result { Ok((text, notes, _)) => { s.set_summary(text.into()); (String::new(), notes) } Err(e) => (upper(e), String::new()) };
        s.set_problem(problem.into()); s.set_warning(warning.into());
        s.set_busy(false);
    });
}

/// Lời giải thích ở mục driver khi chạy trong WinPE. on: ổ đã chọn có Windows cũ không; None: chưa chọn ổ.
fn driver_text(c: &Choice, on: Option<bool>, got: Option<(usize, u64)>) -> String {
    match (on, got) {
        (None, _) => "Lấy từ Windows cũ trước khi xoá.".into(),
        (Some(false), _) => "Không thấy Windows 10, 11 cũ ở chỗ đã chọn nên không có driver để lấy.".into(),
        (_, Some((n, bytes))) if c.drivers == "all" => format!("Lấy {n} gói, {} từ Windows cũ trước khi xoá.", if bytes < 1 << 30 { format!("{} MB", bytes.div_ceil(1 << 20)) } else { gb(bytes) }),
        _ => "Lấy từ Windows cũ trước khi xoá.".into(),
    }
}

/// WinPE, cài vào một phân vùng.
fn check_place(ui: &Weak<MainWindow>, mut c: Choice) {
    let all = pe::places(&c.options()).or_else(|_| pe::places(&Opt::new()));
    let found = all.as_ref().ok().and_then(|a| a.iter().flat_map(|d| &d.places).find(|p| p.id == c.place && p.locked.is_none())).cloned();
    if found.is_none() { c.place = String::new(); }
    let name = found.as_ref().map_or(String::new(), |p| p.letter.map_or("phân vùng đã chọn".into(), |l| format!("ổ {l}:")));
    let note = found.as_ref().map_or(String::new(), |p| place_note(&name, p));
    let result = if let Err(e) = &all { Err(e.clone()) }
        else if c.iso.is_empty() { Err("Chọn hoặc tải bộ cài Windows để bắt đầu".into()) }
        else if c.place.is_empty() { Err("Chọn phân vùng cài Windows ở mục 2".into()) }
        else { other::Plan::new(&c.options()).map(|p| (summary_pe(&c, &p, &note), p.notes().join(" "), p.old_drivers())) };
    let drivers = driver_text(&c, found.as_ref().map(|p| p.windows), result.as_ref().ok().map(|r| r.2));
    show(ui, move |s| {
        let rows = all.unwrap_or_default().iter().map(|d| {
            let total: u64 = d.places.iter().map(|p| p.partition.reference.size).sum::<u64>().max(1);
            let parts = d.places.iter().filter(|p| p.partition.boots || p.partition.reference.size > 32 << 20).map(|p| {
                let size = p.partition.reference.size;
                let name = p.letter.map_or(if p.partition.boots && !p.partition.reference.id.is_mbr() { "EFI".into() } else { "Ẩn".to_string() }, |l| format!("{l}:"));
                PartRow { id: if p.locked.is_none() { p.id.as_str() } else { "" }.into(), name: if p.windows { format!("{name} Windows cũ") } else { name }.into(),
                    info: if size < 1 << 30 { format!("{} MB", size >> 20) } else { gb(size) }.into(), weight: (size as f32 / total as f32).sqrt(), ..PartRow::default() }
            }).collect();
            DiskRow { name: format!("{} ({})", d.disk.model, label(d.disk.size)).into(), reason: d.locked.as_ref().map_or(String::new(), |_| if d.disk.external || d.disk.removable { "Cắm qua USB, không chọn được" } else { "Đĩa động, không chọn được" }.into()).into(), parts: model(parts), ..DiskRow::default() }
        }).collect();
        s.set_disks(model(rows)); s.set_place(c.place.into()); s.set_place_name(name.into()); s.set_place_note(note.into()); s.set_driver_size(drivers.into());
        let (problem, warning) = match result { Ok((text, notes, _)) => { s.set_summary(text.into()); (String::new(), notes) } Err(e) => (upper(e), String::new()) };
        s.set_problem(problem.into()); s.set_warning(warning.into());
        s.set_busy(false);
    });
}

/// Những gì sẽ mất, để người dùng nhận ra đúng phân vùng.
fn place_note(name: &str, p: &pe::Place) -> String {
    let used = match p.used { Some(n) => format!("đang dùng {} / {}", gb(n), gb(p.partition.reference.size)), None if p.bitlocker => "đang khoá BitLocker, không xem được bên trong".into(), None => "không đọc được bên trong".into() };
    let who = if p.users.is_empty() { String::new() } else { format!(". Tài khoản: {}", p.users.join(", ")) };
    upper(format!("{name} {used}{}{who}. Tất cả sẽ mất.", if p.windows { ", có Windows cũ" } else { "" }))
}

fn summary_pe(c: &Choice, p: &other::Plan, what: &str) -> String {
    let (n, bytes) = p.old_drivers();
    let drivers = if n == 0 { "không nạp driver cũ".into() } else { format!("nạp lại {n} gói ({} MB) của Windows cũ", bytes.div_ceil(1 << 20)) };
    let extra = if c.driver_dir.is_empty() { String::new() } else { format!(", thêm từ {}", c.driver_dir) };
    format!("{what}\nTrên ổ cứng: {} ({})\n\nCài: {}\nTừ file: {}\nDriver: {drivers}{extra}\nSau khi cài: {}\nKHÔNG sao lưu dữ liệu trước khi cài\n\nĐừng rút ổ chứa bộ cài và đừng tắt máy khi đang cài. Xong thì máy tự khởi động lại.",
        p.place().disk().model, label(p.place().disk().size), p.edition(), c.iso, after_text(p.chosen()))
}

fn after_text(c: &caiwin_core::catalog::Catalog) -> String {
    let (a, t, b) = (c.apps.len() + c.office.len(), c.tweaks.len(), c.bloat.len());
    if a + t + b == 0 { "không làm gì thêm".into() } else { format!("{a} phần mềm, {t} tuỳ chỉnh, gỡ {b} ứng dụng") }
}

fn summary_other(c: &Choice, p: &other::Plan) -> String {
    let other::Place::Disk(d) = p.place() else { return String::new() };
    if c.pe { return summary_pe(c, p, &format!("{}. Mọi thứ trên ổ này sẽ mất.\nKiểu khởi động: {}", d.contents(), if c.bios { "BIOS đời cũ" } else { "UEFI" })); }
    format!("{}. Mọi thứ trên ổ này sẽ mất.\nSố ổ: {}\n\nCài: {}\nTừ file: {}\nMáy nhận ổ: {}\nDriver: {}\nLàm ở máy nhận ổ: {}\n\nMáy đang dùng không bị thay đổi, không phải khởi động lại.",
        d.contents(), d.disk.serial, p.edition(), c.iso, if c.bios { "BIOS đời cũ" } else { "UEFI" }, if c.driver_dir.is_empty() { "không nạp" } else { &c.driver_dir }, after_text(p.chosen()))
}

fn start_other(ui: &Weak<MainWindow>, c: &Choice, stop: &AtomicBool) -> Result<String, String> {
    // Để trống tên: mỗi máy nhận một tên khác nhau, không trùng trong mạng.
    check_names(if c.pc.is_empty() { "PC" } else { &c.pc }, &c.user)?;
    let xml = Unattend { computer_name: if c.pc.is_empty() { "*" } else { &c.pc }, user: &c.user, password: &c.password, time_zone: "SE Asia Standard Time", prevent_encryption: c.no_encrypt, first_logon: &[AFTER] }.to_xml();
    let file: PathBuf = std::env::temp_dir().join(format!("caiwin-{}.xml", std::process::id()));
    std::fs::write(&file, xml).map_err(|e| format!("ghi thiết lập: {e}"))?;
    let mut opt = c.options();
    opt.insert("unattend".into(), file.to_string_lossy().into_owned());
    let result = other::Plan::new(&opt).and_then(|p| p.execute(&|step, ratio| progress(ui, stop, step, ratio)).map(|n| (p.place().disk().model.clone(), n)));
    let _ = std::fs::remove_file(&file); // có mật khẩu dạng chữ thường
    if c.pe { return result.map(|(_, notes)| [vec!["Lần bật đầu tiên Windows tự cài nốt, không cần thao tác.\n\nNếu máy lại vào WinPE, hãy rút USB khởi động ra rồi bật lại.".to_string()], notes].concat().join("\n\n")); }
    result.map(|(name, notes)| [vec![format!("Tắt máy, tháo ổ {name} rồi lắp sang máy kia. Lần bật đầu tiên Windows tự cài nốt, không cần thao tác.\n\nĐừng khởi động máy này từ ổ đó, vì Windows sẽ nhận driver của máy này.")], notes].concat().join("\n\n"))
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
        let parts = mine.iter().filter(|p| p.boots || p.reference.size > 32 << 20).map(|p| {
            let letter = volume::find(p).and_then(|v| volume::letter(&v)).and_then(|l| l.chars().next());
            let size = if p.reference.size < 1 << 30 { format!("{} MB", p.reference.size >> 20) } else { gb(p.reference.size) };
            PartRow { letter: letter.map(String::from).unwrap_or_default().into(), name: letter.map_or(if p.boots { if p.reference.id.is_mbr() { "Khởi động".into() } else { "EFI".into() } } else { "Ẩn".into() }, |l| format!("{l}:")).into(), info: size.into(),
                // Căn bậc hai: ổ nhỏ vẫn đủ rộng để đọc.
                weight: (p.reference.size as f32 / total as f32).sqrt(), target: letter == Some(target), ..PartRow::default() }
        }).collect();
        DiskRow { title: format!("Đĩa {n}, {}", gb(total)).into(), parts: model(parts), ..DiskRow::default() }
    }).collect()
}

/// Đọc lại máy và nói rõ vì sao chưa cài được.
fn check(ui: &Weak<MainWindow>, mut c: Choice) {
    count(ui, &c);
    let copying = copy_problem(&c);
    { let (problem, n) = (copying.clone().unwrap_or_default(), c.copy.len()); show(ui, move |s| { s.set_copy_problem(problem.into()); s.set_copy_size(format!("Đã chọn {n} mục").into()); }); }
    if c.other { return check_other(ui, c); }
    if c.pe { return check_place(ui, c); }
    let target = c.target.chars().next().unwrap_or('C');
    let mut opt = c.options();
    let need = if c.iso.is_empty() { Ok(0) } else { prepare::need(&opt) };
    let rows = prepare::drives(&opt);
    let locks = bitlocker::drives();
    let secret: Vec<_> = locks.as_ref().map(|l| bitlocker::others(l, target)).unwrap_or_default().into_iter().map(|d| {
        let (note, can) = match d.state() { bitlocker::State::Locked => ("Đang bị khoá sẵn. Muốn giữ dữ liệu thì mở khoá trong Explorer trước".into(), false), bitlocker::State::Decrypting(n) => (format!("Đang giải mã, xong {n}%"), true), _ => ("Đang bật".to_string(), d.name().len() == 2) };
        DriveRow { letter: d.name().into(), detail: note.into(), reason: if can { "" } else { "-" }.into() }
    }).collect();
    let locked_copy = c.auto_copy && secret.iter().any(|d| !c.copy_to.is_empty() && c.copy_to.to_uppercase().starts_with(d.letter.as_str()));
    let bitlocker = rows.as_ref().ok().and_then(|d| d.iter().find(|d| d.target)).map_or("Không rõ", |d| if d.bitlocker { "Đang bật" } else { "Đang tắt" });
    let size = *need.as_ref().unwrap_or(&0);
    let list = rows.as_ref().map(|d| d.iter().map(|d| (d.letter, d.free, d.problem(size))).collect::<Vec<_>>()).unwrap_or_default();
    // Chỉ gợi ý sẵn khi người dùng chưa chọn hoặc lựa chọn cũ không còn dùng được.
    let usable = |l: &str| l == "new" || list.iter().any(|(d, _, p)| l == d.to_string() && p.is_none());
    if !usable(&c.stage) {
        c.stage = String::new();
        opt.insert("stage".into(), String::new());
    }
    let result = if c.iso.is_empty() { Err("Chọn hoặc tải bộ cài Windows để bắt đầu".into()) }
        else if let Err(e) = &need { Err(e.clone()) }
        else if let Err(e) = &rows { Err(e.clone()) }
        else if let Some(why) = copying.filter(|_| c.auto_copy) { Err(format!("Mục Sao lưu: {why}")) }
        else if c.auto_copy && c.copy_to.is_empty() { Err("Chọn nơi lưu ở mục Sao lưu, hoặc tắt sao lưu trước khi cài".into()) }
        else if locked_copy { Err("Nơi sao lưu nằm trên ổ bật BitLocker, Windows mới không tự mở được. Hãy chọn ổ khác hoặc USB".into()) }
        else if c.stage.is_empty() { Err("Chọn nơi chứa file cài ở mục 3".into()) }
        else { Plan::new(&opt).map(|p| (summary(&c, &p), p.source_lost(), p.bitlocker().join(" "))) };
    let drives: Vec<_> = list.into_iter().filter(|(l, ..)| *l != target).map(|(l, free, p)| DriveRow { letter: l.to_string().into(), detail: format!("Trống {}", gb(free)).into(), reason: p.unwrap_or_default().into() }).collect();
    show(ui, move |s| {
        s.set_disks(model(disks(target)));
        s.set_drives(model(drives));
        s.set_bitlocker(bitlocker.into());
        s.set_secret(model(secret));
        s.set_need(if size == 0 { String::new() } else { gb(size) }.into());
        s.set_stage(c.stage.into());
        let mut warnings = Vec::new();
        match result {
            Ok((summary, lost, notes)) => {
                if !notes.is_empty() { warnings.push(notes); }
                if lost { warnings.push(format!("File ISO đang nằm trên ổ {target}:, file này sẽ mất sau khi cài.")); }
                s.set_summary(summary.into()); s.set_problem("".into());
            }
            Err(e) => s.set_problem(upper(e).into()),
        }
        s.set_warning(warnings.join(" ").into());
        s.set_busy(false);
    });
}

/// Nội dung hộp xác nhận, viết cho người không rành kỹ thuật.
fn summary(c: &Choice, p: &Plan) -> String {
    let store = if c.stage == "new" { format!("Tạo ổ cài đặt {} lấy từ ổ {}:, cài xong {}.", gb(p.need()), c.target, if c.keep { "giữ lại" } else { "tự trả lại" }) }
        else { format!("File cài để tạm ở ổ {}:, dữ liệu trên ổ này giữ nguyên.", c.stage) };
    let after = after_text(p.chosen());
    let saving = if c.auto_copy { format!("Sao lưu {} mục vào {} trước, rồi tự khôi phục\n", c.copy.len(), c.copy_to) } else { "KHÔNG sao lưu dữ liệu trước khi cài\n".into() };
    let drivers = match c.drivers.as_str() { "all" => "nạp lại tất cả driver của máy", "storage" => "chỉ nạp driver ổ cứng", _ => "không nạp driver của máy" };
    format!("Mọi thứ trên ổ {}: ({}) sẽ mất, gồm Desktop, Documents, Downloads và phần mềm đã cài.\n\nCài: {}\nTừ file: {}\nDriver: {drivers}\nSau khi cài: {after}\n{saving}{store}", c.target, gb(p.target_size()), p.edition(), c.iso)
}

fn start(ui: &Weak<MainWindow>, c: &Choice, stop: &AtomicBool) -> Result<char, String> {
    check_names(&c.pc, &c.user)?;
    let xml = Unattend { computer_name: &c.pc, user: &c.user, password: &c.password, time_zone: "SE Asia Standard Time", prevent_encryption: c.no_encrypt, first_logon: &[FINISH, AFTER] }.to_xml();
    let file: PathBuf = std::env::temp_dir().join(format!("caiwin-{}.xml", std::process::id()));
    std::fs::write(&file, xml).map_err(|e| format!("ghi thiết lập: {e}"))?;
    let mut opt = c.options();
    opt.insert("unattend".into(), file.to_string_lossy().into_owned());
    if c.auto_copy {
        // Thiếu một file cũng dừng: sau bước này bản gốc sẽ bị xoá.
        let kept = Plan::new(&opt).and_then(|_| save(ui, c, stop)).and_then(|(dir, m)| match m.missed.first() { None => Ok(dir), Some(f) => Err(format!("còn {} file chưa sao lưu được, ví dụ {f}. Hãy đóng chương trình đang dùng file đó, hoặc bỏ chọn thư mục chứa nó", m.missed.len())) });
        match kept { Ok(dir) => { opt.insert("restore".into(), dir.to_string_lossy().into_owned()); } Err(e) => { let _ = std::fs::remove_file(&file); return Err(e); } }
    }
    let result = Plan::new(&opt).and_then(|p| p.execute(&|step, ratio| progress(ui, stop, step, ratio)));
    let _ = std::fs::remove_file(&file); // có mật khẩu dạng chữ thường
    result
}
