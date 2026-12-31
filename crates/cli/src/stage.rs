//! Vùng tạm tạo bằng cách thu nhỏ ổ C:, cho máy chỉ có một ổ. Cài xong thì xoá và trả lại dung lượng.
use caiwin_core::{disk::{Partition, PartitionRef, locate}, job::{STAGE_DIR, TempStage}};
use caiwin_winsys::{disk, volume};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path, thread::sleep, time::Duration};

type Step<T = ()> = Result<T, String>;
const MARK: &str = "vung-tam.json";
const MB: u64 = 1 << 20;

/// Ghi trong vùng tạm ngay khi tạo, để luôn huỷ được dù chưa có job.json.
#[derive(Serialize, Deserialize)]
struct Mark { target: PartitionRef, stage: TempStage }

pub struct Created { pub letter: char, pub target: Partition, pub stage: TempStage }

pub fn diskpart(lines: &[String]) -> Step {
    let script = std::env::temp_dir().join(format!("caiwin-{}.txt", std::process::id()));
    fs::write(&script, lines.join("\r\n") + "\r\n").map_err(|e| format!("ghi kịch bản diskpart: {e}"))?;
    let out = crate::hidden("diskpart.exe").arg("/s").arg(&script).output();
    let _ = fs::remove_file(&script);
    let out = out.map_err(|e| format!("diskpart: {e}"))?;
    if out.status.success() { return Ok(()); }
    let text = String::from_utf8_lossy(&out.stdout);
    let last: Vec<_> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    Err(format!("diskpart lỗi {}: {}", out.status.code().unwrap_or(-1), last[last.len().saturating_sub(2)..].join(" ")))
}

/// Volume của phân vùng hiện ra sau một lúc.
pub fn volume_of(p: &Partition) -> Step<String> {
    for _ in 0..40 {
        if let Some(v) = volume::find(p) { return Ok(v); }
        sleep(Duration::from_millis(250));
    }
    Err("Windows không thấy volume của phân vùng".into())
}

pub fn letter_of(p: &Partition) -> Step<char> {
    volume::ensure_letter(&volume_of(p)?).map_err(|e| e.to_string())?.chars().next().ok_or("không gắn được ký tự ổ".into())
}

/// Phân vùng bắt đầu ở MB tròn ngay sau ổ C: đã thu nhỏ; chừa 1 MB cho phần làm tròn.
fn place(target_end: u64, shrink_mb: u64) -> (u64, u64) { (target_end.div_ceil(MB) * MB, shrink_mb - 1) }

pub fn create(target: &Partition, letter: char, mb: u64) -> Step<Created> {
    diskpart(&[format!("select volume {letter}"), format!("shrink desired={mb} minimum={mb}")])
        .map_err(|e| format!("không thu nhỏ được ổ {letter}: thêm {mb} MB cho vùng tạm ({e})"))?;
    let undo = |e: String| {
        let back = diskpart(&[format!("select volume {letter}"), format!("extend size={mb}")]);
        match back { Ok(()) => e, Err(b) => format!("{e}; chưa trả lại được {mb} MB cho ổ {letter}: ({b})") }
    };
    let same_start = |p: &&Partition| p.disk_number == target.disk_number && p.reference.offset == target.reference.offset;
    let small = disk::partitions().iter().find(same_start).cloned().ok_or_else(|| undo("không đọc lại được ổ C:".into()))?;
    let (offset, size) = place(small.reference.offset + small.reference.size, mb);
    diskpart(&[format!("select disk {}", target.disk_number), format!("create partition primary size={size} offset={}", offset / 1024)]).map_err(undo)?;
    let made = disk::partitions().into_iter().find(|p| p.disk_number == target.disk_number && p.reference.offset == offset)
        .ok_or("không thấy phân vùng vừa tạo")?;
    let stage = TempStage { partition: made.reference.clone(), shrunk_mb: mb };
    let finish = || -> Step<char> {
        let l = letter_of(&made)?;
        diskpart(&[format!("select volume {l}"), "format fs=ntfs quick label=CAIWIN".into()])?;
        let dir = format!("{l}:\\{STAGE_DIR}");
        let mark = serde_json::to_vec(&Mark { target: small.reference.clone(), stage: stage.clone() }).map_err(|e| e.to_string())?;
        fs::create_dir_all(&dir).and_then(|_| fs::write(format!("{dir}\\{MARK}"), mark)).map_err(|e| format!("ghi vùng tạm: {e}"))?;
        Ok(l)
    };
    match finish() {
        Ok(l) => Ok(Created { letter: l, target: small, stage }),
        Err(e) => Err(match remove(&small.reference, &stage) { Ok(()) => e, Err(b) => format!("{e}; {b}") }),
    }
}

/// Xoá vùng tạm và trả dung lượng cho ổ Windows. Chạy lại được nếu bị ngắt giữa chừng.
pub fn remove(target: &PartitionRef, stage: &TempStage) -> Step {
    let all = disk::partitions();
    let windows = locate(&all, target);
    if let Ok(p) = locate(&all, &stage.partition) {
        // Chưa chắc nới lại được ổ Windows thì chưa xoá gì.
        let windows = windows.map_err(|e| format!("ổ Windows đã đổi, giữ nguyên vùng tạm: {e}"))?;
        if p.reference.offset < windows.reference.offset + windows.reference.size || p.disk_number != windows.disk_number { return Err("vùng tạm không nằm sau ổ Windows".into()); }
        let l = letter_of(p)?;
        if std::env::current_exe().is_ok_and(|e| e.to_string_lossy().to_ascii_uppercase().starts_with(&format!("{l}:"))) { return Err("không thể xoá vùng tạm khi đang chạy từ chính nó".into()); }
        if !volume::is_on(&volume::from_letter(l).map_err(|e| e.to_string())?, p) { return Err("ký tự ổ vùng tạm không khớp".into()); }
        diskpart(&[format!("select volume {l}"), "delete partition override".into()])?;
    } else if windows.is_err() {
        return Ok(()); // Vùng tạm không còn và ổ Windows đã đổi kích thước: việc đã xong từ trước.
    }
    let windows = locate(&disk::partitions(), target).map_err(|e| e.to_string())?.clone();
    diskpart(&[format!("select volume {}", letter_of(&windows)?), format!("extend size={}", stage.shrunk_mb)])
}

pub fn unmark(dir: &Path) -> Step { crate::prepare::remove(&dir.join(MARK)) }

/// Vùng tạm này do thu nhỏ ổ C: mà có thì xoá luôn phân vùng. Trả về false nếu là ổ thường.
pub fn remove_marked(dir: &Path) -> Step<bool> {
    let text = match fs::read(dir.join(MARK)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        r => r.map_err(|e| format!("đọc {MARK}: {e}"))?,
    };
    let m: Mark = serde_json::from_slice(&text).map_err(|e| format!("{MARK} hỏng: {e}"))?;
    remove(&m.target, &m.stage)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{MB, place};
    #[test] fn vung_tam_nam_gon_trong_phan_thu_nho() {
        for end in [100 * MB, 100 * MB + 512, 101 * MB - 512] {
            let (offset, size) = place(end, 5000);
            assert!(offset >= end && offset % MB == 0);
            assert!(offset + size * MB <= end + 5000 * MB);
        }
    }
}
