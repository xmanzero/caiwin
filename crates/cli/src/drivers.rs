//! Sao lưu driver của Windows đang chạy vào vùng tạm và chọn driver ổ cứng cho WinPE.
use caiwin_core::inf::{self, Class};
use std::{collections::{HashMap, HashSet}, fs, path::{Path, PathBuf}};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Keep { All, Storage, None }

impl Keep {
    pub fn parse(text: &str) -> Step<Self> {
        match text { "all" => Ok(Self::All), "storage" => Ok(Self::Storage), "none" => Ok(Self::None), _ => Err("--drivers phải là all, storage hoặc none".into()) }
    }
    pub fn label(self) -> &'static str {
        match self { Self::All => "nạp lại mọi driver của máy", Self::Storage => "chỉ nạp lại driver ổ cứng", Self::None => "không nạp driver của máy" }
    }
    /// Máy in luôn bị bỏ: Windows tự có, gói cũ hay kéo theo lỗi.
    fn wants(self, class: Class) -> bool {
        match self { Self::All => class != Class::Printer, Self::Storage => class == Class::Storage, Self::None => false }
    }
}

/// Dung lượng từng gói hãng thứ ba, đọc từ kho driver mà chưa ghi gì. Gói hãng thứ ba có bản sao .inf là oem*.inf.
pub fn sizes() -> Step<Vec<(Class, u64)>> {
    Ok(packages(Path::new(&std::env::var_os("SystemRoot").ok_or("thiếu SystemRoot")?))?.into_iter().map(|(_, c, n)| (c, n)).collect())
}

/// Các gói hãng thứ ba trong một thư mục Windows, đang chạy hay không đều được: thư mục gói, nhóm, dung lượng.
pub(crate) fn packages(windows: &Path) -> Step<Vec<(PathBuf, Class, u64)>> {
    let list = |p: &Path| fs::read_dir(p).map(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>()).map_err(|e| format!("đọc {}: {e}", p.display()));
    let is_inf = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("inf"));
    let oem: HashMap<Vec<u8>, Class> = list(&windows.join("INF"))?.into_iter().filter(is_inf)
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().starts_with("oem"))).filter_map(|p| fs::read(p).ok())
        .map(|b| { let c = inf::class(&b); (b, c) }).collect();
    let lengths: HashSet<u64> = oem.keys().map(|b| b.len() as u64).collect();
    let mut out = Vec::new();
    for package in list(&windows.join("System32\\DriverStore\\FileRepository"))? {
        let hit = list(&package).unwrap_or_default().iter().filter(|p| is_inf(p)).filter(|p| fs::metadata(p).is_ok_and(|m| lengths.contains(&m.len())))
            .find_map(|p| fs::read(p).ok().and_then(|b| oem.get(&b).copied()));
        if let Some(class) = hit { let n = size(&package)?; out.push((package, class, n)); }
    }
    Ok(out)
}

pub fn estimate(keep: Keep) -> Step<u64> {
    if keep == Keep::None { return Ok(0); }
    Ok(sizes()?.iter().filter(|(c, _)| keep.wants(*c)).map(|(_, n)| n).sum())
}

/// Driver cần lấy lại từ một Windows không chạy.
pub fn offline(windows: &Path, keep: Keep) -> Step<Vec<(PathBuf, u64)>> {
    if keep == Keep::None { return Ok(Vec::new()); }
    Ok(packages(windows)?.into_iter().filter(|(_, c, _)| keep.wants(*c)).map(|(p, _, n)| (p, n)).collect())
}

/// Chép các gói đó ra `to`. Mỗi thư mục trong kho driver là một gói đầy đủ, nạp lại được ngay.
pub fn copy_offline(packages: &[(PathBuf, u64)], to: &Path, report: crate::prepare::Report) -> Step {
    clean(to)?;
    for (n, (p, _)) in packages.iter().enumerate() {
        if !report("Đang cất driver của Windows cũ", n as f32 / packages.len() as f32) { return Err(crate::prepare::STOPPED.into()); }
        copy_extra(p, &to.join(p.file_name().unwrap_or_default()))?;
    }
    Ok(())
}

type Step<T = ()> = Result<T, String>;

/// Thư mục do chương trình tạo trong vùng tạm; được xoá và tạo lại mỗi lần chuẩn bị.
pub const BACKUP: &str = "driver-may";
pub const EXTRA: &str = "driver-them";

/// Mọi file trong thư mục, kể cả thư mục con. Không đi theo liên kết.
pub fn files(dir: &Path) -> Step<Vec<PathBuf>> {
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

/// Xuất mọi driver hãng thứ ba. Trả về thư mục từng gói và nhóm của nó.
pub fn export(dir: &Path) -> Step<Vec<(PathBuf, Class)>> {
    clean(dir)?;
    fs::create_dir_all(dir).map_err(|e| format!("tạo {}: {e}", dir.display()))?;
    let out = crate::hidden("pnputil.exe").args(["/export-driver", "*"]).arg(dir).output().map_err(|e| format!("pnputil: {e}"))?;
    let found = infs(dir)?;
    // Máy không có driver hãng thứ ba thì pnputil cũng báo lỗi; hai trường hợp không phân biệt được nên dừng để hỏi.
    if !out.status.success() || found.is_empty() {
        return Err(format!("sao lưu driver lỗi {:?}, được {} gói. Hãy bỏ chọn sao lưu driver", out.status.code(), found.len()));
    }
    // pnputil tạo mỗi gói một thư mục ngay dưới dir; gói có nhiều .inf chỉ tính một lần.
    let mut packages: Vec<(PathBuf, Class)> = Vec::new();
    for (inf, class) in found {
        let Some(p) = inf.strip_prefix(dir).ok().and_then(|p| p.components().next()).map(|c| dir.join(c)).filter(|p| *p != inf) else { continue };
        if !packages.iter().any(|(q, _)| *q == p) { packages.push((p, class)); }
    }
    Ok(packages)
}

/// Xuất driver rồi bỏ các nhóm không cần. Trả về số gói giữ lại.
pub fn backup(dir: &Path, keep: Keep) -> Step<usize> {
    let mut kept = 0;
    for (package, class) in export(dir)? { if keep.wants(class) { kept += 1; } else { clean(&package)?; } }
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
