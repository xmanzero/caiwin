//! Chạy trong WinPE: đọc job.json ở vùng tạm và cài Windows.
#![windows_subsystem = "windows"]

mod install;
mod stage;

use stage::Stage;
use std::{process::ExitCode, sync::{Arc, OnceLock}, time::Duration};

slint::include_modules!();

static STAGE: OnceLock<Arc<Stage>> = OnceLock::new();
fn log(line: &str) { if let Some(s) = STAGE.get() { s.log(line); } }

fn main() -> ExitCode {
    std::panic::set_hook(Box::new(|p| log(&format!("PANIC {p}"))));
    let ui = match MainWindow::new() { Ok(ui) => ui, Err(_) => return ExitCode::FAILURE };
    ui.on_restart(|| { let _ = slint::quit_event_loop(); });

    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let show = { let weak = weak.clone(); move |step: &str, ratio: f32| {
            let step = step.to_owned();
            let _ = weak.upgrade_in_event_loop(move |ui| { ui.set_step(step.into()); ui.set_ratio(ratio); });
        }};
        show("Đang nhận ổ cứng", 0.0);
        let loaded = install::load_storage_drivers();
        // Driver mới nạp: chờ mọi ổ hiện ra, để không bỏ sót một vùng tạm thứ hai.
        if !loaded.is_empty() { std::thread::sleep(Duration::from_secs(3)); }
        let result = install::wait_for(Stage::open).map_err(|e| install::Failure {
            message: if loaded.is_empty() { e } else { format!("{e} ({})", loaded.join("; ")) }, committed: false }).and_then(|s| {
            let s = STAGE.get_or_init(|| Arc::new(s));
            s.log(&format!("start winpe={} secureboot={:?} {}", caiwin_winsys::machine::is_winpe(), caiwin_winsys::machine::secure_boot(), caiwin_core::BUILD));
            for line in &loaded { s.log(line); }
            install::run(s, &show)
        });
        match result {
            Ok(()) => show("Xong. Đang khởi động vào Windows mới", 1.0),
            Err(f) => {
                log(&format!("LOI da-xoa={} {}", f.committed, f.message));
                let note = if f.committed { "Windows cũ đã bị xoá. Chụp màn hình này rồi bấm khởi động lại để thử cài lại." }
                    else { "Chưa xoá gì. Máy sẽ quay về Windows cũ sau 30 giây." };
                let _ = weak.upgrade_in_event_loop(move |ui| { ui.set_error(f.message.into()); ui.set_note(note.into()); });
                // Đã xoá Windows cũ thì đứng yên chờ người, không tự khởi động lại thành vòng lặp.
                if f.committed { return; }
                std::thread::sleep(Duration::from_secs(27));
            }
        }
        std::thread::sleep(Duration::from_secs(3));
        let _ = slint::invoke_from_event_loop(|| { let _ = slint::quit_event_loop(); });
    });
    let ok = ui.run().is_ok();
    log("exit");
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
