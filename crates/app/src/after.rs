//! Cửa sổ hiện ở lần đăng nhập đầu của Windows mới: tiến độ cài phần mềm, tuỳ chỉnh, rồi báo cáo.
use crate::{AfterWindow, Job};
use caiwin_setup::after::{self, Status};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

fn shown(s: &Status) -> (i32, SharedString) {
    match s { Status::Running => (1, "".into()), Status::Done(n) => (2, n.into()), Status::Skipped(n) => (3, n.into()), Status::Failed(n) => (4, n.into()) }
}

pub fn run() -> Result<(), slint::PlatformError> {
    let ui = AfterWindow::new()?;
    let rows = after::chosen().map(|(_, c)| after::rows(&c)).unwrap_or_default();
    ui.set_jobs(ModelRc::new(VecModel::from(rows.into_iter().map(|r| Job { group: r.group.into(), name: r.name.into(), state: 0, note: "".into() }).collect::<Vec<_>>())));
    ui.set_summary("Đừng tắt máy. Có thể dùng máy bình thường trong lúc chờ.".into());
    let weak = ui.as_weak();
    ui.window().on_close_requested(move || if weak.upgrade().is_some_and(|ui| !ui.get_finished()) { slint::CloseRequestResponse::KeepWindowShown } else { slint::CloseRequestResponse::HideWindow });
    ui.on_close(|| { let _ = slint::quit_event_loop(); });
    ui.on_restart(|| { let _ = caiwin_setup::hidden("shutdown.exe").args(["/r", "/t", "0"]).status(); });
    let weak = ui.as_weak();
    let worker = std::thread::spawn(move || {
        let result = after::resume(&|n, s| {
            let (state, note) = shown(s);
            let _ = weak.upgrade_in_event_loop(move |ui| {
                let jobs = ui.get_jobs();
                let Some(mut j) = jobs.row_data(n) else { return };
                (j.state, j.note) = (state, note);
                jobs.set_row_data(n, j);
                if state == 1 { ui.set_current(n as i32); }
                ui.set_done(jobs.iter().filter(|j| j.state > 1).count() as i32);
            });
        });
        let _ = weak.upgrade_in_event_loop(move |ui| {
            // Mục lỗi lên đầu để thấy ngay.
            let mut jobs: Vec<_> = ui.get_jobs().iter().collect();
            jobs.sort_by_key(|j| j.state != 4);
            ui.set_jobs(ModelRc::new(VecModel::from(jobs)));
            ui.set_summary(match result {
                Ok(None) => { let _ = slint::quit_event_loop(); return; } // cửa sổ khác đang làm
                Ok(Some(o)) => { ui.set_reboot(o.reboot); match (o.failed, o.reboot) {
                    (0, false) => "Mọi thứ đã xong.".into(),
                    (0, true) => "Mọi thứ đã xong. Cần khởi động lại để vài mục có tác dụng.".into(),
                    (n, _) => format!("Có {n} mục chưa làm được, các mục khác đã xong. Bộ cài còn trong C:\\ProgramData\\CaiWin\\phan-mem để cài tay.") } }
                Err(e) => format!("Không chạy được: {e}"),
            }.into());
            ui.set_finished(true);
        });
    });
    let out = ui.run();
    let _ = worker.join();
    out
}
