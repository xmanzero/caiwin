//! Giao diện chính. Mọi việc chậm chạy ở một luồng riêng, lần lượt từng việc.
#![windows_subsystem = "windows"]
slint::include_modules!();
mod work;

use slint::ComponentHandle;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc};
use work::{Choice, Task};

/// CAIWIN_ANH=thư mục: chụp màn hình ra file .ppm sau vài giây rồi thoát. Dùng để thử giao diện.
fn capture(ui: &MainWindow, dir: String) {
    let (weak, timer, mut step) = (ui.as_weak(), Box::leak(Box::new(slint::Timer::default())), 0);
    let wait = std::env::var("CAIWIN_CHO").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(1), move || {
        let Some(ui) = weak.upgrade() else { return };
        step += 1;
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
    Choice {
        iso: s.get_iso().into(), edition: s.get_edition() as u32 + 1, target: s.get_target().into(), stage: s.get_stage().into(), keep: s.get_keep(),
        drivers: s.get_drivers().into(), driver_dir: s.get_driver_dir().into(),
        pc: s.get_pc().into(), user: s.get_user().into(), password: s.get_password().into(), no_encrypt: s.get_no_encrypt(),
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    let (send, tasks) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let worker = { let (weak, stop) = (ui.as_weak(), stop.clone()); std::thread::spawn(move || work::run(tasks, weak, stop)) };
    let s = ui.global::<S>();

    let refresh = { let (weak, send) = (ui.as_weak(), send.clone()); move || if let Some(ui) = weak.upgrade() {
        ui.global::<S>().set_busy(true);
        let _ = send.send(Task::Check(choice(&ui)));
    }};
    s.on_changed(refresh.clone());
    s.on_pick_iso({ let (weak, send) = (ui.as_weak(), send.clone()); move || {
        let Some(ui) = weak.upgrade() else { return };
        let Some(f) = rfd::FileDialog::new().set_title("Chọn bộ cài Windows").add_filter("Bộ cài Windows", &["iso"]).set_parent(&ui.window().window_handle()).pick_file() else { return };
        let s = ui.global::<S>();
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
        s.set_step("Đang kiểm tra lần cuối".into());
        s.set_ratio(0.0);
        s.set_dialog("run".into());
        let _ = send.send(Task::Prepare(choice(&ui)));
    }});
    s.on_stop({ let (weak, stop) = (ui.as_weak(), stop.clone()); move || {
        stop.store(true, Ordering::Relaxed);
        if let Some(ui) = weak.upgrade() { ui.global::<S>().set_step("Đang dừng và trả lại như cũ".into()); }
    }});
    s.on_reboot({ let send = send.clone(); move || { let _ = send.send(Task::Reboot); } });
    s.on_cancel({ let send = send.clone(); move || { let _ = send.send(Task::Cancel); } });
    // Đóng cửa sổ giữa lúc chép: dừng rồi chờ dọn xong, để không bỏ lại ổ cài đặt dở dang.
    ui.window().on_close_requested({ let stop = stop.clone(); move || { stop.store(true, Ordering::Relaxed); slint::CloseRequestResponse::HideWindow } });

    if let Some(f) = std::env::args().nth(1) { s.set_iso(f.into()); }
    s.set_busy(true);
    let _ = send.send(Task::Machine(choice(&ui)));
    if let Ok(dir) = std::env::var("CAIWIN_ANH") { capture(&ui, dir); }
    let result = ui.run();
    let _ = send.send(Task::Quit);
    let _ = worker.join();
    result
}
