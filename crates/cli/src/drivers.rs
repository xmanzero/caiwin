//! Sao lưu driver của Windows đang chạy vào vùng tạm và chọn driver ổ cứng cho WinPE.
use caiwin_core::inf::{self, Class};
use std::{fs, path::{Path, PathBuf}, process::Command};

type Step<T = ()> = Result<T, String>;

/// Thư mục do chương trình tạo trong vùng tạm; được xoá và tạo lại mỗi lần chuẩn bị.
pub const BACKUP: &str = "driver-may";
pub const EXTRA: &str = "driver-them";

/// Mọi file trong thư mục, kể cả thư mục con. Không đi theo liên kết.
fn files(dir: &Path) -> Step<Vec<PathBuf>> {
    let err = |e: std::io::Error| format!("đọc {}: {e}", dir.display());
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(err)? {
        let entry = entry.map_err(err)?;
        let kind = entry.file_type().map_err(err)?;
        if kind.is_dir() { out.extend(files(&entry.path())?) } else if kind.is_file() { out.push(entry.path()) }
    }
    Ok(out)
}

fn infs(dir: &Path) -> Step<Vec<(PathBuf, Class)>> {
    files(dir)?.into_iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("inf")))
        .map(|p| fs::read(&p).map(|b| (p.clone(), inf::class(&b))).map_err(|e| format!("đọc {}: {e}", p.display()))).collect()
}

pub fn size(dir: &Path) -> Step<u64> { Ok(files(dir)?.iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum()) }

pub fn clean(dir: &Path) -> Step {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("xoá {}: {e}", dir.display())),
        _ => Ok(()),
    }
}

/// Xuất mọi driver hãng thứ ba. Bỏ máy in: Windows tự có, gói cũ hay kéo theo lỗi. Trả về số gói.
pub fn backup(dir: &Path) -> Step<usize> {
    clean(dir)?;
    fs::create_dir_all(dir).map_err(|e| format!("tạo {}: {e}", dir.display()))?;
    let out = Command::new("pnputil.exe").args(["/export-driver", "*"]).arg(dir).output().map_err(|e| format!("pnputil: {e}"))?;
    let found = infs(dir)?;
    // Máy không có driver hãng thứ ba thì pnputil cũng báo lỗi; hai trường hợp không phân biệt được nên dừng để hỏi.
    if !out.status.success() || found.is_empty() {
        return Err(format!("sao lưu driver lỗi {:?}, được {} gói. Bỏ qua sao lưu: --drivers none", out.status.code(), found.len()));
    }
    let mut kept = 0;
    for (inf, class) in found {
        // pnputil tạo mỗi gói một thư mục ngay dưới dir.
        let package = inf.strip_prefix(dir).ok().and_then(|p| p.components().next()).map(|c| dir.join(c));
        match (class, package) { (Class::Printer, Some(p)) if p != inf => clean(&p)?, _ => kept += 1 }
    }
    Ok(kept)
}

/// Kiểm tra thư mục driver do người dùng đưa.
pub fn check_extra(from: &Path, stage: &Path) -> Step {
    let real = from.canonicalize().map_err(|e| format!("thư mục driver {}: {e}", from.display()))?;
    if stage.canonicalize().is_ok_and(|s| s.starts_with(&real) || real.starts_with(s.join(EXTRA))) || real.parent().is_none() {
        return Err("thư mục driver không được chứa vùng tạm hoặc là cả ổ đĩa".into());
    }
    if infs(from)?.is_empty() { return Err(format!("không thấy file .inf nào trong {}", from.display())); }
    Ok(())
}

pub fn copy_extra(from: &Path, to: &Path) -> Step {
    clean(to)?;
    for f in files(from)? {
        let dest = to.join(f.strip_prefix(from).map_err(|e| e.to_string())?);
        fs::create_dir_all(dest.parent().unwrap_or(to)).and_then(|_| fs::copy(&f, &dest)).map_err(|e| format!("chép {}: {e}", f.display()))?;
    }
    Ok(())
}

/// Thư mục chứa driver ổ cứng, để đưa vào boot.wim.
pub fn storage(dir: &Path) -> Step<Vec<PathBuf>> {
    let mut out: Vec<_> = infs(dir)?.into_iter().filter(|(_, c)| *c == Class::Storage).filter_map(|(p, _)| p.parent().map(Path::to_owned)).collect();
    out.sort();
    out.dedup();
    Ok(out)
}
