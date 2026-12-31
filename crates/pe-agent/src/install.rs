//! Quy trình cài trong WinPE. Mọi bước chạy lại được từ đầu sau khi mất điện.
use crate::stage::Stage;
use caiwin_core::{disk::{Partition, PartitionRef, locate}, job::{AFTER_DIR, Job, Phase}};
use caiwin_winsys::{disk, machine, volume};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, os::windows::process::CommandExt, path::Path, process::{Command, Stdio}, time::{Duration, Instant}};

pub struct Failure {
    pub message: String,
    /// Đã qua điểm không quay lại: Windows cũ không còn.
    pub committed: bool,
}

type Step<T = ()> = Result<T, String>;
pub type Progress<'a> = &'a dyn Fn(&str, f32);

struct Target { partition: Partition, volume: String }

/// Ổ và volume hiện ra dần sau khi WinPE nhận thiết bị: thử lại tới 20 giây rồi mới báo lỗi.
pub fn wait_for<T>(mut f: impl FnMut() -> Step<T>) -> Step<T> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match f() { Err(_) if Instant::now() < end => std::thread::sleep(Duration::from_millis(500)), r => return r }
    }
}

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
    let (boot, target) = wait_for(|| {
        let parts = disk::partitions();
        Ok((resolve(&parts, &job.boot, "Phân vùng khởi động")?, resolve(&parts, &job.target, "Phân vùng cài Windows")?))
    })?;
    if target.volume == stage.volume || boot.volume == stage.volume { return Err("vùng tạm trùng phân vùng cài".into()); }

    if state.phase == Phase::Installed {
        // Mất điện đúng lúc dọn dẹp: Windows đã xong, chỉ cần trả lại khởi động.
        return finish_boot(stage, &job, &boot.volume, &volume::ensure_letter(&boot.volume).map_err(|e| e.to_string())?);
    }

    // --- Trước điểm không quay lại: chỉ đọc ---
    let image = stage.dir.join(&job.image.file);
    let unattend = job.unattend.as_ref().map(|f| fs::read(stage.dir.join(f)).map_err(|e| format!("đọc {f}: {e}"))).transpose()?;
    verify(&image, &job.image.sha256, progress)?;
    stage.log("verify-ok");
    let boot_root = volume::ensure_letter(&boot.volume).map_err(|e| format!("gắn ổ khởi động: {e}"))?;
    let root = volume::ensure_letter(&target.volume).map_err(|e| format!("gắn ổ cài: {e}"))?;
    let bcd = bcd_path(&job, &boot_root);
    let kept = stage.dir.join("khoi-dong");
    let shared = boot.volume == target.volume && job.pe_boot_entry.is_some();

    // Mất điện từ đây trở đi thì máy phải tự vào lại WinPE.
    if let Some(entry) = &job.pe_boot_entry {
        if !has_entry(stage, &bcd, entry) { return Err("ổ khởi động không có mục WinPE của caiwin.net".into()); }
        // Boot manager chỉ dùng mục mặc định khi mục đó có trong displayorder.
        // addfirst: giữ nguyên các hệ điều hành khác của máy.
        exec(stage, "bcdedit.exe", &["/store", &bcd, "/displayorder", entry, "/addfirst"])?;
        exec(stage, "bcdedit.exe", &["/store", &bcd, "/default", entry])?;
        flush(&boot.volume, "phân vùng khởi động")?;
        // /v: không có nó, bcdedit in mục mặc định là "{default}" thay vì GUID.
        // Đọc lại: chưa chắc chắn WinPE là mặc định thì chưa được xoá gì.
        let now = exec(stage, "bcdedit.exe", &["/store", &bcd, "/enum", "{bootmgr}", "/v"])?;
        if !now.to_ascii_lowercase().contains(&entry.to_ascii_lowercase()) { return Err("không đặt được WinPE làm mặc định".into()); }
    }
    // Máy BIOS cũ, file khởi động nằm chung ổ cài: format sẽ xoá mất, nên cất đi để trả lại ngay sau đó.
    if shared { keep_boot(Path::new(&boot_root), &kept).map_err(|e| format!("cất file khởi động: {e}"))?; flush(&stage.volume, "vùng tạm")?; }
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
    if shared {
        // Từ lúc format tới đây (vài giây) mất điện thì máy không tự khởi động được. Không có cách nào ngắn hơn trên máy một phân vùng.
        copy_plain(&kept, Path::new(&boot_root)).map_err(|e| format!("trả lại file khởi động: {e}"))?;
        exec(stage, "bootsect.exe", &["/nt60", drive, "/force"])?;
        flush(&boot.volume, "phân vùng khởi động")?;
    }
    stage.log("format-ok");

    apply(stage, &image, job.image.index, &root, progress)?;
    stage.log("apply-ok");

    for set in &job.drivers { add_drivers(stage, set, &root, progress); }

    if let Some(xml) = unattend {
        let panther = format!("{root}Windows\\Panther");
        fs::create_dir_all(&panther).and_then(|_| fs::write(format!("{panther}\\unattend.xml"), xml)).map_err(|e| format!("ghi unattend: {e}"))?;
    }
    // Chương trình dọn dẹp chạy từ ổ mới, vì vùng tạm có thể bị xoá.
    let after = format!("{root}{AFTER_DIR}");
    fs::create_dir_all(&after).map_err(|e| format!("tạo {AFTER_DIR}: {e}"))?;
    for f in ["caiwin-cli.exe", "job.json", "bcd-ids.txt"] {
        if stage.dir.join(f).exists() { fs::copy(stage.dir.join(f), format!("{after}\\{f}")).map_err(|e| format!("chép {f}: {e}"))?; }
    }
    // Phần mềm và tuỳ chỉnh: thiếu cũng không được làm hỏng lần cài.
    for name in &job.carry {
        progress("Đang chép phần mềm", 1.0);
        if let Err(e) = copy_tree(&stage.dir.join(name), &Path::new(&after).join(name)) { stage.log(&format!("mang-loi {name}: {e}")); }
    }
    progress("Đang tạo khởi động", 1.0);
    exec(stage, "bcdboot.exe", &[&format!("{root}Windows"), "/s", boot_root.trim_end_matches('\\'), "/f", if job.boot.id.is_mbr() { "BIOS" } else { "UEFI" }])?;
    // Windows mới phải nằm trên đĩa trước khi ghi nhận là đã cài.
    flush(&target.volume, "phân vùng cài")?;
    flush(&boot.volume, "phân vùng khởi động")?;
    stage.log("boot-ok");
    state.phase = Phase::Installed;
    stage.save(&state)?;
    finish_boot(stage, &job, &boot.volume, &boot_root)
}

/// bcdedit trả mã 0 cả khi mục không còn, nên phải tìm GUID trong đầu ra.
fn has_entry(stage: &Stage, bcd: &str, entry: &str) -> bool {
    exec(stage, "bcdedit.exe", &["/store", bcd, "/enum", entry, "/v"]).is_ok_and(|t| t.to_ascii_lowercase().contains(&entry.to_ascii_lowercase()))
}

fn bcd_path(job: &Job, root: &str) -> String { format!("{root}{}\\BCD", if job.boot.id.is_mbr() { "Boot" } else { "EFI\\Microsoft\\Boot" }) }

/// Cất bootmgr và thư mục Boot. Bản cất dở không bao giờ thay bản tốt: ghi ra chỗ khác rồi mới đổi tên.
fn keep_boot(root: &Path, kept: &Path) -> std::io::Result<()> {
    if !root.join("bootmgr").is_file() || !root.join("Boot\\BCD").is_file() {
        // Mất điện đúng giữa format và trả lại, rồi vào WinPE bằng đường khác: dùng bản đã cất.
        return if kept.join("Boot\\BCD").is_file() { Ok(()) } else { Err(std::io::Error::other("không thấy bootmgr hoặc BCD trên ổ khởi động")) };
    }
    let new = kept.with_extension("moi");
    if new.exists() { fs::remove_dir_all(&new)?; }
    fs::create_dir_all(&new)?;
    for f in ["bootmgr", "BOOTNXT", "Boot"] { if root.join(f).exists() { copy_plain(&root.join(f), &new.join(f))?; } }
    if kept.exists() { fs::remove_dir_all(kept)?; }
    fs::rename(new, kept)
}

/// Chép nội dung, không chép thuộc tính ẩn/chỉ đọc (file khởi động có đủ cả hai, làm lần chép sau bị từ chối).
fn copy_plain(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        fs::create_dir_all(to)?;
        for e in fs::read_dir(from)? { let e = e?; copy_plain(&e.path(), &to.join(e.file_name()))?; }
        return Ok(());
    }
    let mut f = fs::File::create(to)?;
    std::io::Write::write_all(&mut f, &fs::read(from)?)?;
    f.sync_all()
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.is_dir() { return fs::copy(from, to).map(|_| ()); }
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? { let e = e?; copy_tree(&e.path(), &to.join(e.file_name()))?; }
    Ok(())
}

fn flush(volume: &str, what: &str) -> Step { volume::flush(volume).map_err(|e| format!("ghi {what} xuống đĩa: {e}")) }

/// bcdboot đã đặt Windows mới làm mặc định; gỡ mục WinPE. Mục không còn thì coi như xong.
fn finish_boot(stage: &Stage, job: &Job, volume: &str, root: &str) -> Step {
    if let Some(entry) = &job.pe_boot_entry {
        let bcd = bcd_path(job, root);
        if has_entry(stage, &bcd, entry) {
            exec(stage, "bcdedit.exe", &["/store", &bcd, "/delete", entry])?;
        }
        flush(volume, "phân vùng khởi động")?;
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

/// Nạp driver ổ cứng có trong boot.wim để WinPE thấy được ổ. Chạy trước khi tìm vùng tạm, nên trả kết quả về để ghi nhật ký sau.
pub fn load_storage_drivers() -> Vec<String> {
    let Ok(exe) = std::env::current_exe() else { return Vec::new() };
    let entries = |p: &Path| fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    entries(&exe.with_file_name("driver")).iter().flat_map(|d| entries(d))
        .filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("inf")))
        .map(|inf| {
            let code = command("drvload.exe").arg(&inf).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.code());
            format!("drvload {} ma={code:?}", inf.file_name().unwrap_or_default().to_string_lossy())
        }).collect()
}

/// Lúc này Windows cũ đã bị xoá: một gói driver hỏng không được làm hỏng cả lần cài, chỉ ghi nhật ký.
fn add_drivers(stage: &Stage, set: &str, root: &str, progress: Progress) {
    let result = dism(stage, "driver", "Đang nạp driver", &[&format!("/Image:{root}"), "/Add-Driver", &format!("/Driver:{}", stage.dir.join(set).display()), "/Recurse"], package_ratio, progress);
    stage.log(&match result { Ok(()) => format!("driver-ok {set}"), Err(e) => format!("driver-loi {set}: {e}") });
}

/// DISM in `Installing 3 of 31 - ...` cho từng gói driver.
fn package_ratio(text: &str) -> Option<f32> {
    let mut words = text[text.rfind("Installing ")?..].split_whitespace().skip(1);
    let (n, _, all) = (words.next()?.parse::<f32>().ok()?, words.next()?, words.next()?.parse::<f32>().ok()?);
    (all > 0.0).then(|| n / all)
}

/// Lấy số phần trăm cuối cùng DISM in ra, ví dụ `[==  42.0%  ]`.
fn last_percent(text: &str) -> Option<f32> {
    let head = &text[..text.rfind('%')?];
    head[head.rfind(|c: char| !c.is_ascii_digit() && c != '.').map_or(0, |i| i + 1)..].parse().ok()
}

fn apply(stage: &Stage, image: &Path, index: u32, root: &str, progress: Progress) -> Step {
    dism(stage, "apply", "Đang cài Windows", &["/Apply-Image", &format!("/ImageFile:{}", image.display()), &format!("/Index:{index}"), &format!("/ApplyDir:{root}")],
        |t| last_percent(t).map(|p| p / 100.0), progress)
}

fn dism(stage: &Stage, tag: &str, label: &str, args: &[&str], ratio: fn(&str) -> Option<f32>, progress: Progress) -> Step {
    progress(label, 0.0);
    let mut child = command("dism.exe").arg("/English").args(args).arg(format!("/LogPath:{}", stage.dir.join("dism.log").display()))
        .stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("dism: {e}"))?;
    let mut out = child.stdout.take().ok_or("dism: không đọc được đầu ra")?;
    let (mut buf, mut tail, mut logged) = ([0u8; 512], String::new(), 0);
    while let Ok(n @ 1..) = out.read(&mut buf) {
        tail.push_str(&String::from_utf8_lossy(&buf[..n]));
        if let Some(p) = ratio(&tail) {
            progress(label, p);
            if (p * 10.0) as u32 > logged { logged = (p * 10.0) as u32; stage.log(&format!("{tag} {}%", logged * 10)); }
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
    use super::{last_percent, package_ratio};
    #[test] fn doc_tien_do_driver() {
        assert_eq!(package_ratio("Found 4 driver package(s) to install.\r\nInstalling 1 of 4 - D:\\a.inf: ok\r\nInstalling 2 of 4 - D:"), Some(0.5));
        assert_eq!(package_ratio("Installing 2 o"), None);
    }
    #[test] fn cat_va_tra_file_khoi_dong() {
        use super::{copy_plain, keep_boot};
        use std::fs;
        let d = std::env::temp_dir().join(format!("caiwin-boot-{}", std::process::id()));
        let (root, kept) = (d.join("c"), d.join("khoi-dong"));
        fs::create_dir_all(root.join("Boot\\vi-VN")).unwrap();
        for f in ["bootmgr", "Boot\\BCD", "Boot\\vi-VN\\x.mui"] { fs::write(root.join(f), f).unwrap(); }
        let mut p = fs::metadata(root.join("bootmgr")).unwrap().permissions(); p.set_readonly(true); fs::set_permissions(root.join("bootmgr"), p).unwrap();
        keep_boot(&root, &kept).unwrap();
        keep_boot(&root, &kept).unwrap(); // chạy lại được
        fs::remove_dir_all(&root).unwrap(); fs::create_dir_all(&root).unwrap();
        keep_boot(&root, &kept).unwrap(); // ổ đã format: giữ bản đã cất
        copy_plain(&kept, &root).unwrap();
        assert_eq!(fs::read_to_string(root.join("Boot\\vi-VN\\x.mui")).unwrap(), "Boot\\vi-VN\\x.mui");
        fs::remove_dir_all(&root).unwrap(); fs::remove_dir_all(&kept).unwrap(); fs::create_dir_all(&root).unwrap();
        assert!(keep_boot(&root, &kept).is_err());
        fs::remove_dir_all(&d).unwrap();
    }
    #[test] fn doc_phan_tram_dism() {
        assert_eq!(last_percent("[=   2.0%  ]\r[== 42.5%   "), Some(42.5));
        assert_eq!(last_percent("Deployment Image"), None);
        assert_eq!(last_percent("[100.0%]"), Some(100.0));
    }
}
