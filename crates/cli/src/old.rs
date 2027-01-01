//! Windows cũ không chạy, nhìn từ WinPE: các tài khoản, thư mục thật của từng người và dữ liệu lạ ở gốc ổ.
//! Chỉ đọc, không ghi gì lên ổ của khách.
use crate::backup::{FOLDERS, Home};
use caiwin_core::{disk::{Partition, PartitionId}, hive::Hive};
use caiwin_winsys::{disk, file, volume};
use std::path::{Path, PathBuf};

pub struct Account { pub name: String, pub home: Home }
/// Dữ liệu ngoài các thư mục quen thuộc. Chỉ sao lưu, không tự khôi phục.
pub struct Extra { pub id: String, pub name: String, pub paths: Vec<PathBuf> }

pub struct Windows {
    pub id: String, pub root: PathBuf, pub partition: Partition, pub letter: Option<char>, pub pc: String,
    /// Tài khoản dùng gần đây nhất đứng đầu.
    pub accounts: Vec<Account>, pub extras: Vec<Extra>,
}

/// Thư mục của Windows và của nhà sản xuất máy ở gốc ổ, không phải dữ liệu của khách.
const KNOWN: [&str; 32] = ["Windows", "Program Files", "Program Files (x86)", "Program Files (Arm)", "ProgramData", "Users", "Documents and Settings", "System Volume Information", "Recovery", "PerfLogs", "Boot", "EFI", "Intel", "AMD", "NVIDIA",
    "MSOCache", "Config.Msi", "Windows.old", "Windows10Upgrade", "ESD", "inetpub", "OneDriveTemp", "swsetup", "hp", "Dell", "eSupport", "SWTOOLS", "OEM", "XboxGames", "CaiWin.tmp", "CaiWin-SaoLuu", "caiwin-tam"];
const KNOWN_FILES: [&str; 11] = ["pagefile.sys", "hiberfil.sys", "swapfile.sys", "bootmgr", "BOOTNXT", "BOOTSECT.BAK", "DumpStack.log", "DumpStack.log.tmp", "autoexec.bat", "config.sys", "bootTel.dat"];

fn among(list: &[&str], name: &str) -> bool { name.starts_with('$') || list.iter().any(|k| k.eq_ignore_ascii_case(name)) }

/// Mã dùng làm tên thư mục trong bản sao lưu.
fn code(prefix: &str, name: &str, used: &mut Vec<String>) -> String {
    let base = format!("{prefix}{}", name.trim().replace(['\\', '/', ':', '.', ','], "-"));
    let id = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|c| !used.iter().any(|u| u.eq_ignore_ascii_case(c))).unwrap_or_default();
    used.push(id.clone());
    id
}

/// Phân vùng mà Windows cũ gọi bằng từng ký tự ổ, theo Registry của nó.
fn letters(system: &Hive) -> Vec<(char, Mount)> {
    system.open("MountedDevices").map(|k| k.values()).unwrap_or_default().into_iter().filter_map(|(name, data)| {
        let letter = name.strip_prefix(r"\DosDevices\")?.strip_suffix(':')?.chars().next()?.to_ascii_uppercase();
        Some((letter, Mount::parse(data)?))
    }).collect()
}

#[derive(Debug, PartialEq)]
enum Mount { Gpt(String), Mbr { signature: u32, offset: u64 } }

impl Mount {
    fn parse(data: &[u8]) -> Option<Self> {
        if let Some(g) = data.strip_prefix(b"DMIO:ID:").filter(|g| g.len() == 16) {
            let hex = |r: &[u8]| r.iter().map(|b| format!("{b:02x}")).collect::<String>();
            let back = |r: &[u8]| hex(&r.iter().rev().copied().collect::<Vec<_>>());
            return Some(Self::Gpt(format!("{}-{}-{}-{}-{}", back(&g[..4]), back(&g[4..6]), back(&g[6..8]), hex(&g[8..10]), hex(&g[10..]))));
        }
        if data.len() != 12 { return None; }
        Some(Self::Mbr { signature: u32::from_le_bytes(data[..4].try_into().ok()?), offset: u64::from_le_bytes(data[4..].try_into().ok()?) })
    }
    fn is(&self, p: &Partition) -> bool {
        match (self, &p.reference.id) {
            (Self::Gpt(g), PartitionId::Gpt { partition_guid, .. }) => g.eq_ignore_ascii_case(partition_guid),
            (Self::Mbr { signature, offset }, PartitionId::Mbr { disk_signature }) => signature == disk_signature && *offset == p.reference.offset,
            _ => false,
        }
    }
}

/// Đường dẫn để mở ổ: ký tự ổ nếu có, không thì mã volume.
fn root_of(p: &Partition) -> Option<PathBuf> { let v = volume::find(p)?; Some(volume::letter(&v).unwrap_or(v).into()) }

fn hive(path: &Path) -> Option<Hive> {
    use std::io::Read;
    let mut data = Vec::new();
    file::open(path, false).ok()?.read_to_end(&mut data).ok()?;
    Hive::new(data)
}

/// Các thư mục của một tài khoản. Có thể đã được chuyển sang ổ khác hoặc vào OneDrive.
fn home(dir: PathBuf, place: &dyn Fn(char) -> Option<PathBuf>) -> Home {
    let user = hive(&dir.join("NTUSER.DAT"));
    let key = user.as_ref().and_then(|h| h.open(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders"));
    let (mut folders, mut lost) = (Vec::new(), Vec::new());
    // Mã rỗng: luôn tính là thiếu, dù chọn mục nào.
    if key.is_none() { lost.push(("", format!("Registry của tài khoản ({}) bị hỏng. Thư mục đã chuyển sang ổ khác, nếu có, không được sao lưu", dir.join("NTUSER.DAT").display()))); }
    for (id, name, value) in FOLDERS {
        let usual = dir.join(name);
        let text = key.and_then(|k| k.text(value)).unwrap_or_default();
        let real = match text.to_ascii_lowercase().strip_prefix("%userprofile%") {
            Some(rest) => Some(dir.join(text[text.len() - rest.len()..].trim_start_matches('\\'))),
            None if text.is_empty() => Some(usual.clone()),
            None => text.split_once(":\\").filter(|(l, _)| l.len() == 1).and_then(|(l, rest)| Some(place(l.chars().next()?.to_ascii_uppercase())?.join(rest))),
        };
        match real.filter(|r| file::open(r, true).is_ok()) {
            // Trong Registry ghi chỗ mới nhưng chỗ cũ vẫn có thể còn file: mục "Thư mục khác" sẽ lấy.
            Some(r) => folders.push((id, r)),
            None if file::open(&usual, true).is_ok() => { if !text.is_empty() { lost.push((id, format!("{name} nằm ở {text}, không tìm thấy chỗ đó nên chỉ lấy phần còn ở {}", usual.display()))); } folders.push((id, usual)); }
            None if text.is_empty() => {}
            None => lost.push((id, format!("{name} nằm ở {text}, không tìm thấy chỗ đó"))),
        }
    }
    Home { roaming: dir.join("AppData\\Roaming"), local: dir.join("AppData\\Local"), dir, folders, raw: true, lost }
}

/// Mọi Windows cũ có tài khoản người dùng. skip: ổ đang chạy WinPE.
pub fn find(skip: Option<char>) -> Vec<Windows> {
    file::allow_backup();
    let all = disk::partitions();
    all.iter().filter_map(|p| {
        let root = root_of(p)?;
        let letter = root.to_str().filter(|t| t.len() == 3).and_then(|t| t.chars().next());
        if letter.is_some() && letter == skip { return None; }
        let users = file::list(&root.join("Users")).ok()?;
        let system = hive(&root.join("Windows\\System32\\config\\SYSTEM"));
        let mounts = system.as_ref().map(letters).unwrap_or_default();
        let place = |l: char| match mounts.iter().find(|(m, _)| *m == l) { Some((_, m)) => all.iter().find(|p| m.is(p)).and_then(root_of), None => (l == 'C').then(|| root.clone()) };
        let mut found: Vec<_> = users.into_iter().filter(|u| u.is_dir() && !u.is_link() && !["default", "public", "defaultuser0"].contains(&u.name.to_lowercase().as_str()))
            .filter_map(|u| { let dir = root.join("Users").join(&u.name); let used = file::open(&dir.join("NTUSER.DAT"), true).and_then(|f| f.metadata()).and_then(|m| m.modified()).ok()?; Some((used, u.name, dir)) }).collect();
        if found.is_empty() { return None; }
        found.sort_by(|a, b| b.0.cmp(&a.0));
        let pc = system.as_ref().and_then(|s| {
            let set = s.open("Select")?.number("Current")?;
            s.open(&format!(r"ControlSet{set:03}\Control\ComputerName\ComputerName"))?.text("ComputerName")
        }).unwrap_or_else(|| "MAY-CU".into());
        let accounts = found.into_iter().map(|(_, name, dir)| Account { name, home: home(dir, &place) }).collect();
        Some(Windows { id: format!("{}|{}", p.disk_number, p.reference.offset), extras: extras(&root), root, letter, partition: p.clone(), pc, accounts })
    }).collect()
}

fn extras(root: &Path) -> Vec<Extra> {
    let (mut used, mut out, mut loose) = (Vec::new(), Vec::new(), Vec::new());
    let public = root.join("Users\\Public");
    let shared: Vec<_> = ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music"].iter().map(|n| public.join(n)).filter(|d| file::list(d).is_ok_and(|c| c.iter().any(|c| !c.is_link() && !is_small_stuff(&c.name)))).collect();
    if !shared.is_empty() { out.push(Extra { id: code("o-", "Public", &mut used), name: "Thư mục dùng chung (Public)".into(), paths: shared }); }
    let mut all = file::list(root).unwrap_or_default();
    all.sort_by_key(|c| c.name.to_lowercase());
    for c in all.into_iter().filter(|c| !c.is_link()) {
        let path = root.join(&c.name);
        if c.is_dir() { if !among(&KNOWN, &c.name) && file::list(&path).map_or(true, |l| !l.is_empty()) { out.push(Extra { id: code("o-", &c.name, &mut used), name: path.display().to_string(), paths: vec![path] }); } }
        else if !among(&KNOWN_FILES, &c.name) { loose.push(path); }
    }
    if !loose.is_empty() { out.push(Extra { id: code("o-", "file-le", &mut used), name: format!("{} file lẻ ở {}", loose.len(), root.display()), paths: loose }); }
    out
}

/// Biểu tượng chương trình và file ẩn của Explorer.
fn is_small_stuff(name: &str) -> bool { let n = name.to_lowercase(); n.ends_with(".lnk") || n == "desktop.ini" }

impl Windows {
    pub fn account(&self, name: &str) -> Option<&Account> { self.accounts.iter().find(|a| a.name.eq_ignore_ascii_case(name)) }
    /// Các tài khoản ngoài tài khoản chính, kèm mã trong bản sao lưu.
    pub fn others(&self, main: &str) -> Vec<(String, &Account)> {
        let mut used = Vec::new();
        self.accounts.iter().filter(|a| !a.name.eq_ignore_ascii_case(main)).map(|a| (code("tk-", &a.name, &mut used), a)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn ma_trong_ban_sao_luu_khong_trung_va_hop_le() {
        let mut used = Vec::new();
        assert_eq!([code("o-", "Ke.Toan", &mut used), code("o-", "ke-toan", &mut used), code("o-", "A,B", &mut used)], ["o-Ke-Toan", "o-ke-toan-2", "o-A-B"]);
    }
    #[test] fn doc_ky_tu_o_cua_windows_cu() {
        let mut gpt = b"DMIO:ID:".to_vec(); gpt.extend([0x62, 0x3d, 0xb6, 0x78, 0x14, 0x26, 0x89, 0x48, 0xb9, 0x4e, 0x56, 0x03, 0x0f, 0x27, 0x70, 0x46]);
        assert_eq!(Mount::parse(&gpt), Some(Mount::Gpt("78b63d62-2614-4889-b94e-56030f277046".into())));
        let mbr = [7, 0, 0, 0, 0, 0, 16, 0, 0, 0, 0, 0];
        assert_eq!(Mount::parse(&mbr), Some(Mount::Mbr { signature: 7, offset: 1 << 20 }));
        assert_eq!(Mount::parse(b"_??_USBSTOR#CdRom"), None);
    }
    #[test] fn registry_tai_khoan_hong_thi_phai_bao_thieu() {
        let dir = std::env::temp_dir().join(format!("caiwin-hong-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Documents")).unwrap();
        std::fs::write(dir.join("NTUSER.DAT"), [0; 8192]).unwrap();
        let h = home(dir.clone(), &|_| None);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((h.lost.len(), h.lost[0].0, h.folder("t-documents")), (1, "", Some(&dir.join("Documents"))));
    }
    #[test] fn thu_muc_he_thong_khong_bi_coi_la_du_lieu() {
        assert!(among(&KNOWN, "$Recycle.Bin") && among(&KNOWN, "WINDOWS") && !among(&KNOWN, "KeToan") && among(&KNOWN_FILES, "pagefile.sys"));
    }
}
