//! Quy trình cài trong WinPE. Mọi bước chạy lại được từ đầu sau khi mất điện.
use crate::stage::Stage;
use caiwin_core::{disk::{Partition, PartitionRef, locate}, job::{Job, Phase}};
use caiwin_winsys::{disk, machine, volume};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, os::windows::process::CommandExt, path::Path, process::{Command, Stdio}};

pub struct Failure {
    pub message: String,
    /// Đã qua điểm không quay lại: Windows cũ không còn.
    pub committed: bool,
}

type Step<T = ()> = Result<T, String>;
pub type Progress<'a> = &'a dyn Fn(&str, f32);

struct Target { partition: Partition, volume: String }

fn resolve(all: &[Partition], want: &PartitionRef, what: &str) -> Step<Target> {
    let partition = locate(all, want).map_err(|e| format!("{what}: {e}"))?.clone();
    let volume = volume::find(&partition).ok_or_else(|| format!("{what}: Windows không thấy volume trên phân vùng này"))?;
    Ok(Target { partition, volume })
}

pub fn run(stage: &Stage, progress: Progress) -> Result<(), Failure> {
    let mut committed = false;
    steps(stage, progress, &mut committed).map_err(|message| Failure { message, committed })
}

fn steps(stage: &Stage, progress: Progress, committed: &mut bool) -> Step {
    if !machine::is_winpe() { return Err("chỉ được chạy trong WinPE".into()); }
    let job = stage.job()?;
    let mut state = stage.state()?.for_job(&job);
    *committed = state.phase != Phase::Pending;
    let parts = disk::partitions();
    let efi = resolve(&parts, &job.efi, "Phân vùng EFI")?;
    let target = resolve(&parts, &job.target, "Phân vùng cài Windows")?;
    if target.volume == stage.volume || efi.volume == stage.volume { return Err("vùng tạm trùng phân vùng cài".into()); }

    if state.phase == Phase::Installed {
        // Mất điện đúng lúc dọn dẹp: Windows đã xong, chỉ cần trả lại khởi động.
        return finish_boot(stage, &job, &efi.volume, &volume::ensure_letter(&efi.volume).map_err(|e| e.to_string())?);
    }

    // --- Trước điểm không quay lại: chỉ đọc ---
    let image = stage.dir.join(&job.image.file);
    let unattend = job.unattend.as_ref().map(|f| fs::read(stage.dir.join(f)).map_err(|e| format!("đọc {f}: {e}"))).transpose()?;
    verify(&image, &job.image.sha256, progress)?;
    stage.log("verify-ok");
    let efi_root = volume::ensure_letter(&efi.volume).map_err(|e| format!("gắn ổ EFI: {e}"))?;
    let root = volume::ensure_letter(&target.volume).map_err(|e| format!("gắn ổ cài: {e}"))?;
    let bcd = format!("{efi_root}EFI\\Microsoft\\Boot\\BCD");

    // Mất điện từ đây trở đi thì máy phải tự vào lại WinPE.
    if let Some(entry) = &job.pe_boot_entry {
        // Boot manager chỉ dùng mục mặc định khi mục đó có trong displayorder.
        // addfirst: giữ nguyên các hệ điều hành khác của máy.
        exec(stage, "bcdedit.exe", &["/store", &bcd, "/displayorder", entry, "/addfirst"])?;
        exec(stage, "bcdedit.exe", &["/store", &bcd, "/default", entry])?;
        exec(stage, "bcdedit.exe", &["/store", &bcd, "/timeout", "3"])?;
        flush(&efi.volume, "EFI")?;
        // /v: không có nó, bcdedit in mục mặc định là "{default}" thay vì GUID.
        // Đọc lại: chưa chắc chắn WinPE là mặc định thì chưa được xoá gì.
        let now = exec(stage, "bcdedit.exe", &["/store", &bcd, "/enum", "{bootmgr}", "/v"])?;
        if !now.to_ascii_lowercase().contains(&entry.to_ascii_lowercase()) { return Err("không đặt được WinPE làm mặc định".into()); }
    }
    state.attempts += 1;
    state.phase = Phase::Installing;
    stage.save(&state)?;
    *committed = true;
    stage.log(&format!("commit lan={}", state.attempts));

    // --- Điểm không quay lại ---
    progress("Đang format phân vùng", 0.0);
    if !volume::is_on(&target.volume, &target.partition) || volume::letter(&target.volume).as_deref() != Some(root.as_str()) {
        return Err("phân vùng thay đổi ngay trước khi format, đã dừng".into());
    }
    let drive = root.trim_end_matches('\\');
    exec(stage, "format.com", &[drive, "/FS:NTFS", "/Q", "/Y", "/V:Windows"])?;
    stage.log("format-ok");

    apply(stage, &image, job.image.index, &root, progress)?;
    stage.log("apply-ok");

    if let Some(xml) = unattend {
        let panther = format!("{root}Windows\\Panther");
        fs::create_dir_all(&panther).and_then(|_| fs::write(format!("{panther}\\unattend.xml"), xml)).map_err(|e| format!("ghi unattend: {e}"))?;
    }
    progress("Đang tạo khởi động", 1.0);
    exec(stage, "bcdboot.exe", &[&format!("{root}Windows"), "/s", efi_root.trim_end_matches('\\'), "/f", "UEFI"])?;
    // Windows mới phải nằm trên đĩa trước khi ghi nhận là đã cài.
    flush(&target.volume, "phân vùng cài")?;
    flush(&efi.volume, "EFI")?;
    stage.log("boot-ok");
    state.phase = Phase::Installed;
    stage.save(&state)?;
    finish_boot(stage, &job, &efi.volume, &efi_root)
}

fn flush(volume: &str, what: &str) -> Step { volume::flush(volume).map_err(|e| format!("ghi {what} xuống đĩa: {e}")) }

/// bcdboot đã đặt Windows mới làm mặc định; gỡ mục WinPE. Mục không còn thì coi như xong.
fn finish_boot(stage: &Stage, job: &Job, efi_volume: &str, efi_root: &str) -> Step {
    if let Some(entry) = &job.pe_boot_entry {
        let bcd = format!("{efi_root}EFI\\Microsoft\\Boot\\BCD");
        if exec(stage, "bcdedit.exe", &["/store", &bcd, "/enum", entry]).is_ok() {
            exec(stage, "bcdedit.exe", &["/store", &bcd, "/delete", entry])?;
        }
        flush(efi_volume, "EFI")?;
    }
    stage.log("installed");
    Ok(())
}

fn verify(image: &Path, want: &str, progress: Progress) -> Step {
    let mut f = fs::File::open(image).map_err(|e| format!("mở file cài: {e}"))?;
    let total = f.metadata().map_err(|e| e.to_string())?.len().max(1);
    let (mut hash, mut buf, mut done) = (Sha256::new(), vec![0u8; 4 << 20], 0u64);
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("đọc file cài: {e}"))?;
        if n == 0 { break; }
        hash.update(&buf[..n]);
        done += n as u64;
        progress("Đang kiểm tra file cài", done as f32 / total as f32);
    }
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got.eq_ignore_ascii_case(want) { Ok(()) } else { Err("file cài bị hỏng (SHA-256 không khớp)".into()) }
}

fn command(program: &str) -> Command {
    let mut c = Command::new(program);
    c.creation_flags(0x0800_0000 /* CREATE_NO_WINDOW */).stdin(Stdio::null());
    c
}

fn exec(stage: &Stage, program: &str, args: &[&str]) -> Step<String> {
    let out = command(program).args(args).output().map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() { return Ok(String::from_utf8_lossy(&out.stdout).into_owned()); }
    let detail = [out.stdout, out.stderr].concat();
    stage.log(&format!("{program} {args:?} ma={:?}: {}", out.status.code(), String::from_utf8_lossy(&detail).split_whitespace().collect::<Vec<_>>().join(" ")));
    Err(format!("{program} lỗi {}", out.status.code().unwrap_or(-1)))
}

/// Lấy số phần trăm cuối cùng DISM in ra, ví dụ `[==  42.0%  ]`.
fn last_percent(text: &str) -> Option<f32> {
    let head = &text[..text.rfind('%')?];
    head[head.rfind(|c: char| !c.is_ascii_digit() && c != '.').map_or(0, |i| i + 1)..].parse().ok()
}

fn apply(stage: &Stage, image: &Path, index: u32, root: &str, progress: Progress) -> Step {
    progress("Đang cài Windows", 0.0);
    let mut child = command("dism.exe")
        .args(["/English", "/Apply-Image", &format!("/ImageFile:{}", image.display()), &format!("/Index:{index}"), &format!("/ApplyDir:{root}"),
            &format!("/LogPath:{}", stage.dir.join("dism.log").display())])
        .stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("dism: {e}"))?;
    let mut out = child.stdout.take().ok_or("dism: không đọc được đầu ra")?;
    let (mut buf, mut tail, mut logged) = ([0u8; 512], String::new(), 0);
    while let Ok(n @ 1..) = out.read(&mut buf) {
        tail.push_str(&String::from_utf8_lossy(&buf[..n]));
        if let Some(p) = last_percent(&tail) {
            progress("Đang cài Windows", p / 100.0);
            if p as u32 / 10 > logged { logged = p as u32 / 10; stage.log(&format!("apply {}%", logged * 10)); }
        }
        if tail.len() > 2000 { tail = tail.chars().rev().take(500).collect::<Vec<_>>().into_iter().rev().collect(); }
    }
    let status = child.wait().map_err(|e| format!("dism: {e}"))?;
    if status.success() { return Ok(()); }
    stage.log(&format!("dism: {}", tail.split_whitespace().collect::<Vec<_>>().join(" ")));
    Err(format!("dism lỗi {}", status.code().unwrap_or(-1)))
}

#[cfg(test)]
mod tests {
    use super::last_percent;
    #[test] fn doc_phan_tram_dism() {
        assert_eq!(last_percent("[=   2.0%  ]\r[== 42.5%   "), Some(42.5));
        assert_eq!(last_percent("Deployment Image"), None);
        assert_eq!(last_percent("[100.0%]"), Some(100.0));
    }
}
