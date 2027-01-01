//! Chạy trong Windows mới, bằng quyền quản trị của người dùng: tuỳ chỉnh, gỡ ứng dụng rác, cài phần mềm.
//! Từng mục độc lập: mục lỗi chỉ được ghi lại, không chặn mục khác. Mất điện thì lần đăng nhập sau làm tiếp.
use crate::{backup, store::office_dir};
use caiwin_core::{catalog::{App, Bloat, CHOSEN_FILE, Catalog, Install, Office, Op, PAYLOAD_DIR, Reg}, job::AFTER_DIR};
use caiwin_winsys::machine;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, io::{BufRead, BufReader, Write}, os::windows::{fs::OpenOptionsExt, process::CommandExt}, path::{Path, PathBuf}, process::Stdio, thread::sleep, time::{Duration, Instant}};

type Step<T = ()> = Result<T, String>;
const TASK: &str = "CaiWinSauCai";
const RESULTS: &str = "ket-qua.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Status { Running, Done(String), Skipped(String), Failed(String) }

pub struct Row { pub id: String, pub group: &'static str, pub name: String }
pub struct Outcome { pub failed: usize, pub reboot: bool }
type Report<'a> = &'a dyn Fn(usize, &Status);

/// Mã "zalo", "chrome" có ở cả phần khôi phục lẫn phần mềm: phải khác nhau, không thì lỗi của bên này bị bên kia che.
fn restore_id(id: &str) -> String { format!("khoi-phuc-{id}") }

pub fn rows(c: &Catalog) -> Vec<Row> {
    let row = |id: &str, group, name: &str| Row { id: id.into(), group, name: name.into() };
    let mut out: Vec<_> = c.tweaks.iter().map(|t| row(&t.id, "Tuỳ chỉnh", &t.name)).collect();
    out.extend(c.bloat.iter().map(|b| row(&b.id, "Gỡ ứng dụng", &b.name)));
    out.extend(c.restore.iter().flat_map(|r| &r.items).map(|i| row(&restore_id(&i.id), "Khôi phục", &i.name)));
    out.extend(c.apps.iter().map(|a| row(&a.id, "Phần mềm", &a.name)));
    out.extend(c.office.iter().map(|o| row(&o.id, "Phần mềm", &format!("{} ({})", o.name, o.chosen.join(", ")))));
    out
}

/// Phần đã chọn, nằm cạnh chương trình trong ProgramData\CaiWin.
pub fn chosen() -> Step<(PathBuf, Catalog)> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().filter(|d| d.ends_with(AFTER_DIR)).ok_or("sau-cai phải chạy từ ProgramData\\CaiWin")?.to_owned();
    let c = Catalog::parse(&fs::read_to_string(dir.join(CHOSEN_FILE)).map_err(|e| format!("đọc {CHOSEN_FILE}: {e}"))?)?;
    Ok((dir, c))
}

/// Làm phần đã chọn sau khi cài Windows. None: một bản khác đang chạy.
pub fn resume(report: Report) -> Step<Option<Outcome>> {
    let (dir, c) = chosen()?;
    let Ok(_lock) = fs::OpenOptions::new().create(true).write(true).truncate(false).share_mode(0).open(dir.join("sau-cai.lock")) else { return Ok(None) };
    // Mất điện giữa chừng: chạy tiếp khi chính người dùng này đăng nhập lại. Không đặt được thì vẫn làm, chỉ mất phần chạy tiếp.
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let user = std::env::var("USERNAME").unwrap_or_default();
    let task = quiet("schtasks.exe", &["/create", "/f", "/tn", TASK, "/sc", "onlogon", "/ru", &user, "/it", "/rl", "highest", "/tr", &format!("\"{}\" sau-cai", exe.display())]);
    let _ = machine::flush_software();
    log(&dir, &format!("sau-cai bat-dau tac-vu={}", task.is_ok()));
    let out = apply(&c, &dir.join(PAYLOAD_DIR), &dir, report);
    log(&dir, &format!("sau-cai xong loi={} khoi-dong-lai={}", out.failed, out.reboot));
    let _ = quiet("schtasks.exe", &["/delete", "/f", "/tn", TASK]);
    // Còn mục lỗi thì giữ bộ cài để cài tay.
    if out.failed == 0 {
        if let Err(e) = fs::remove_dir_all(dir.join(PAYLOAD_DIR)) { log(&dir, &format!("sau-cai chua xoa duoc bo cai: {e}")); }
    }
    Ok(Some(out))
}

fn log(dir: &Path, line: &str) {
    let _ = fs::OpenOptions::new().create(true).append(true).open(dir.join("caiwin.log")).and_then(|mut f| { f.write_all(format!("[caiwin] {line}\r\n").as_bytes())?; f.sync_all() });
}

/// Xuống hẳn đĩa rồi mới thay file cũ: mất điện không làm mất hay hỏng danh sách mục đã xong.
fn save(to: &Path, data: &[u8]) -> std::io::Result<()> {
    let new = to.with_extension("moi");
    let mut f = fs::File::create(&new)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&new, to)?;
    fs::OpenOptions::new().write(true).open(to)?.sync_all()
}

/// payload: thư mục bộ cài. work: nơi ghi nhật ký và kết quả.
pub fn apply(c: &Catalog, payload: &Path, work: &Path, report: Report) -> Outcome {
    let _awake = machine::stay_awake();
    let saved = work.join(RESULTS);
    let mut results: HashMap<String, Status> = fs::read(&saved).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    let ids: HashMap<String, usize> = rows(c).into_iter().enumerate().map(|(i, r)| (r.id, i)).collect();
    let at = |id: &str| ids.get(id).copied().unwrap_or(0);
    let old = results.clone();
    // Mục đã xong từ lần chạy trước không làm lại; mục lỗi thì thử lại.
    let done = |id: &str| matches!(old.get(id), Some(Status::Done(_) | Status::Skipped(_)));
    for (id, s) in old.iter().filter(|(id, _)| done(id)) { report(at(id), s); }
    let mut set = |id: &str, r: Step<Status>| {
        let s = r.unwrap_or_else(Status::Failed);
        log(work, &format!("sau-cai {id}: {s:?}"));
        report(at(id), &s);
        results.insert(id.into(), s);
        let _ = serde_json::to_vec(&results).map(|t| save(&saved, &t));
    };
    let mut reboot = false;

    for t in c.tweaks.iter().filter(|t| !done(&t.id)) {
        report(at(&t.id), &Status::Running);
        if machine::build() < t.min_build { set(&t.id, Ok(Status::Skipped("Windows này không có mục đó".into()))); continue; }
        let r = ops(&t.steps);
        reboot |= t.reboot && r.is_ok();
        set(&t.id, r.map(|_| Status::Done(String::new())));
    }
    let bloat: Vec<_> = c.bloat.iter().filter(|b| !done(&b.id)).collect();
    if !bloat.is_empty() {
        let mut left: Vec<_> = bloat.iter().map(|b| b.id.clone()).collect();
        for b in &bloat { report(at(&b.id), &Status::Running); }
        let r = remove_packages(&bloat, &mut |id, s| { left.retain(|l| l != id); set(id, Ok(s)); });
        let why = r.err().unwrap_or("không có kết quả".into());
        for id in left { set(&id, Err(why.clone())); }
    }
    // Trước khi cài phần mềm: Zalo, Chrome mới cài sẽ thấy sẵn dữ liệu cũ.
    if let Some(r) = &c.restore {
        let left: Vec<_> = r.items.iter().filter(|i| !done(&restore_id(&i.id))).collect();
        if let Some(i) = left.first() { report(at(&restore_id(&i.id)), &Status::Running); } // tìm ổ có thể lâu
        let dir = if left.is_empty() { Err(String::new()) } else { backup::locate(r) };
        for i in left {
            report(at(&restore_id(&i.id)), &Status::Running);
            set(&restore_id(&i.id), dir.clone().and_then(|d| backup::restore(&d, &i.id, &|_, _| true)).map(Status::Done));
        }
    }
    for a in c.apps.iter().filter(|a| !done(&a.id)) {
        report(at(&a.id), &Status::Running);
        set(&a.id, install(a, payload, &mut reboot));
    }
    for o in c.office.iter().filter(|o| !done(&o.id)) {
        report(at(&o.id), &Status::Running);
        set(&o.id, install_office(o, c.office_tool.as_ref().map_or("office.exe", |t| &t.file), payload));
    }
    if !c.tweaks.is_empty() { restart_shell(); }
    for a in &c.apps {
        // Bộ gõ: mở ngay, qua Explorer để không chạy bằng quyền quản trị.
        if let (Install::Zip { exe, startup: true }, Some(Status::Done(_))) = (&a.install, results.get(&a.id)) { let _ = crate::hidden("explorer.exe").arg(program_dir(a).join(exe)).status(); }
    }
    Outcome { failed: ids.keys().filter(|id| matches!(results.get(*id), Some(Status::Failed(_)) | None)).count(), reboot }
}

/// Explorer đọc lại thiết lập. Tắt bằng taskkill thì Windows thường không tự mở lại: màn hình sẽ đen, nên phải tự mở.
/// Explorer mở từ chương trình có quyền quản trị sẽ tự chuyển về quyền thường.
fn restart_shell() {
    let running = || crate::hidden("tasklist.exe").args(["/nh", "/fo", "csv", "/fi", "imagename eq explorer.exe"]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("explorer.exe"));
    let _ = quiet("taskkill.exe", &["/f", "/im", "explorer.exe"]);
    for i in 0..30 {
        sleep(Duration::from_secs(1));
        if running() { break; }
        if i % 10 == 3 { let _ = crate::hidden("explorer.exe").spawn(); }
    }
    sleep(Duration::from_secs(3));
}

/// Chạy, đợi, trả về mã thoát. Quá giờ thì tắt cả cây tiến trình.
fn timed(mut c: std::process::Command, limit: Duration) -> Step<i32> {
    let name = c.get_program().to_string_lossy().into_owned();
    let mut child = c.stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("{name}: {e}"))?;
    let end = Instant::now() + limit;
    loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? { return Ok(s.code().unwrap_or(-1)); }
        if Instant::now() > end {
            let _ = quiet("taskkill.exe", &["/f", "/t", "/pid", &child.id().to_string()]);
            let _ = child.wait();
            return Err(format!("quá {} phút chưa xong, đã dừng", limit.as_secs() / 60));
        }
        sleep(Duration::from_millis(300));
    }
}

fn quiet(program: &str, args: &[&str]) -> Step {
    let mut c = crate::hidden(program);
    c.args(args);
    match timed(c, Duration::from_secs(120))? { 0 => Ok(()), code => Err(format!("{program} lỗi {code}")) }
}

fn ops(all: &[Op]) -> Step { all.iter().try_for_each(|op| match op { Op::Reg(r) => registry(r), Op::Run(line) => command(line) }) }

/// 3010: xong, cần khởi động lại.
fn command(line: &str) -> Step {
    let (program, args) = line.split_once(' ').unwrap_or((line, ""));
    let mut c = crate::hidden(program);
    c.raw_arg(args);
    match timed(c, Duration::from_secs(600))? { 0 | 3010 => Ok(()), code => Err(format!("{program} lỗi {code}")) }
}

fn registry(r: &Reg) -> Step {
    let query = || { let mut c = crate::hidden("reg.exe"); c.args(["query", &r.key]); if r.name.is_empty() { c.arg("/ve"); } else { c.args(["/v", &r.name]); } c.output().ok().filter(|o| o.status.success()) };
    if r.delete { return if query().is_none() { Ok(()) } else { quiet("reg.exe", &["delete", &r.key, "/v", &r.name, "/f"]) }; }
    let (kind, value) = match (&r.dword, &r.text) { (Some(n), _) => ("REG_DWORD", n.to_string()), (_, t) => ("REG_SZ", t.clone().unwrap_or_default()) };
    let mut c = crate::hidden("reg.exe");
    c.args(["add", &r.key]);
    if r.name.is_empty() { c.arg("/ve"); } else { c.args(["/v", &r.name]); }
    c.args(["/t", kind, "/d", &value, "/f"]);
    match timed(c, Duration::from_secs(30))? { 0 if query().is_some() => Ok(()), code => Err(format!("không ghi được {} trong Registry (mã {code})", r.name)) }
}

const REMOVE: &str = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $ErrorActionPreference='SilentlyContinue'; $ProgressPreference='SilentlyContinue'; $prov = @(Get-AppxProvisionedPackage -Online); foreach ($g in $env:CAIWIN_GOI -split ';') { $id, $names = $g -split ','; $found = 0; $left = 0; $why = ''; foreach ($n in $names) { $a = @($prov | Where-Object DisplayName -eq $n); $b = @(Get-AppxPackage -AllUsers -Name $n); $found += $a.Count + $b.Count; $Error.Clear(); foreach ($p in $a) { $null = Remove-AppxProvisionedPackage -Online -AllUsers -PackageName $p.PackageName }; foreach ($p in @(Get-AppxPackage -AllUsers -Name $n)) { Remove-AppxPackage -AllUsers -Package $p.PackageFullName }; $r = @(Get-AppxPackage -Name $n).Count; if ($r) { $left += $r; $why = ($Error[0] -replace '\\s+', ' ') } }; $id + '|' + $found + '|' + $left + '|' + $why }";

fn remove_packages(all: &[&Bloat], set: &mut dyn FnMut(&str, Status)) -> Step {
    let list = all.iter().map(|b| format!("{},{}", b.id, b.packages.join(","))).collect::<Vec<_>>().join(";");
    let mut child = crate::hidden("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", REMOVE]).env("CAIWIN_GOI", list)
        .stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("powershell: {e}"))?;
    let out = child.stdout.take().ok_or("powershell: không đọc được đầu ra")?;
    for line in BufReader::new(out).lines().map_while(Result::ok) {
        let mut f = line.trim().splitn(4, '|');
        let (Some(id), Some(found), Some(left), why) = (f.next(), f.next(), f.next(), f.next().unwrap_or_default()) else { continue };
        let Some(b) = all.iter().find(|b| b.id == id) else { continue };
        set(id, if left != "0" { Status::Failed(format!("Windows không cho gỡ. {why}")) }
            else if let Err(e) = ops(&b.steps) { Status::Failed(e) }
            else if found == "0" && b.steps.is_empty() { Status::Skipped("Không có trong Windows này".into()) } else { Status::Done(String::new()) });
    }
    let code = child.wait().map_err(|e| e.to_string())?.code().unwrap_or(-1);
    if code == 0 { Ok(()) } else { Err(format!("powershell lỗi {code}")) }
}

fn program_dir(a: &App) -> PathBuf { PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into())).join(&a.name) }

fn is_installed(a: &App) -> bool {
    match (&a.install, &a.installed) {
        (Install::Zip { exe, .. }, _) => program_dir(a).join(exe).is_file(),
        (Install::Netfx3, _) => machine::has_netfx3(),
        (_, Some(names)) => { let all = machine::installed_programs(); names.split('|').any(|n| all.iter().any(|p| p.to_lowercase().starts_with(&n.to_lowercase()))) }
        _ => false,
    }
}

fn install(a: &App, payload: &Path, reboot: &mut bool) -> Step<Status> {
    if is_installed(a) { return Ok(Status::Skipped("Đã có sẵn".into())); }
    let file = payload.join(&a.file);
    if !file.exists() { return Err(format!("thiếu bộ cài {}", a.file)); }
    let mut c = match &a.install {
        Install::Exe(args) => { let mut c = crate::hidden(&file.to_string_lossy()); c.raw_arg(args); c }
        Install::Msi(args) => { let mut c = crate::hidden("msiexec.exe"); c.arg("/i").arg(&file).args(["/qn", "/norestart", "ALLUSERS=1"]).raw_arg(args); c }
        Install::Netfx3 => { let mut c = crate::hidden("dism.exe"); c.args(["/online", "/enable-feature", "/featurename:NetFx3", "/all", "/limitaccess", "/norestart"]).arg(format!("/source:{}", file.display())); c }
        Install::Zip { exe, startup } => return unzip(a, &file, exe, *startup).map(|_| Status::Done(String::new())),
    };
    c.current_dir(payload);
    let code = timed(c, Duration::from_secs(900))?;
    *reboot |= code == 3010 || code == 1641;
    // Vài bộ cài trả về ngay rồi mới làm tiếp ở tiến trình khác: chờ tới khi thấy phần mềm.
    let wait = if a.installed.is_none() && !matches!(a.install, Install::Netfx3) { return if code == 0 { Ok(Status::Done(String::new())) } else { Err(format!("bộ cài báo lỗi {code}")) } } else if code == 0 { 90 } else { 5 };
    let end = Instant::now() + Duration::from_secs(wait);
    while !is_installed(a) {
        if Instant::now() > end { return Err(if code == 0 { "bộ cài chạy xong nhưng không thấy phần mềm".into() } else { format!("bộ cài báo lỗi {code}") }); }
        sleep(Duration::from_secs(1));
    }
    Ok(Status::Done(String::new()))
}

/// Phần mềm không có bộ cài: đặt vào Program Files, tạo lối tắt ngoài Desktop và trong Start.
fn unzip(a: &App, file: &Path, exe: &str, startup: bool) -> Step {
    let to = program_dir(a);
    fs::create_dir_all(&to).map_err(|e| format!("tạo {}: {e}", to.display()))?;
    let mut c = crate::hidden("tar.exe");
    c.arg("-xf").arg(file).arg("-C").arg(&to);
    if timed(c, Duration::from_secs(120))? != 0 { return Err("file nén bị hỏng".into()); }
    let program = to.join(exe);
    if !program.is_file() { return Err(format!("trong file nén không có {exe}")); }
    let mut c = crate::hidden("powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-Command", "$s = New-Object -ComObject WScript.Shell; foreach ($d in 'CommonDesktopDirectory', 'CommonPrograms') { $l = $s.CreateShortcut((Join-Path ([Environment]::GetFolderPath($d)) ($env:CAIWIN_TEN + '.lnk'))); $l.TargetPath = $env:CAIWIN_FILE; $l.WorkingDirectory = (Split-Path $env:CAIWIN_FILE); $l.Save() }"])
        .env("CAIWIN_TEN", &a.name).env("CAIWIN_FILE", &program);
    if timed(c, Duration::from_secs(60))? != 0 { return Err("không tạo được lối tắt".into()); }
    if startup { registry(&Reg { key: "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run".into(), name: a.name.clone(), dword: None, text: Some(format!("\"{}\"", program.display())), delete: false })?; }
    Ok(())
}

fn install_office(o: &Office, tool: &str, payload: &Path) -> Step<Status> {
    let has = || machine::office_products().split(',').any(|p| p.eq_ignore_ascii_case(&o.product));
    if has() { return Ok(Status::Skipped("Đã có sẵn".into())); }
    let source = payload.join(office_dir(o));
    if !source.is_dir() { return Err("thiếu bộ cài Office".into()); }
    let xml = std::env::temp_dir().join("caiwin-office.xml");
    fs::write(&xml, o.config(&source.to_string_lossy())).map_err(|e| format!("ghi cấu hình Office: {e}"))?;
    let mut c = crate::hidden(&payload.join(tool).to_string_lossy());
    c.arg("/configure").arg(&xml);
    let code = timed(c, Duration::from_secs(3600))?;
    if code == 0 && has() { Ok(Status::Done(String::new())) } else { Err(format!("cài Office lỗi {code}")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use caiwin_core::catalog::{Restore, RestoreItem};
    #[test] fn khoi_phuc_loi_khong_bi_phan_mem_cung_ten_che() {
        let mut c = Catalog::parse(include_str!("../../../configs/danh-muc.json")).unwrap();
        c.restore = Some(Restore { path: "x".into(), id: "x".into(), items: ["zalo", "chrome", "t-desktop"].map(|i| RestoreItem { id: i.into(), name: i.into() }).to_vec() });
        let all = rows(&c);
        let ids: std::collections::HashSet<_> = all.iter().map(|r| &r.id).collect();
        assert_eq!(ids.len(), all.len());
    }
}
