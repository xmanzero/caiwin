//! Bản thử giai đoạn 0: chứng minh Slint chạy trong WinPE. Chỉ đọc, không ghi lên đĩa.
#![windows_subsystem = "windows"]

mod probe;

use std::{cell::Cell, fs::{File, OpenOptions}, io::Write, path::Path, rc::Rc, sync::LazyLock, time::Duration};

slint::include_modules!();

/// Vùng tạm được nhận ra bằng file đánh dấu, không bằng ký tự ổ (WinPE có thể đổi ký tự).
const STAGE_MARKER: &str = "caiwin-stage.id";

fn find_stage() -> Option<String> {
    ('C'..='Z').map(|c| format!("{c}:\\")).find(|root| Path::new(root).join(STAGE_MARKER).is_file())
}

/// Ghi nhật ký vào vùng tạm và đẩy xuống đĩa ngay, để mất điện vẫn còn.
fn log(line: &str) {
    static FILE: LazyLock<Option<File>> = LazyLock::new(|| {
        OpenOptions::new().create(true).append(true).open(find_stage()? + "caiwin.log").ok()
    });
    if let Some(mut file) = FILE.as_ref() {
        let _ = file.write_all(format!("[caiwin] {line}\r\n").as_bytes()).and_then(|_| file.sync_all());
    }
}

fn main() {
    std::panic::set_hook(Box::new(|p| log(&format!("PANIC {p}"))));
    log("start");
    let info = format!("{}\nstage={}", probe::report(), find_stage().unwrap_or("none".into()));
    info.lines().for_each(log);

    if let Err(e) = run(&info) {
        log(&format!("UI-ERROR {e}"));
        std::process::exit(1);
    }
    log("end");
}

fn run(info: &str) -> Result<(), slint::PlatformError> {
    let seconds = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(60);
    let ui = MainWindow::new()?;
    ui.set_info(info.into());
    ui.set_seconds_left(seconds);
    ui.on_finish(|| { let _ = slint::quit_event_loop(); });

    let left = Rc::new(Cell::new(seconds));
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_secs(1), move || {
        left.set(left.get() - 1);
        if left.get() == seconds - 3 { log("ui-running"); }
        if let Some(ui) = weak.upgrade() { ui.set_seconds_left(left.get()); }
        if left.get() <= 0 { let _ = slint::quit_event_loop(); }
    });
    ui.run()
}
