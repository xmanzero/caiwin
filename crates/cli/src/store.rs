//! Kho phần mềm: thư mục `kho` cạnh chương trình. Có file thì dùng, thiếu thì tải từ link chính hãng rồi giữ lại cho lần sau.
use caiwin_core::catalog::{App, CATALOG_FILE, Catalog, Install, Office, Tool};
use std::{fs, path::{Path, PathBuf}, process::Stdio, thread::sleep, time::Duration};

type Step<T = ()> = Result<T, String>;
/// Báo việc đang làm và tỉ lệ 0..1; trả về false để dừng.
type Report<'a> = &'a dyn Fn(&str, f32) -> bool;
const STOPPED: &str = "đã dừng theo yêu cầu";
/// Đánh dấu bộ Office đã tải đủ.
const DONE: &str = "da-tai-du.txt";
const MB: u64 = 1 << 20;

fn beside(name: &str) -> Step<PathBuf> { Ok(std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(name)) }

pub fn dir() -> Step<PathBuf> { beside("kho") }

/// danh-muc.json cạnh chương trình (tiệm tự sửa được), không có thì dùng bản đi kèm.
pub fn catalog() -> Step<Catalog> {
    match fs::read_to_string(beside(CATALOG_FILE)?) {
        Ok(t) => Catalog::parse(t.trim_start_matches('\u{feff}')),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Catalog::parse(include_str!("../../../configs/danh-muc.json")),
        Err(e) => Err(format!("đọc {CATALOG_FILE}: {e}")),
    }
}

pub fn office_dir(o: &Office) -> String { format!("office-{}", o.id) }

pub fn has_app(kho: &Path, a: &App) -> bool { fs::metadata(kho.join(&a.file)).is_ok_and(|m| m.is_file() && m.len() > 0) }
pub fn has_office(kho: &Path, o: &Office) -> bool { kho.join(office_dir(o)).join(DONE).is_file() }

fn tool(a: &App) -> Option<Tool> { a.url.clone().map(|url| Tool { file: a.file.clone(), url, mb: a.mb, signer: a.signer.clone(), sha256: a.sha256.clone() }) }

/// (tổng dung lượng các file đã chọn, phần còn phải tải), tính bằng byte.
pub fn size(c: &Catalog) -> Step<(u64, u64)> {
    let kho = dir()?;
    let (mut all, mut missing) = (0, 0);
    for a in &c.apps {
        let guess = u64::from(a.mb) * MB;
        if a.install == Install::Netfx3 { all += guess; }
        else if has_app(&kho, a) { all += fs::metadata(kho.join(&a.file)).map_or(guess, |m| m.len()); }
        else { all += guess; missing += guess; }
    }
    for o in &c.office {
        let guess = u64::from(o.mb) * MB;
        if has_office(&kho, o) { all += crate::drivers::size(&kho.join(office_dir(o)))?; } else { all += guess; missing += guess; }
    }
    Ok((all, missing))
}

/// Tải mọi thứ còn thiếu. Lỗi ở đây xảy ra trước khi đụng tới ổ đĩa.
pub fn ensure(c: &Catalog, report: Report) -> Step {
    let kho = dir()?;
    fs::create_dir_all(&kho).map_err(|e| format!("tạo {}: {e}", kho.display()))?;
    let advice = |name: &str, file: &str, e: String| if e == STOPPED { e } else { format!("không tải được {name}: {e}. Bỏ chọn phần mềm này, hoặc tự chép bộ cài vào {} với tên {file}", kho.display()) };
    for a in c.apps.iter().filter(|a| a.install != Install::Netfx3 && !has_app(&kho, a)) {
        let t = tool(a).ok_or_else(|| advice(&a.name, &a.file, "không có link tải".into()))?;
        fetch(&kho, &a.name, &t, report).map_err(|e| advice(&a.name, &a.file, e))?;
    }
    for o in c.office.iter() {
        let t = c.office_tool.as_ref().ok_or(format!("{CATALOG_FILE} thiếu office_tool"))?;
        if !kho.join(&t.file).is_file() { fetch(&kho, "công cụ cài Office", t, report).map_err(|e| advice("công cụ cài Office", &t.file, e))?; }
        if !has_office(&kho, o) { fetch_office(&kho, o, t, report)?; }
    }
    Ok(())
}

/// Chạy tới khi xong, gọi tick đều đặn; tick trả về false thì tắt cả cây tiến trình.
fn wait(mut child: std::process::Child, tick: &mut dyn FnMut() -> bool) -> Step<i32> {
    loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? { return Ok(s.code().unwrap_or(-1)); }
        if !tick() {
            let _ = crate::hidden("taskkill.exe").args(["/f", "/t", "/pid", &child.id().to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status();
            let _ = child.wait();
            return Err(STOPPED.into());
        }
        sleep(Duration::from_millis(250));
    }
}

fn fetch(kho: &Path, name: &str, t: &Tool, report: Report) -> Step {
    let (part, label) = (kho.join(format!("{}.dang-tai", t.file)), format!("Đang tải {name}"));
    // best-effort: máy chủ thu hồi chứng chỉ không trả lời thì vẫn tải; file luôn được kiểm chữ ký hoặc SHA-256 sau đó.
    let child = crate::hidden("curl.exe").args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--ssl-revoke-best-effort", "--retry", "2", "--connect-timeout", "20", "--speed-limit", "2000", "--speed-time", "30", "-o"])
        .arg(&part).arg(&t.url).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("curl: {e}"))?;
    let total = (u64::from(t.mb) * MB) as f32;
    let code = wait(child, &mut || report(&label, (fs::metadata(&part).map_or(0, |m| m.len()) as f32 / total).min(0.99)));
    let result = code.and_then(|c| if c == 0 { trusted(&part, t) } else { Err(match c { 6 | 7 | 28 => "không có mạng hoặc máy chủ không trả lời".into(), 22 => "link tải không còn".into(), _ => format!("curl lỗi {c}") }) });
    if let Err(e) = result { let _ = fs::remove_file(&part); return Err(e); }
    fs::rename(&part, kho.join(&t.file)).map_err(|e| format!("đổi tên {}: {e}", part.display()))
}

fn trusted(file: &Path, t: &Tool) -> Step {
    if let Some(want) = &t.sha256 {
        let got = crate::prepare::hash(file)?;
        return if got.eq_ignore_ascii_case(want) { Ok(()) } else { Err("file tải về khác bản đã kiểm (SHA-256 không khớp)".into()) };
    }
    let want = t.signer.as_deref().ok_or("không có cách kiểm file tải về")?;
    // PowerShell trả tên trong chứng chỉ, chỉ khi Windows xác nhận chữ ký còn đúng. File phải có đuôi thật thì Windows mới biết loại.
    let real = file.with_file_name(format!("kiem-{}", t.file));
    fs::rename(file, &real).map_err(|e| e.to_string())?;
    let out = crate::hidden("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command",
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $s = Get-AuthenticodeSignature -LiteralPath $env:CAIWIN_FILE; if ($s.Status -eq 'Valid') { $s.SignerCertificate.GetNameInfo('SimpleName', $false) }"])
        .env("CAIWIN_FILE", &real).output();
    fs::rename(&real, file).map_err(|e| e.to_string())?;
    let got = String::from_utf8_lossy(&out.map_err(|e| format!("powershell: {e}"))?.stdout).trim().to_owned();
    if got == want { Ok(()) } else { Err(format!("chữ ký số không đúng nhà phát hành (cần \"{want}\", được \"{got}\")")) }
}

fn fetch_office(kho: &Path, o: &Office, t: &Tool, report: Report) -> Step {
    let to = kho.join(office_dir(o));
    fs::create_dir_all(&to).map_err(|e| format!("tạo {}: {e}", to.display()))?;
    let xml = to.join("tai.xml");
    fs::write(&xml, o.config(&to.to_string_lossy())).map_err(|e| format!("ghi {}: {e}", xml.display()))?;
    let label = format!("Đang tải {}", o.name);
    let child = crate::hidden(&kho.join(&t.file).to_string_lossy()).arg("/download").arg(&xml).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("công cụ cài Office: {e}"))?;
    let total = (u64::from(o.mb) * MB) as f32;
    let mut ticks = 0u32;
    let mut ratio = 0.0;
    let code = wait(child, &mut || { if ticks % 8 == 0 { ratio = (crate::drivers::size(&to).unwrap_or(0) as f32 / total).min(0.99); } ticks += 1; report(&label, ratio) })?;
    // Công cụ này có thể trả mã 0 mà chưa tải gì.
    let got = crate::drivers::size(&to)?;
    if code != 0 || got < 500 * MB { return Err(format!("không tải được {} (mã {code}, được {} MB). Kiểm tra mạng, hoặc bỏ chọn Office", o.name, got / MB)); }
    fs::write(to.join(DONE), "").map_err(|e| e.to_string())
}

/// Chép phần đã chọn vào vùng tạm. sxs: thư mục sources\sxs của bộ cài.
pub fn copy(c: &Catalog, to: &Path, sxs: Option<&Path>, report: Report) -> Step {
    let kho = dir()?;
    fs::create_dir_all(to).map_err(|e| format!("tạo {}: {e}", to.display()))?;
    let one = |from: &Path, to: &Path, label: &str| if report(label, 0.0) { crate::prepare::copy(from, to).map(|_| ()) } else { Err(STOPPED.to_string()) };
    for a in &c.apps {
        let label = format!("Đang chép {}", a.name);
        if a.install != Install::Netfx3 { one(&kho.join(&a.file), &to.join(&a.file), &label)?; continue; }
        let cabs: Vec<_> = sxs.and_then(|d| fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|p| p.file_name().is_some_and(|n| { let n = n.to_string_lossy().to_ascii_lowercase(); n.contains("netfx3") && n.ends_with(".cab") })).collect();
        if cabs.is_empty() { return Err(format!("bộ cài Windows này không kèm {}. Hãy bỏ chọn mục đó", a.name)); }
        let dir = to.join(&a.file);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for cab in cabs { one(&cab, &dir.join(cab.file_name().unwrap_or_default()), &label)?; }
    }
    for o in &c.office {
        let (t, from) = (c.office_tool.as_ref().ok_or("thiếu office_tool")?, kho.join(office_dir(o)));
        one(&kho.join(&t.file), &to.join(&t.file), "Đang chép công cụ cài Office")?;
        for f in crate::drivers::files(&from)? {
            let dest = to.join(office_dir(o)).join(f.strip_prefix(&from).map_err(|e| e.to_string())?);
            fs::create_dir_all(dest.parent().unwrap_or(to)).map_err(|e| e.to_string())?;
            one(&f, &dest, &format!("Đang chép {}", o.name))?;
        }
    }
    Ok(())
}
