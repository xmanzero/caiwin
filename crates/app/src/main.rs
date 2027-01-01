//! Giao diện chính. Mọi việc chậm chạy ở một luồng riêng, lần lượt từng việc.
#![windows_subsystem = "windows"]
slint::include_modules!();
mod after;
mod work;

use slint::{ComponentHandle, Model};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc};
use work::{Choice, Task};

/// CAIWIN_ANH=thư mục: chụp màn hình ra file .ppm sau vài giây rồi thoát. Dùng để thử giao diện.
fn capture(ui: &MainWindow, dir: String) {
    let (weak, timer, mut step) = (ui.as_weak(), Box::leak(Box::new(slint::Timer::default())), 0);
    let wait = std::env::var("CAIWIN_CHO").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(1), move || {
        let Some(ui) = weak.upgrade() else { return };
        step += 1;
        if let Some(tab) = std::env::var("CAIWIN_TAB").ok().and_then(|v| v.parse().ok()) { ui.set_tab(tab); }
        if let (true, Some(n)) = (step == wait - 1, std::env::var("CAIWIN_OFFICE").ok().and_then(|v| v.parse().ok())) { let s = ui.global::<S>(); s.set_office(n); s.invoke_office_changed(); }
        if step < wait { return; }
        if let Ok(img) = ui.window().take_snapshot() {
            let mut out = format!("P6 {} {} 255\n", img.width(), img.height()).into_bytes();
            out.extend(img.as_slice().iter().flat_map(|p| [p.r, p.g, p.b]));
            let _ = std::fs::write(format!("{dir}/{}.ppm", step - wait + 1), out);
        }
        if step == wait { ui.global::<S>().set_dialog("confirm".into()); } else { let _ = slint::quit_event_loop(); }
    });
}

fn choice(ui: &MainWindow) -> Choice {
    let s = ui.global::<S>();
    let mut pick: Vec<String> = [s.get_apps(), s.get_tweaks(), s.get_bloat()].iter().flat_map(|l| l.iter()).filter(|i| i.on).map(|i| i.id.into()).collect();
    let copy: Vec<String> = [s.get_folders(), s.get_programs(), s.get_extras(), s.get_copy_drivers()].iter().flat_map(|l| l.iter()).filter(|i| i.on).map(|i| i.id.into()).collect();
    let left: Vec<String> = [s.get_folders(), s.get_programs(), s.get_extras()].iter().flat_map(|l| l.iter()).filter(|i| !i.on).map(|i| i.note.split_once("Nằm ở ").map_or(i.name.to_string(), |(_, at)| format!("{} (ở {at})", i.name))).collect();
    pick.extend(s.get_offices().row_data(s.get_office() as usize).filter(|o| !o.id.is_empty()).map(|o| {
        let parts: Vec<_> = s.get_parts().iter().filter(|p| p.on).map(|p| p.id).collect();
        format!("{}:{}", o.id, parts.join("+"))
    }));
    Choice {
        iso: s.get_iso().into(), edition: s.get_edition_ids().row_data(s.get_edition() as usize).unwrap_or(1) as u32, target: s.get_target().into(), stage: s.get_stage().into(), keep: s.get_keep(),
        drivers: s.get_drivers().into(), driver_dir: s.get_driver_dir().into(), keys: s.get_keys().into(),
        other: s.get_other(), disk: s.get_disk().into(), pe: s.get_pe(), place: s.get_place().into(), bios: s.get_bios(),
        pc: s.get_pc().into(), user: s.get_user().into(), password: s.get_password().into(), no_encrypt: s.get_no_encrypt(), pick: pick.join(","), copy, copy_to: s.get_copy_to().into(), auto_copy: s.get_auto_copy(),
        old: s.get_old().into(), old_root: s.get_old_root().into(), account: s.get_account().into(), kept: s.get_kept().into(), left,
        kept_of: s.get_kept_of().into(), old_for: s.get_old_for().into(), listed: s.get_folders().row_count() > 0, olds: s.get_olds().iter().map(|i| (i.id.into(), i.name.into())).collect(),
    }
}

fn main() -> Result<(), slint::PlatformError> {
    if std::env::args().nth(1).as_deref() == Some("sau-cai") { return after::run(); }
    let ui = MainWindow::new()?;
    let (send, tasks) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let worker = { let (weak, stop) = (ui.as_weak(), stop.clone()); std::thread::spawn(move || work::run(tasks, weak, stop)) };
    let s = ui.global::<S>();
    s.set_version(env!("CARGO_PKG_VERSION").into());

    let refresh = { let (weak, send) = (ui.as_weak(), send.clone()); move || if let Some(ui) = weak.upgrade() {
        ui.global::<S>().set_busy(true);
        let _ = send.send(Task::Check(choice(&ui)));
    }};
    s.on_changed(refresh.clone());
    s.on_pick_iso({ let (weak, send) = (ui.as_weak(), send.clone()); move || {
        let Some(ui) = weak.upgrade() else { return };
        let s = ui.global::<S>();
        let Some(f) = rfd::FileDialog::new().set_title("Chọn bộ cài Windows").add_filter("Bộ cài Windows", if s.get_pe() { &["iso", "esd", "wim"][..] } else { &["iso", "esd"] }).set_parent(&ui.window().window_handle()).pick_file() else { return };
        s.set_iso(f.to_string_lossy().as_ref().into());
        s.set_busy(true);
        let _ = send.send(Task::Open(choice(&ui)));
    }});
    s.on_pick_drivers({ let (weak, refresh) = (ui.as_weak(), refresh.clone()); move || {
        let Some(ui) = weak.upgrade() else { return };
        let s = ui.global::<S>();
        let dir = if s.get_driver_dir().is_empty() {
            let Some(d) = rfd::FileDialog::new().set_title("Chọn thư mục driver").set_parent(&ui.window().window_handle()).pick_folder() else { return };
            d.to_string_lossy().into_owned()
        } else { String::new() };
        s.set_driver_dir(dir.into());
        refresh();
    }});
    s.on_start({ let (weak, send, stop) = (ui.as_weak(), send.clone(), stop.clone()); move || {
        let Some(ui) = weak.upgrade() else { return };
        stop.store(false, Ordering::Relaxed);
        let s = ui.global::<S>();
        s.set_run_title(if s.get_other() { format!("Đang cài lên {}", s.get_disk_name()) } else if s.get_pe() { format!("Đang cài Windows vào {}", s.get_place_name()) } else { "Đang chuẩn bị, chưa xoá gì".into() }.into());
        s.set_step("Đang kiểm tra lần cuối".into());
        s.set_ratio(0.0);
        s.set_dialog("run".into());
        let _ = send.send(Task::Prepare(choice(&ui)));
    }});
    s.on_download({ let (weak, send, stop) = (ui.as_weak(), send.clone(), stop.clone()); move || {
        let Some(ui) = weak.upgrade() else { return };
        stop.store(false, Ordering::Relaxed);
        let s = ui.global::<S>();
        s.set_run_title("Đang tải vào kho".into());
        s.set_step("Đang tải phần mềm".into());
        s.set_ratio(0.0);
        s.set_dialog("run".into());
        let _ = send.send(Task::Download(choice(&ui)));
    }});
    s.on_get_windows({ let (weak, send, stop) = (ui.as_weak(), send.clone(), stop.clone()); move |id| {
        let Some(ui) = weak.upgrade() else { return };
        stop.store(false, Ordering::Relaxed);
        let s = ui.global::<S>();
        s.set_run_title("Đang tải bộ cài Windows".into());
        s.set_step("Đang kết nối tới máy chủ".into());
        s.set_ratio(0.0);
        s.set_dialog("run".into());
        let _ = send.send(Task::Windows(id.into(), choice(&ui)));
    }});
    s.on_pick_copy({ let (weak, refresh) = (ui.as_weak(), refresh.clone()); move || {
        let Some(ui) = weak.upgrade() else { return };
        let Some(d) = rfd::FileDialog::new().set_title("Chọn nơi lưu").set_parent(&ui.window().window_handle()).pick_folder() else { return };
        ui.global::<S>().set_copy_to(d.to_string_lossy().as_ref().into());
        ui.global::<S>().set_kept("".into());
        refresh();
    }});
    let begin = { let (weak, send, stop) = (ui.as_weak(), send.clone(), stop.clone()); move |title: &str, task: &dyn Fn(Choice) -> Task| {
        let Some(ui) = weak.upgrade() else { return };
        stop.store(false, Ordering::Relaxed);
        let s = ui.global::<S>();
        s.set_run_title(title.into());
        s.set_step("Đang xem dữ liệu".into());
        s.set_ratio(0.0);
        s.set_dialog("run".into());
        let _ = send.send(task(choice(&ui)));
    }};
    s.on_backup({ let begin = begin.clone(); move || begin("Đang sao lưu", &Task::Backup) });
    s.on_restore({ let (weak, begin) = (ui.as_weak(), begin.clone()); move || {
        let Some(ui) = weak.upgrade() else { return };
        let Some(d) = rfd::FileDialog::new().set_title("Chọn bản sao lưu, trong thư mục CaiWin-SaoLuu").set_parent(&ui.window().window_handle()).pick_folder() else { return };
        begin(if ui.global::<S>().get_pe() { "Đang mở bản sao lưu" } else { "Đang khôi phục" }, &|c| if c.pe { Task::Keep(d.clone(), c) } else { Task::Restore(d.clone()) });
    }});
    s.on_pick_old({ let (weak, send) = (ui.as_weak(), send.clone()); move |old, account| {
        let Some(ui) = weak.upgrade() else { return };
        let s = ui.global::<S>();
        s.set_old(old); s.set_account(account); s.set_kept("".into()); s.set_busy(true);
        let _ = send.send(Task::Old(choice(&ui)));
    }});
    s.on_unlock({ let (weak, send) = (ui.as_weak(), send.clone()); move |l| {
        let Some(ui) = weak.upgrade() else { return };
        ui.global::<S>().set_busy(true);
        if let Some(l) = l.chars().next() { let _ = send.send(Task::Unlock(l, ui.global::<S>().get_unlock_key().into(), choice(&ui))); }
    }});
    s.on_save_keys({ let (weak, send) = (ui.as_weak(), send.clone()); move || {
        let Some(ui) = weak.upgrade() else { return };
        // CAIWIN_MA: để thử giao diện tự động.
        let dir = std::env::var("CAIWIN_MA").ok().map(Into::into).or_else(|| rfd::FileDialog::new().set_title("Chọn nơi lưu mã khôi phục: USB hoặc ổ không mã hoá").set_parent(&ui.window().window_handle()).pick_folder());
        let Some(dir) = dir else { return };
        ui.global::<S>().set_busy(true);
        let _ = send.send(Task::SaveKeys(dir, choice(&ui)));
    }});
    s.on_decrypt({ let begin = begin.clone(); move |l| if let Some(l) = l.chars().next() { begin("Đang tắt BitLocker", &|c| Task::Decrypt(l, c)) } });
    s.on_office_changed({ let (weak, refresh) = (ui.as_weak(), refresh.clone()); move || {
        if let Some(ui) = weak.upgrade() { work::office_parts(&ui.global::<S>()); }
        refresh();
    }});
    s.on_part({ let (weak, refresh) = (ui.as_weak(), refresh.clone()); move |n| {
        let Some(ui) = weak.upgrade() else { return };
        let parts = ui.global::<S>().get_parts();
        let Some(mut i) = parts.row_data(n as usize) else { return };
        // Phải còn ít nhất một ứng dụng; không muốn Office thì chọn "Không cài".
        if i.on && parts.iter().filter(|p| p.on).count() == 1 { return; }
        i.on = !i.on;
        parts.set_row_data(n as usize, i);
        refresh();
    }});
    s.on_preset({ let (weak, refresh) = (ui.as_weak(), refresh.clone()); move |list, on| {
        let Some(ui) = weak.upgrade() else { return };
        let s = ui.global::<S>();
        let items = match list { 0 => s.get_apps(), 1 => s.get_tweaks(), _ => s.get_bloat() };
        for n in 0..items.row_count() { if let Some(mut i) = items.row_data(n) { i.on = on && i.recommend; items.set_row_data(n, i); } }
        if list == 0 && !on { s.set_office(0); }
        refresh();
    }});
    s.on_stop({ let (weak, stop) = (ui.as_weak(), stop.clone()); move || {
        stop.store(true, Ordering::Relaxed);
        if let Some(ui) = weak.upgrade() { let s = ui.global::<S>(); s.set_step(if s.get_other() || s.get_pe() { "Đang dừng" } else { "Đang dừng và trả lại như cũ" }.into()); }
    }});
    s.on_update({ let begin = begin.clone(); move || begin("Đang cập nhật caiwin.net", &|_| Task::Update) });
    s.on_skip_update({ let weak = ui.as_weak(); move || if let Some(ui) = weak.upgrade() { caiwin_setup::update::skip(&ui.global::<S>().get_update_version()); } });
    s.on_reboot({ let send = send.clone(); move || { let _ = send.send(Task::Reboot); } });
    s.on_power_off({ let send = send.clone(); move || { let _ = send.send(Task::PowerOff); } });
    s.on_cancel({ let send = send.clone(); move || { let _ = send.send(Task::Cancel); } });
    // Đóng cửa sổ giữa lúc chép: dừng rồi chờ dọn xong, để không bỏ lại ổ cài đặt dở dang.
    ui.window().on_close_requested({ let stop = stop.clone(); move || { stop.store(true, Ordering::Relaxed); slint::CloseRequestResponse::HideWindow } });

    if let Some(f) = std::env::args().nth(1) { s.set_iso(f.into()); }
    // Để thử giao diện tự động: hộp chọn thư mục của Windows không bấm bằng kịch bản được.
    if let Ok(dir) = std::env::var("CAIWIN_SAOLUU") { s.set_copy_to(dir.into()); s.set_auto_copy(true); }
    // Chỉ để thử giao diện: giá trị là mã ổ do "caiwin-cli disks" in ra.
    if let Ok(disk) = std::env::var("CAIWIN_KHAC") { s.set_other(true); s.set_disk(disk.into()); }
    if caiwin_winsys::machine::is_winpe() { s.set_pe(true); s.set_bios(caiwin_winsys::machine::is_bios()); }
    // Màn hình WinPE thường nhỏ. Phóng to trước khi cửa sổ hiện ra thì nội dung giữ cỡ cũ.
    if s.get_pe() { let weak = ui.as_weak(); slint::Timer::single_shot(std::time::Duration::from_millis(300), move || if let Some(ui) = weak.upgrade() { ui.window().set_maximized(true); }); }
    s.set_busy(true);
    let _ = send.send(Task::Machine(choice(&ui)));
    if let Ok(from) = std::env::var("CAIWIN_TU_BAN") { s.set_title("Đã cập nhật".into()); s.set_message(format!("caiwin.net đã lên bản {} (trước là {from}).", env!("CARGO_PKG_VERSION")).into()); s.set_dialog("info".into()); }
    work::look_for_update(ui.as_weak());
    if let Ok(dir) = std::env::var("CAIWIN_ANH") { capture(&ui, dir); }
    let result = ui.run();
    let _ = send.send(Task::Quit);
    let _ = worker.join();
    result
}
