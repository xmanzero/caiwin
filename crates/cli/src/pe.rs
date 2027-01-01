//! Cài thẳng khi đang chạy trong WinPE: ổ Windows cũ rảnh, nên không cần vùng tạm và không phải khởi động lại giữa chừng.
//! Phần này lo chọn phân vùng và dọn dẹp; các bước cài nằm ở other.rs.
use crate::{other, prepare::{Opt, partition_of, run}};
use caiwin_core::{disk::{Partition, locate}, job::{Job, STAGE_DIR}};
use caiwin_winsys::{disk::{self, Disk}, machine, volume};
use std::{fs, path::{Path, PathBuf}};

type Step<T = ()> = Result<T, String>;
const MIN: u64 = 32 << 30;
/// Đứng trước mã ổ cứng khi chọn một ổ trắng ở kiểu cài vào một phân vùng.
pub const BLANK: &str = "trang:";

/// Một phân vùng và lý do không được chọn. None: chọn được.
#[derive(Clone)]
pub struct Place {
    pub id: String, pub partition: Partition, pub letter: Option<char>,
    /// None: không đọc được, ví dụ đang khoá BitLocker.
    pub used: Option<u64>,
    /// Windows 10 trở lên nằm trên phân vùng này.
    pub windows: bool,
    pub users: Vec<String>, pub bitlocker: bool, pub locked: Option<String>,
    /// Đang chứa thứ dùng để cài: bấm chọn được để thấy lý do, chưa cài được.
    pub conflict: Option<String>,
}

pub struct Places { pub disk: Disk, pub places: Vec<Place>, pub locked: Option<String>,
    /// Ổ chưa chia phân vùng: mã để chọn dùng cả ổ.
    pub blank: Option<String> }

/// Thư mục Windows cũ, để lấy lại driver. Bản cũ hơn Windows 10 thì bỏ qua: driver của nó không nên nạp vào bản mới.
fn old_windows(volume: &str) -> Option<PathBuf> {
    let w = Path::new(volume).join("Windows");
    (w.join("System32\\ntoskrnl.exe").is_file() && w.join("SystemApps").is_dir() && w.join("System32\\DriverStore\\FileRepository").is_dir()).then_some(w)
}

/// Người dùng nhận ra Windows cũ qua tên các tài khoản.
fn users(volume: &str) -> Vec<String> {
    const SKIP: [&str; 6] = ["public", "default", "defaultuser0", "default user", "all users", "defaultapppool"];
    let mut out: Vec<String> = fs::read_dir(Path::new(volume).join("Users")).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !SKIP.contains(&n.to_lowercase().as_str())).collect();
    out.sort();
    out
}

/// Lý do không cài vào ổ này được, chung cho cả hai kiểu cài trong WinPE.
pub fn disk_problem(d: &Disk) -> Option<&'static str> {
    // Ổ di động thường chứa chính bộ cài và dữ liệu của người dùng.
    if d.external || d.removable { return Some("cắm qua USB. Muốn cài lên ổ này hãy chạy caiwin.net trong Windows"); }
    d.dynamic.then_some("là đĩa động, có thể dính với ổ khác")
}

pub fn places(opt: &Opt) -> Step<Vec<Places>> {
    if !machine::is_winpe() { return Err("chỉ cài vào một phân vùng được khi chạy trong WinPE".into()); }
    let all = disk::partitions();
    let used = other::busy(&all, opt)?;
    Ok(disk::disks().into_iter().map(|d| {
        let locked = disk_problem(&d).map(String::from);
        let mine: Vec<_> = all.iter().filter(|p| p.disk_number == d.number).cloned().collect();
        let blank = (locked.is_none() && d.size >= MIN && other::is_blank(&mine)).then(|| format!("{BLANK}{}", d.id()));
        let places = mine.iter().map(|p| {
            let v = volume::find(p);
            let free = v.as_deref().and_then(|v| volume::free_bytes(v).ok());
            let r = &p.reference;
            let conflict = used.iter().find(|(q, _)| q.reference == *r && q.disk_number == p.disk_number).map(|(_, w)| other::conflict_text(p, w));
            let why = (p.boots && !r.id.is_mbr()).then_some("là phân vùng khởi động").or((r.size < MIN).then_some("nhỏ hơn 32 GB")).or(v.is_none().then_some("WinPE không đọc được phân vùng này"));
            Place {
                id: format!("{}|{}|{}", d.id(), r.offset, r.size), letter: v.as_deref().and_then(volume::letter).and_then(|l| l.chars().next()),
                used: free.map(|f| r.size.saturating_sub(f)), windows: v.as_deref().is_some_and(|v| old_windows(v).is_some()), users: v.as_deref().map(users).unwrap_or_default(),
                bitlocker: disk::is_bitlocker(p).unwrap_or(false), locked: locked.clone().or(why.map(String::from)), partition: p.clone(), conflict,
            }
        }).collect();
        Places { disk: d, places, locked, blank }
    }).collect())
}

/// Phân vùng đã chọn, còn nguyên như lúc người dùng xem và không bị khoá.
pub fn chosen(opt: &Opt) -> Step<(Disk, Place)> {
    let id = opt.get("part").ok_or("thiếu --part")?;
    let mut same: Vec<_> = places(opt)?.into_iter().flat_map(|d| { let disk = d.disk; d.places.into_iter().map(move |p| (disk.clone(), p)) }).filter(|(_, p)| p.id == *id).collect();
    let (Some((d, p)), true) = (same.pop(), same.is_empty()) else { return Err("không thấy phân vùng đã chọn. Hãy chọn lại".into()) };
    match (&p.locked, &p.conflict) {
        (Some(why), _) => Err(format!("phân vùng này {why}")),
        (_, Some(why)) => Err(format!("{why}, cài vào đây thì mất luôn. Hãy chọn phân vùng khác, hoặc chuyển sang USB, ổ khác rồi chọn lại")),
        _ => Ok((d, p)),
    }
}

/// Phân vùng khởi động cho Windows mới: trên cùng ổ, không có thì ở ổ khác trong máy.
pub fn boot_for(target: &Partition) -> Step<Partition> {
    let inside: Vec<u32> = disk::disks().into_iter().filter(|d| disk_problem(d).is_none()).map(|d| d.number).collect();
    pick_boot(&disk::partitions(), target, &inside)
}

fn pick_boot(all: &[Partition], target: &Partition, inside: &[u32]) -> Step<Partition> {
    let mbr = target.reference.id.is_mbr();
    let fits: Vec<_> = all.iter().filter(|p| p.boots && p.reference.id.is_mbr() == mbr && inside.contains(&p.disk_number)).collect();
    let same: Vec<_> = fits.iter().filter(|p| p.disk_number == target.disk_number).copied().collect();
    match if same.is_empty() { &fits } else { &same }[..] {
        [one] => Ok(one.clone()),
        [] => Err(format!("ổ cứng này không có phân vùng {}. Hãy chọn kiểu \"Cài lên cả ổ\"", if mbr { "khởi động (active)" } else { "khởi động EFI" })),
        _ => Err("có nhiều phân vùng khởi động, không rõ máy dùng cái nào. Hãy rút bớt ổ, hoặc chọn kiểu \"Cài lên cả ổ\"".into()),
    }
}

/// Windows cũ trên đĩa này, hoặc chỉ trên một phân vùng.
pub fn windows_on(disk: u32, only: Option<&Partition>) -> Option<PathBuf> {
    disk::partitions().iter().filter(|p| p.disk_number == disk && only.is_none_or(|o| o.reference == p.reference)).filter_map(volume::find).find_map(|v| old_windows(&v))
}

/// Nơi ghi được, đủ chỗ để cất driver trong lúc cài: cạnh chương trình, cạnh bộ cài, rồi mới tới RAM.
/// Không dùng ổ sắp bị xoá.
pub fn work_dir(opt: &Opt, need: u64, wiped: impl Fn(&Partition) -> bool) -> Step<PathBuf> {
    let all = disk::partitions();
    let beside = |p: PathBuf| p.parent().map(Path::to_owned);
    let places = [std::env::current_exe().ok().and_then(beside), opt.get("iso").map(PathBuf::from).and_then(beside), Some(std::env::temp_dir())];
    for p in places.into_iter().flatten() {
        let letter = p.to_string_lossy().chars().next().unwrap_or(' ').to_ascii_uppercase();
        if partition_of(&all, letter).is_ok_and(|q| wiped(&q)) || volume::free_bytes(&p.to_string_lossy()).unwrap_or(0) < need + (64 << 20) { continue; }
        let dir = p.join("caiwin-tam");
        if fs::create_dir_all(&dir).is_ok() && fs::write(dir.join("thu"), b"").is_ok() { return Ok(dir); }
    }
    Err(format!("cần {} MB để cất driver của Windows cũ, mà ổ chứa caiwin.net không ghi được hoặc không đủ chỗ. Hãy chọn không nạp driver", (need >> 20) + 64))
}

/// Lần cài lại hẹn từ Windows cũ mà chưa chạy, hoặc chạy dở. Để nguyên thì máy khởi động lại sẽ xoá luôn Windows vừa cài.
pub fn waiting(disk: u32) -> Vec<PathBuf> {
    let all = disk::partitions();
    volume::all().into_iter().map(|v| PathBuf::from(format!("{v}{STAGE_DIR}"))).filter(|dir| {
        let job = fs::read_to_string(dir.join("job.json")).ok().and_then(|t| Job::parse(&t).ok());
        job.is_some_and(|j| [&j.boot, &j.target].into_iter().any(|p| locate(&all, p).is_ok_and(|p| p.disk_number == disk)))
    }).collect()
}

/// Bỏ các lần cài đó: gỡ mục khởi động và cất kế hoạch. bcd: None khi cả ổ đã bị xoá, mục khởi động không còn.
pub fn retire(stages: &[PathBuf], bcd: Option<&str>) -> Step {
    for dir in stages.iter().filter(|d| d.join("job.json").is_file()) {
        if let Some(bcd) = bcd {
            for id in fs::read_to_string(dir.join("bcd-ids.txt")).unwrap_or_default().split_whitespace() { let _ = run("bcdedit.exe", &["/store", bcd, "/delete", id]); }
            let _ = run("bcdedit.exe", &["/store", bcd, "/deletevalue", "{bootmgr}", "bootsequence"]);
        }
        fs::rename(dir.join("job.json"), dir.join("job-cu.json")).map_err(|e| format!("bỏ lần cài cũ ở {}: {e}", dir.display()))?;
    }
    Ok(())
}

/// Phân vùng đang khoá BitLocker.
pub struct Locked { pub letter: char, pub size: u64, /// Mã nhận dạng để tìm đúng mã khôi phục. Rỗng: không đọc được.
    pub key_id: String }

fn manage_bde(args: &[&str]) -> Option<std::process::Output> { crate::hidden("manage-bde.exe").args(args).output().ok() }
fn open_now(p: &Partition) -> bool { volume::find(p).is_some_and(|v| volume::free_bytes(&v).is_ok()) }

pub fn locked() -> Vec<Locked> {
    disk::partitions().iter().filter(|p| disk::is_bitlocker(p).unwrap_or(false) && !open_now(p)).filter_map(|p| {
        let letter = volume::ensure_letter(&volume::find(p)?).ok()?.chars().next()?;
        let out = manage_bde(&["-protectors", "-get", &format!("{letter}:"), "-Type", "RecoveryPassword"]).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let key_id = out.split('{').nth(1).and_then(|t| t.split_once('}')).map(|t| t.0.to_owned()).unwrap_or_default();
        Some(Locked { letter, size: p.reference.size, key_id })
    }).collect()
}

/// Mở khoá bằng mã khôi phục 48 số. Chỉ có tác dụng tới khi khởi động lại.
pub fn unlock(letter: char, key: &str) -> Step {
    let key = crate::bitlocker::tidy(key)?;
    let out = manage_bde(&["-unlock", &format!("{letter}:"), "-RecoveryPassword", &key]).ok_or("bộ WinPE này không có công cụ mở khoá BitLocker. Hãy dùng bộ WinPE khác")?;
    if out.status.success() { Ok(()) } else { Err(format!("không mở được ổ {letter}:. Mã này không phải của ổ này, hãy so lại mã nhận dạng")) }
}

/// Ổ BitLocker đang mở khoá mà format thì vẫn còn mã hoá, Windows mới sẽ đòi mã khi khởi động. Phải khoá lại trước.
pub fn lock_again(p: &Partition, letter: char) -> Step {
    if !disk::is_bitlocker(p).unwrap_or(false) || !open_now(p) { return Ok(()); }
    let done = manage_bde(&["-lock", &format!("{letter}:"), "-ForceDismount"]).is_some_and(|o| o.status.success());
    if done { Ok(()) } else { Err(format!("ổ {letter}: đang mở khoá BitLocker và không khoá lại được. Hãy khởi động lại vào WinPE rồi cài khi ổ còn khoá, hoặc chọn \"Cài lên cả ổ\"")) }
}

/// WinPE rút gọn có thể thiếu chương trình: phải biết trước khi xoá.
pub fn check_tools() -> Step {
    let system = PathBuf::from(std::env::var_os("SystemRoot").ok_or("thiếu SystemRoot")?).join("System32");
    match ["dism.exe", "diskpart.exe"].into_iter().find(|f| !system.join(f).is_file()) { Some(f) => Err(format!("bộ WinPE này thiếu {f}, không cài Windows được. Hãy dùng bộ WinPE khác")), None => Ok(()) }
}

/// bootsect: WinPE thiếu thì dùng bản nằm trong Windows vừa cài.
pub fn tool(name: &str, windows: &Path) -> String {
    let system = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32").join(name));
    let new = windows.join("System32").join(name);
    if system.is_some_and(|p| p.is_file()) || !new.is_file() { name.to_owned() } else { new.to_string_lossy().into_owned() }
}

/// WinPE không có shutdown.exe.
pub fn reboot() -> bool {
    [("wpeutil.exe", &["reboot"][..]), ("shutdown.exe", &["/r", "/t", "0"])].into_iter().any(|(p, a)| crate::hidden(p).args(a).status().is_ok_and(|s| s.success()))
}

#[cfg(test)]
mod tests {
    use super::pick_boot;
    use caiwin_core::disk::{Partition, PartitionId, PartitionRef};
    fn part(disk: u32, n: u64, boots: bool, mbr: bool) -> Partition {
        let id = if mbr { PartitionId::Mbr { disk_signature: disk } } else { PartitionId::Gpt { disk_guid: disk.to_string(), partition_guid: n.to_string() } };
        Partition { disk_number: disk, boots, reference: PartitionRef { id, offset: n << 30, size: 1 << 30 } }
    }
    #[test] fn chon_phan_vung_khoi_dong() {
        let (efi0, c0, efi1, c1, usb) = (part(0, 1, true, false), part(0, 2, false, false), part(1, 1, true, false), part(1, 2, false, false), part(2, 1, true, false));
        let all = [efi0.clone(), c0.clone(), efi1.clone(), c1.clone(), usb.clone()];
        assert_eq!(pick_boot(&all, &c1, &[0, 1]).unwrap().reference, efi1.reference); // cùng ổ được ưu tiên
        assert_eq!(pick_boot(&[efi0.clone(), c1.clone(), usb.clone()], &c1, &[0, 1]).unwrap().reference, efi0.reference); // nằm ở ổ khác trong máy
        assert!(pick_boot(&[c1.clone(), usb], &c1, &[0, 1]).is_err()); // không bao giờ dùng ổ USB
        assert!(pick_boot(&[efi0, efi1, part(3, 2, false, false)], &part(3, 2, false, false), &[0, 1, 3]).is_err()); // mập mờ thì dừng
        assert!(pick_boot(&[part(0, 1, true, true), c1.clone()], &c1, &[0, 1]).is_err()); // khác kiểu bảng phân vùng
    }
}
