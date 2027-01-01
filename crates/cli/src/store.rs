//! Kho phần mềm: thư mục `kho` cạnh chương trình. Có file thì dùng, thiếu thì tải từ link chính hãng rồi giữ lại cho lần sau.
use caiwin_core::catalog::{App, CATALOG_FILE, Catalog, Install, Office, Tool, Windows};
use std::{fs, io::Read, os::windows::fs::FileExt, path::{Path, PathBuf}, process::Stdio, sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed}, thread::sleep, time::Duration};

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

pub fn windows_file(w: &Windows) -> Step<PathBuf> { Ok(dir()?.join("windows").join(&w.file)) }

/// Tải bộ cài Windows vào kho, có rồi thì dùng luôn. File chỉ mang tên thật sau khi SHA-256 đã khớp.
pub fn fetch_windows(w: &Windows, report: Report) -> Step<PathBuf> {
    let to = windows_file(w)?;
    if to.is_file() { return Ok(to); }
    let folder = to.parent().unwrap_or(&to);
    fs::create_dir_all(folder).map_err(|e| format!("tạo {}: {e}", folder.display()))?;
    let label = format!("Đang tải {}", w.name);
    if !report(&label, 0.0) { return Err(STOPPED.into()); }
    let size = length(&w.url).ok_or(format!("không tải được {}: không có mạng hoặc link không còn", w.name))?;
    let free = caiwin_winsys::volume::free_bytes(&folder.to_string_lossy()).map_err(|e| e.to_string())?;
    if free < size + (1 << 30) { return Err(format!("ổ chứa caiwin.net cần trống {} MB để tải {}, hiện còn {} MB", (size >> 20) + 1024, w.name, free >> 20)); }
    let part = to.with_extension("dang-tai");
    let get = || -> Step {
        parallel(&[(w.url.clone(), part.clone(), size)], &|done| report(&label, (done as f32 / size as f32).min(0.99)))?;
        report(&format!("Đang kiểm tra {}", w.name), 0.99);
        if crate::prepare::hash(&part)?.eq_ignore_ascii_case(&w.sha256) { Ok(()) } else { Err(format!("{} tải về khác bản đã kiểm (SHA-256 không khớp)", w.name)) }
    };
    if let Err(e) = get() { let _ = fs::remove_file(&part); return Err(e); }
    fs::rename(&part, &to).map_err(|e| format!("đổi tên {}: {e}", part.display()))?;
    Ok(to)
}

/// Đọc hết bộ cài một lượt để biết ổ chứa nó còn tốt. File lấy từ danh mục thì phải khớp mã băm.
pub fn check_windows(file: &Path, report: Report) -> Step {
    let got = crate::prepare::copy_with(file, file, &|r| report("Đang kiểm tra bộ cài", r)).map_err(|e| if e == STOPPED { e } else { format!("không đọc được hết bộ cài, có thể ổ chứa nó bị lỗi ({e})") })?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    match catalog()?.windows.iter().find(|w| w.file.eq_ignore_ascii_case(&name)) {
        Some(w) if !got.eq_ignore_ascii_case(&w.sha256) => Err(format!("file {name} bị hỏng hoặc không phải bản gốc. Hãy xoá file này rồi tải lại")),
        _ => Ok(()),
    }
}

/// Tải một file, báo tỉ lệ theo dung lượng đã biết. Nơi gọi phải tự kiểm file tải về.
pub(crate) fn get(url: &str, to: &Path, size: u64, tick: &dyn Fn(f32) -> bool) -> Step {
    let child = curl(&["--retry", "2", "-o", &to.to_string_lossy()], url).stdout(Stdio::null()).spawn().map_err(|e| format!("curl: {e}"))?;
    match wait(child, &mut || tick((fs::metadata(to).map_or(0, |m| m.len()) as f32 / size.max(1) as f32).min(1.0)))? {
        0 => Ok(()),
        6 | 7 | 28 => Err("không có mạng hoặc máy chủ không trả lời".into()),
        22 => Err("link tải không còn".into()),
        c => Err(format!("curl lỗi {c}")),
    }
}

/// Dung lượng file trên máy chủ.
fn length(url: &str) -> Option<u64> {
    let head = curl(&["-I"], url).output().ok()?;
    String::from_utf8_lossy(&head.stdout).to_ascii_lowercase().lines().rev().find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok())
}

/// Phiên bản mới nhất ghi trong v64.cab của kênh.
fn office_version(xml: &str) -> Option<&str> {
    let v = xml.split("I640Version=\"").nth(1)?.split('"').next()?;
    (!v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.')).then_some(v)
}

pub(crate) fn curl(args: &[&str], url: &str) -> std::process::Command {
    let mut c = crate::hidden("curl.exe");
    // Chỉ bộ cài Windows được dùng http, vì luôn kiểm SHA-256.
    let proto = if url.starts_with("http://") { "=http,https" } else { "=https" };
    c.args(["-fsSL", "--proto", proto, "--proto-redir", proto, "--ssl-revoke-best-effort", "--connect-timeout", "20", "--speed-limit", "2000", "--speed-time", "30"]).args(args).arg(url).stderr(Stdio::null());
    c
}

/// Tải trước các file lớn của Office bằng nhiều kết nối: máy chủ Microsoft giới hạn tốc độ từng kết nối.
/// Trả về thư mục phiên bản đã tải.
fn fast_office(to: &Path, o: &Office, label: &str, report: Report) -> Step<PathBuf> {
    let base = o.cdn.as_ref().ok_or("không có cdn")?;
    let text = |e: std::io::Error| e.to_string();
    let temp = to.join("tam");
    fs::create_dir_all(&temp).map_err(text)?;
    let cab = temp.join("v64.cab");
    let version = || -> Step<String> {
        if !curl(&["-o", &cab.to_string_lossy()], &format!("{base}v64.cab")).status().map_err(text)?.success() { return Err("không tải được v64.cab".into()); }
        crate::hidden("expand.exe").arg(&cab).arg("-F:VersionDescriptor.xml").arg(&temp).stdout(Stdio::null()).status().map_err(text)?;
        office_version(&String::from_utf8_lossy(&fs::read(temp.join("VersionDescriptor.xml")).map_err(text)?)).map(String::from).ok_or("không đọc được phiên bản".into())
    }();
    let _ = fs::remove_dir_all(&temp);
    let version = version?;
    let dir = to.join("Office\\Data").join(&version);
    fs::create_dir_all(&dir).map_err(text)?;
    let mut files = Vec::new();
    for name in ["stream.x64.x-none.dat", "stream.x64.x-none.arm64x.dat", "stream.x64.en-us.dat"] {
        let url = format!("{base}{version}/{name}");
        if let Some(size) = length(&url) { files.push((url, dir.join(name), size)); }
    }
    let total = files.iter().map(|f| f.2).sum::<u64>();
    if total == 0 { return Err("không có file nào".into()); }
    let got = parallel(&files, &|done| report(label, (done as f32 / total as f32).min(0.99)));
    // File tải dở có đủ dung lượng nhưng thiếu ruột: không để lại.
    if got.is_err() { for f in &files { let _ = fs::remove_file(&f.1); } }
    got.map(|_| dir)
}

/// Chia mọi file thành từng khúc, nhiều luồng cùng tải và ghi vào đúng chỗ.
fn parallel(files: &[(String, PathBuf, u64)], tick: &dyn Fn(u64) -> bool) -> Step {
    const PART: u64 = 32 * MB;
    const WORKERS: usize = 16;
    let mut jobs = Vec::new();
    for (url, path, size) in files {
        let f = fs::File::create(path).map_err(|e| format!("tạo {}: {e}", path.display()))?;
        f.set_len(*size).map_err(|e| format!("không đủ chỗ cho {}: {e}", path.display()))?;
        let f = std::sync::Arc::new(f);
        jobs.extend((0..size.div_ceil(PART)).map(|i| (url, f.clone(), i * PART, ((i + 1) * PART).min(*size))));
    }
    let (next, done, stop, failed) = (AtomicUsize::new(0), AtomicU64::new(0), AtomicBool::new(false), AtomicBool::new(false));
    let part = |url: &str, file: &fs::File, from: u64, end: u64| -> bool {
        let Ok(mut child) = curl(&["-r", &format!("{from}-{}", end - 1)], url).stdout(Stdio::piped()).spawn() else { return false };
        let (mut at, mut buf) = (from, vec![0u8; 256 << 10]);
        if let Some(mut out) = child.stdout.take() {
            while let Ok(n @ 1..) = out.read(&mut buf) {
                // Dài hơn đã hỏi: máy chủ bỏ qua khoảng byte, ghi tiếp sẽ đè sang khúc khác.
                if stop.load(Relaxed) || at + n as u64 > end || file.seek_write(&buf[..n], at).ok() != Some(n) { let _ = child.kill(); break; }
                at += n as u64;
                done.fetch_add(n as u64, Relaxed);
            }
        }
        let ok = child.wait().is_ok_and(|s| s.success()) && at == end;
        if !ok { done.fetch_sub(at - from, Relaxed); }
        ok
    };
    std::thread::scope(|s| {
        let all: Vec<_> = (0..WORKERS).map(|_| s.spawn(|| while let Some((url, file, from, end)) = jobs.get(next.fetch_add(1, Relaxed)) {
            if stop.load(Relaxed) { return; }
            if !(0..4).any(|n| { if n > 0 { sleep(Duration::from_secs(n)); } !stop.load(Relaxed) && part(url, file, *from, *end) }) && !stop.swap(true, Relaxed) { failed.store(true, Relaxed); }
        })).collect();
        while !all.iter().all(|t| t.is_finished()) {
            if !tick(done.load(Relaxed)) { stop.store(true, Relaxed); }
            sleep(Duration::from_millis(250));
        }
    });
    if failed.load(Relaxed) { return Err("mất kết nối khi đang tải".into()); }
    if stop.load(Relaxed) { return Err(STOPPED.into()); }
    Ok(())
}

fn fetch_office(kho: &Path, o: &Office, t: &Tool, report: Report) -> Step {
    let to = kho.join(office_dir(o));
    fs::create_dir_all(&to).map_err(|e| format!("tạo {}: {e}", to.display()))?;
    let xml = to.join("tai.xml");
    let full = Office { chosen: Vec::new(), ..o.clone() };
    fs::write(&xml, full.config(&to.to_string_lossy())).map_err(|e| format!("ghi {}: {e}", xml.display()))?;
    let mut label = format!("Đang tải {}", o.name);
    // Công cụ Office kiểm lại mọi file có sẵn và tự tải phần thiếu hoặc hỏng, nên bước này lỗi cũng không sao.
    let ahead = match fast_office(&to, o, &label, report) { Err(e) if e == STOPPED => return Err(e), r => r.ok() };
    if ahead.is_some() { label = format!("Đang kiểm tra {}", o.name); }
    let child = crate::hidden(&kho.join(&t.file).to_string_lossy()).arg("/download").arg(&xml).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("công cụ cài Office: {e}"))?;
    let total = (u64::from(o.mb) * MB) as f32;
    let mut ticks = 0u32;
    let mut ratio = 0.0;
    let code = wait(child, &mut || { if ticks % 8 == 0 { ratio = (crate::drivers::size(&to).unwrap_or(0) as f32 / total).min(0.99); } ticks += 1; report(&label, ratio) })?;
    // Công cụ này có thể trả mã 0 mà chưa tải gì.
    let got = crate::drivers::size(&to)?;
    if code != 0 || got < 500 * MB { return Err(format!("không tải được {} (mã {code}, được {} MB). Kiểm tra mạng, hoặc bỏ chọn Office", o.name, got / MB)); }
    // Công cụ chọn phiên bản khác với bản tải trước: bỏ bản thừa, không thì tốn gấp đôi chỗ.
    if let Some(d) = ahead.filter(|d| !d.join("i640.cab").is_file()) { fs::remove_dir_all(d).map_err(|e| e.to_string())?; }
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

#[cfg(test)]
mod tests {
    use super::office_version;
    #[test] fn doc_phien_ban_office() {
        assert_eq!(office_version(r#"<Available Build="1" I320Version="16.0.1.2" I640Version="16.0.17932.21236" />"#), Some("16.0.17932.21236"));
        assert_eq!(office_version(r#"I640Version="..\..\x""#), None);
        assert_eq!(office_version("khong co"), None);
    }
    // Cần mạng: cargo test -p caiwin-cli --lib -- --ignored
    #[test] #[ignore] fn tai_nhieu_ket_noi_dung_va_link_hong() {
        use super::{MB, STOPPED, parallel};
        use std::{path::PathBuf, time::Instant};
        let to = std::env::temp_dir().join(format!("caiwin-tai-{}.dat", std::process::id()));
        let file = |url: &str| [(url.to_string(), PathBuf::from(&to), 1000 * MB)];
        let good = "https://officecdn.microsoft.com/pr/7983BAC0-E531-40CF-BE00-FD24FE66619C/Office/Data/16.0.17932.21236/stream.x64.x-none.dat";
        assert_eq!(parallel(&file(good), &|done| done < 20 * MB).unwrap_err(), STOPPED);
        let start = Instant::now();
        assert_eq!(parallel(&file("https://officecdn.microsoft.com/khong-co"), &|_| true).unwrap_err(), "mất kết nối khi đang tải");
        assert!(start.elapsed().as_secs() < 60);
        std::fs::remove_file(&to).unwrap();
    }
}
