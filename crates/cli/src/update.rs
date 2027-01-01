//! Tự cập nhật: hỏi bản mới trên GitHub, kiểm chữ ký, tải rồi thay các file cạnh chương trình.
//! Chương trình chạy quyền quản trị, nên chỉ nhận bản do đúng khoá của caiwin.net ký, kể cả khi trang tải bị chiếm.
//! `kho`, `danh-muc.json` và mọi file khác trong thư mục được giữ nguyên.
use caiwin_core::update::{Bundle, Release};
use std::{fs, io, path::{Path, PathBuf}, thread::sleep, time::Duration};

type Step<T = ()> = Result<T, String>;
type Report<'a> = &'a dyn Fn(&str, f32) -> bool;
/// Khoá công khai. Khoá ký nằm trên máy phát hành, xem tools/release.py.
const KEY: &str = "3f6ae176193dff7f4a68256b9ea0a57631a767b417ec20a613b484347e87d551";
const HOME: &str = "https://github.com/xmanzero/caiwin/releases";
/// Thư mục làm việc cạnh chương trình: cùng ổ nên chỉ cần đổi tên file.
const WORK: &str = "cap-nhat";
/// Có file này là đang thay dở.
const SWAPPING: &str = "dang-thay";
const SKIP: &str = "cap-nhat-bo-qua.txt";

/// CAIWIN_CAPNHAT: lấy từ nơi khác để thử. Vẫn phải đúng chữ ký.
fn home() -> String { std::env::var("CAIWIN_CAPNHAT").unwrap_or_else(|_| HOME.into()) }
fn here() -> Step<PathBuf> { std::env::current_exe().ok().and_then(|p| p.parent().map(Into::into)).ok_or_else(|| "không biết thư mục chương trình".into()) }

/// Bản mới hơn bản đang chạy. Không có mạng, không đọc được: coi như không có.
pub fn check() -> Option<Release> {
    let url = format!("{}/latest/download/cap-nhat.json", home());
    let out = crate::store::curl(&["--max-time", "20", "--max-filesize", "200000"], &url).output().ok().filter(|o| o.status.success())?;
    let r = serde_json::from_slice::<Bundle>(&out.stdout).ok()?.open(KEY)?;
    r.newer_than(env!("CARGO_PKG_VERSION")).then_some(r)
}

pub fn skipped(r: &Release) -> bool { here().is_ok_and(|d| fs::read_to_string(d.join(SKIP)).is_ok_and(|t| t.trim() == r.version)) }
pub fn skip(version: &str) { if let Ok(d) = here() { let _ = fs::write(d.join(SKIP), version); } }

/// Thư mục chương trình có ghi được không, ví dụ USB khoá ghi hoặc đĩa CD.
pub fn writable() -> bool {
    let Ok(f) = here().map(|d| d.join("caiwin-thu-ghi.tmp")) else { return false };
    let ok = fs::write(&f, "x").is_ok();
    let _ = fs::remove_file(&f);
    ok
}

/// Tải và thay file. Lỗi ở bước nào thì bản đang dùng vẫn nguyên ở bước đó.
pub fn apply(r: &Release, report: Report) -> Step {
    if crate::prepare::pending().is_some() { return Err("máy đang chờ khởi động lại để cài Windows. Cài xong hoặc huỷ lần cài đó rồi hãy cập nhật".into()); }
    let dir = here()?;
    clean(&dir)?;
    let work = dir.join(WORK);
    fs::create_dir_all(&work).map_err(|e| format!("không ghi được vào {}: {e}", dir.display()))?;
    let run = || -> Step {
        let zip = work.join("ban-moi.zip");
        let url = format!("{}/download/v{}/{}", home(), r.version, r.zip);
        crate::store::get(&url, &zip, r.bytes, &|x| report(&format!("Đang tải bản {}", r.version), x * 0.95))?;
        if !crate::prepare::hash(&zip)?.eq_ignore_ascii_case(&r.sha256) { return Err("file tải về bị hỏng (SHA-256 không khớp). Hãy thử lại".into()); }
        if !report("Đang thay file", 0.96) { return Err("đã dừng theo yêu cầu".into()); }
        let new = unpack(&zip, &work.join("moi"))?;
        if !new.iter().any(|f| f == Path::new("caiwin.exe")) { return Err("bản mới thiếu caiwin.exe".into()); }
        swap(&dir, new)
    };
    let result = run();
    if result.is_err() { let _ = clean(&dir); }
    result
}

/// Giải nén, bỏ thư mục ngoài cùng của file zip.
fn unpack(zip: &Path, to: &Path) -> Step<Vec<PathBuf>> {
    let text = |e: &dyn std::fmt::Display| format!("giải nén bản mới: {e}");
    let mut z = zip::ZipArchive::new(fs::File::open(zip).map_err(|e| text(&e))?).map_err(|e| text(&e))?;
    let mut out = Vec::new();
    for n in 0..z.len() {
        let mut f = z.by_index(n).map_err(|e| text(&e))?;
        if f.is_dir() { continue; }
        let name = f.enclosed_name().ok_or("giải nén bản mới: tên file không hợp lệ")?;
        let rel: PathBuf = name.components().skip(1).collect();
        if rel.as_os_str().is_empty() { continue; }
        let path = to.join(&rel);
        fs::create_dir_all(path.parent().unwrap_or(to)).map_err(|e| text(&e))?;
        let mut w = fs::File::create(&path).map_err(|e| text(&e))?;
        io::copy(&mut f, &mut w).and_then(|_| w.sync_all()).map_err(|e| text(&e))?;
        out.push(rel);
    }
    Ok(out)
}

fn shift(from: &Path, to: &Path) -> io::Result<()> { if let Some(p) = to.parent() { fs::create_dir_all(p)?; } fs::rename(from, to) }

/// Windows cho đổi tên file đang chạy, chỉ không cho ghi đè. caiwin.exe thay sau cùng: mất điện giữa chừng
/// thì người dùng mở lên vẫn là bản cũ, và `clean` trả lại các file đã thay.
fn swap(dir: &Path, mut new: Vec<PathBuf>) -> Step {
    let work = dir.join(WORK);
    new.sort_by_key(|f| f == Path::new("caiwin.exe"));
    fs::write(work.join(SWAPPING), "").map_err(|e| format!("ghi {}: {e}", work.display()))?;
    for f in &new {
        let at = dir.join(f);
        let done = (if at.exists() { shift(&at, &work.join("cu").join(f)) } else { Ok(()) }).and_then(|()| shift(&work.join("moi").join(f), &at));
        if let Err(e) = done { return Err(format!("không thay được {}: {e}. Đã giữ bản cũ", f.display())); }
    }
    fs::remove_file(work.join(SWAPPING)).map_err(|e| format!("ghi {}: {e}", work.display()))
}

/// Trả lại bản cũ nếu lần thay trước dở dang, rồi xoá thư mục làm việc.
fn clean(dir: &Path) -> Step {
    let work = dir.join(WORK);
    if !work.exists() { return Ok(()); }
    if work.join(SWAPPING).exists() {
        let old = work.join("cu");
        for f in if old.is_dir() { crate::drivers::files(&old)? } else { vec![] } {
            let at = dir.join(f.strip_prefix(&old).map_err(|e| e.to_string())?);
            let back = || { if at.exists() { shift(&at, &work.join("bo").join(f.strip_prefix(&old).unwrap_or(&f)))?; } shift(&f, &at) };
            back().map_err(|e| format!("không trả lại được {}: {e}. Hãy tải lại caiwin.net", at.display()))?;
        }
        fs::remove_file(work.join(SWAPPING)).map_err(|e| e.to_string())?;
    }
    fs::remove_dir_all(&work).map_err(|e| format!("xoá {}: {e}", work.display()))
}

/// Gọi lúc mở chương trình. Bản cũ vừa thoát có thể còn giữ file thêm vài giây.
pub fn tidy() { if let Ok(d) = here() { for _ in 0..20 { if clean(&d).is_ok() { return; } sleep(Duration::from_millis(500)); } } }

/// Mở bản mới. Biến môi trường cho nó biết vừa cập nhật từ bản nào.
pub fn restart() -> Step { let exe = here()?.join("caiwin.exe"); std::process::Command::new(&exe).env("CAIWIN_TU_BAN", env!("CARGO_PKG_VERSION")).spawn().map(drop).map_err(|e| format!("đã cập nhật xong nhưng không tự mở lại được ({e}). Hãy mở lại caiwin.exe")) }

#[cfg(test)]
mod tests {
    use super::*;
    fn place(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("caiwin-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        for (f, t) in [("caiwin.exe", "cu"), ("a.dll", "cu"), ("kho/x.msi", "kho"), ("danh-muc.json", "tiem")] { fs::create_dir_all(d.join(f).parent().unwrap()).unwrap(); fs::write(d.join(f), t).unwrap(); }
        for f in ["caiwin.exe", "a.dll", "giay-phep/moi.txt"] { let p = d.join(WORK).join("moi").join(f); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(p, "moi").unwrap(); }
        d
    }
    fn read(d: &Path, f: &str) -> String { fs::read_to_string(d.join(f)).unwrap_or_default() }
    #[test] fn thay_file_va_giu_kho() {
        let d = place("thay");
        swap(&d, ["caiwin.exe", "a.dll", "giay-phep/moi.txt"].map(PathBuf::from).into()).unwrap();
        clean(&d).unwrap();
        assert_eq!(["caiwin.exe", "a.dll", "giay-phep/moi.txt", "kho/x.msi", "danh-muc.json"].map(|f| read(&d, f)), ["moi", "moi", "moi", "kho", "tiem"]);
        assert!(!d.join(WORK).exists());
        fs::remove_dir_all(d).unwrap();
    }
    #[test] fn thay_do_dang_thi_tra_lai_ban_cu() {
        let d = place("do-dang");
        // File cuối không có trong bản mới: lỗi sau khi a.dll đã thay.
        fs::remove_file(d.join(WORK).join("moi/caiwin.exe")).unwrap();
        assert!(swap(&d, ["a.dll", "caiwin.exe"].map(PathBuf::from).into()).is_err());
        assert_eq!(read(&d, "a.dll"), "moi");
        clean(&d).unwrap();
        assert_eq!(["caiwin.exe", "a.dll", "kho/x.msi"].map(|f| read(&d, f)), ["cu", "cu", "kho"]);
        assert!(!d.join(WORK).exists());
        fs::remove_dir_all(d).unwrap();
    }
}
