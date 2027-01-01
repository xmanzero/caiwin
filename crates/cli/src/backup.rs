//! Sao lưu và khôi phục: driver theo nhóm, Wi-Fi, thư mục của người dùng, Chrome, Zalo.
//! Bản sao lưu chỉ được coi là đủ khi có manifest.json, và file đó chỉ được ghi sau khi đọc lại, đối chiếu mọi file.
use crate::{drivers, old};
use caiwin_core::{catalog::{Restore, RestoreItem}, inf::Class};
use caiwin_winsys::{file, machine, volume};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs::{self, File}, io::{Read, Write}, os::windows::fs::{MetadataExt, OpenOptionsExt}, path::{Path, PathBuf}, process::Stdio};

type Step<T = ()> = Result<T, String>;
pub type Report<'a> = &'a dyn Fn(&str, f32) -> bool;
const STOPPED: &str = "đã dừng theo yêu cầu";
pub const ROOT: &str = "CaiWin-SaoLuu";
const MANIFEST: &str = "manifest.json";
const LIST: &str = "danh-sach.txt";
const VERSION: u32 = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group { Driver, Folder, App, /// Chỉ có ở Windows cũ: tài khoản khác, thư mục lạ. Không tự khôi phục.
    Extra }

pub struct Source { pub id: String, pub name: String, pub note: String, pub group: Group, pub recommend: bool }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Saved {
    pub id: String, pub name: String, pub files: u64, pub bytes: u64,
    /// Người dùng tự chép từ bản sao lưu, không tự khôi phục.
    #[serde(default)] pub by_hand: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    /// Mã riêng, để Windows mới nhận đúng bản sao lưu dù ký tự ổ đã đổi.
    pub id: String,
    pub pc: String, pub user: String, pub made: String,
    pub items: Vec<Saved>,
    /// File không đọc được lúc sao lưu.
    pub missed: Vec<String>,
    /// File OneDrive chỉ nằm trên đám mây: không chép, vẫn còn trên OneDrive.
    pub cloud: u64,
}

const DRIVERS: [(&str, &str, Class); 6] = [("d-mang", "Driver mạng, Wi-Fi", Class::Net), ("d-hinh", "Driver đồ hoạ", Class::Display), ("d-tieng", "Driver âm thanh", Class::Media),
    ("d-odia", "Driver ổ cứng, IRST/VMD", Class::Storage), ("d-khac", "Driver USB, Bluetooth, khác", Class::Other), ("d-mayin", "Driver máy in", Class::Printer)];
/// Tên giá trị trong "User Shell Folders".
pub(crate) const FOLDERS: [(&str, &str, &str); 6] = [("t-desktop", "Desktop", "Desktop"), ("t-documents", "Documents", "Personal"), ("t-downloads", "Downloads", "{374DE290-123F-4565-9164-39C4925E467B}"),
    ("t-pictures", "Pictures", "My Pictures"), ("t-videos", "Videos", "My Video"), ("t-music", "Music", "My Music")];
/// Mật khẩu và phiên đăng nhập của Chrome bị mã hoá theo Windows cũ nên không chép.
const CHROME: [&str; 6] = ["Bookmarks", "History", "Favicons", "Top Sites", "Shortcuts", "Custom Dictionary.txt"];
/// Bộ nhớ đệm của Zalo, tự tạo lại được.
const ZALO_SKIP: [&str; 13] = ["Cache", "Code Cache", "GPUCache", "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache", "Crashpad", "blob_storage", "sentry", "Shared Dictionary", "tf-models", "lockfile", "log.log"];

pub fn is_driver(id: &str) -> bool { DRIVERS.iter().any(|d| d.0 == id) }
fn env(name: &str) -> PathBuf { PathBuf::from(std::env::var_os(name).unwrap_or_default()) }

/// Nơi chứa dữ liệu của một tài khoản.
pub struct Home {
    pub dir: PathBuf, pub folders: Vec<(&'static str, PathBuf)>, pub roaming: PathBuf, pub local: PathBuf,
    /// Của Windows không chạy: đọc bằng file.rs.
    pub raw: bool,
    /// Thư mục đã chuyển đi nơi khác mà không tìm thấy.
    pub lost: Vec<(&'static str, String)>,
}

impl Home {
    /// Tài khoản đang đăng nhập.
    pub fn live() -> Self {
        let dir = env("USERPROFILE");
        Self { folders: FOLDERS.iter().map(|f| (f.0, machine::user_folder(f.2).map_or_else(|| dir.join(f.1), PathBuf::from))).collect(), dir, roaming: env("APPDATA"), local: env("LOCALAPPDATA"), raw: false, lost: Vec::new() }
    }
    pub fn folder(&self, id: &str) -> Option<&PathBuf> { self.folders.iter().find(|f| f.0 == id).map(|f| &f.1) }
    fn chrome(&self) -> PathBuf { self.local.join("Google\\Chrome\\User Data") }
    fn zalo(&self) -> PathBuf { self.roaming.join("ZaloData") }
    fn profiles(&self) -> Vec<String> {
        let mut all: Vec<_> = fs::read_dir(self.chrome()).into_iter().flatten().flatten().filter(|e| e.path().join("Preferences").is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n == "Default" || n.starts_with("Profile ")).collect();
        all.sort();
        all
    }
    fn collect(&self, id: &str) -> Found {
        let mut f = Found { raw: self.raw, ..Found::default() };
        match id {
            "zalo" => f.walk(&self.zalo(), Path::new(""), &|p| p.parent() == Some(&self.zalo()) && p.file_name().is_some_and(|n| ZALO_SKIP.iter().any(|s| n.eq_ignore_ascii_case(s)))),
            "chrome" => for p in self.profiles() { for name in CHROME {
                let from = self.chrome().join(&p).join(name);
                if let Ok(m) = fs::metadata(&from) { f.files.push(Entry { from, rel: Path::new(&p).join(name), bytes: m.len(), raw: false }); }
            } },
            REST => f.walk(&self.dir, Path::new(""), &|p| self.folders.iter().any(|f| f.1 == p) || p.parent() == Some(&self.dir) && p.file_name().is_some_and(|n| {
                let n = n.to_string_lossy().to_lowercase();
                n.starts_with("ntuser") || ["appdata", "links", "searches", "favorites", "microsoftedgebackups", "intelgraphicsprofiles"].contains(&n.as_str())
            })),
            _ => if let Some(d) = self.folder(id) { f.walk(d, Path::new(""), &|_| false); }
        }
        f
    }
    /// Mọi thứ của tài khoản này, mỗi loại một thư mục con.
    fn everything(&self) -> Found {
        let mut all = Found::default();
        for (id, name) in FOLDERS.iter().map(|f| (f.0, f.1)).chain([("zalo", "Zalo"), ("chrome", "Chrome"), (REST, "Khac")]) {
            if id == "zalo" && !self.zalo().is_dir() { continue; }
            let mut f = self.collect(id);
            for e in &mut f.files { e.rel = Path::new(name).join(&e.rel); }
            all.files.append(&mut f.files); all.missed.append(&mut f.missed); all.cloud += f.cloud;
        }
        all.missed.extend(self.lost.iter().map(|l| l.1.clone()));
        all
    }
}

/// Lấy dữ liệu từ đâu.
pub enum Origin { Live(Home), /// Windows không chạy, và tên tài khoản chính sẽ được khôi phục vào Windows mới.
    Old { windows: Box<old::Windows>, main: String } }

impl Origin {
    pub fn live() -> Self { Self::Live(Home::live()) }
    fn home(&self) -> Step<&Home> { match self { Self::Live(h) => Ok(h), Self::Old { windows, main } => windows.account(main).map(|a| &a.home).ok_or(format!("Windows cũ không có tài khoản {main}")) } }
    fn is_old(&self) -> bool { matches!(self, Self::Old { .. }) }
    fn collect(&self, id: &str) -> Step<Found> {
        if let Self::Old { windows, main } = self {
            if let Some((_, a)) = windows.others(main).into_iter().find(|o| o.0 == id) { return Ok(a.home.everything()); }
            if let Some(x) = windows.extras.iter().find(|x| x.id == id) {
                let mut f = Found { raw: true, ..Found::default() };
                for p in &x.paths {
                    let name = PathBuf::from(p.file_name().unwrap_or_default());
                    if p.is_file() { match fs::metadata(file::exact(p)) { Ok(m) => f.files.push(Entry { from: p.clone(), rel: name, bytes: m.len(), raw: false }), Err(e) => f.missed.push(format!("{}: {e}", p.display())) } }
                    else { f.walk(p, if x.paths.len() == 1 && x.id != "o-Public" { Path::new("") } else { &name }, &|_| false); }
                }
                return Ok(f);
            }
        }
        Ok(self.home()?.collect(id))
    }
    fn driver_sizes(&self) -> Step<Vec<(Class, u64)>> { match self { Self::Live(_) => drivers::sizes(), Self::Old { windows, .. } => drivers::packages(&windows.root.join("Windows")).map(|v| v.into_iter().map(|(_, c, n)| (c, n)).collect()) } }
}

/// Dữ liệu lấy được trên máy này: của người đang đăng nhập, hoặc trong WinPE là của Windows cũ.
/// windows, user: chọn khi có nhiều. Trống thì lấy Windows đầu tiên, tài khoản dùng gần đây nhất.
pub fn origin(windows: Option<&str>, user: Option<&str>) -> Step<Origin> {
    if !machine::is_winpe() { return Ok(Origin::live()); }
    let skip = std::env::var("SystemDrive").ok().and_then(|d| d.chars().next());
    let w = old::find(skip).into_iter().find(|w| windows.is_none_or(|id| w.id == id)).ok_or("không thấy Windows cũ nào có tài khoản người dùng. Ổ đang khoá BitLocker thì phải mở khoá trước")?;
    let main = match user { None => w.accounts[0].name.clone(), Some(u) => w.account(u).ok_or(format!("Windows cũ không có tài khoản {u}"))?.name.clone() };
    Ok(Origin::Old { windows: Box::new(w), main })
}

/// Mọi thứ khác trong thư mục của tài khoản: OneDrive, Saved Games, thư mục tự tạo.
const REST: &str = "t-khac";

fn has_wifi() -> bool {
    let sub = |p: &Path| fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    sub(&env("ProgramData").join("Microsoft\\Wlansvc\\Profiles\\Interfaces")).iter().any(|i| !sub(i).is_empty())
}

/// Những gì có trên máy. target: ổ sẽ bị xoá, chỉ dữ liệu nằm trên đó mới được chọn sẵn. Với Windows cũ thì là chính ổ chứa nó.
pub fn sources(from: &Origin, target: char) -> Vec<Source> {
    let one = |id: &str, name: &str, note: String, group, recommend| Source { id: id.into(), name: name.into(), note, group, recommend };
    let mut out: Vec<_> = DRIVERS.iter().map(|d| one(d.0, d.1, String::new(), Group::Driver, false)).collect();
    let Ok(home) = from.home() else { return Vec::new() };
    if !from.is_old() && has_wifi() { out.push(one("wifi", "Mạng Wi-Fi đã lưu", "Kèm mật khẩu Wi-Fi dạng chữ thường".into(), Group::Driver, true)); }
    for (id, name, _) in FOLDERS {
        let Some(dir) = home.folder(id).filter(|d| home.raw || d.is_dir()) else { continue };
        let inside = match from { Origin::Live(_) => crate::prepare::on_drive(dir, target), Origin::Old { windows, .. } => dir.starts_with(&windows.root) };
        let note = if inside { String::new() } else if home.raw { format!("Nằm ở {}, ngoài ổ Windows cũ", dir.display()) } else { format!("Nằm ở {}, không bị xoá", dir.display()) };
        out.push(one(id, name, note, Group::Folder, inside));
    }
    if home.raw { out.push(one(REST, "Thư mục khác của tài khoản", "OneDrive, Saved Games, thư mục tự tạo. Cài xong tự chép lại bằng tay".into(), Group::Folder, true)); }
    if home.zalo().is_dir() { out.push(one("zalo", "Zalo PC", "Tin nhắn, ảnh, file đã nhận. Cài xong phải đăng nhập lại đúng tài khoản cũ".into(), Group::App, true)); }
    if !home.profiles().is_empty() { out.push(one("chrome", "Google Chrome", format!("Dấu trang, lịch sử của {} hồ sơ. Mật khẩu không mang theo được, hãy bật đồng bộ Google", home.profiles().len()), Group::App, true)); }
    if let Origin::Old { windows, main } = from {
        out.extend(windows.others(main).into_iter().map(|(id, a)| Source { id, name: format!("Tài khoản {}", a.name), note: "Mọi thư mục, Zalo, Chrome của người này".into(), group: Group::Extra, recommend: false }));
        out.extend(windows.extras.iter().map(|x| one(&x.id, &x.name, String::new(), Group::Extra, false)));
    }
    out
}

/// raw: file OneDrive của Windows không chạy.
struct Entry { from: PathBuf, rel: PathBuf, bytes: u64, raw: bool }
#[derive(Default)] struct Found { files: Vec<Entry>, missed: Vec<String>, cloud: u64, raw: bool }

fn is_noise(name: &str) -> bool { name.eq_ignore_ascii_case("desktop.ini") || name.eq_ignore_ascii_case("thumbs.db") }
/// FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | OFFLINE: file OneDrive chưa tải về máy.
const NOT_HERE: u32 = 0x0040_1000;

impl Found {
    /// Không đi theo liên kết (My Music, My Pictures cũ... trỏ vòng lại chính nó).
    fn walk(&mut self, dir: &Path, rel: &Path, skip: &dyn Fn(&Path) -> bool) {
        if self.raw { return self.walk_raw(dir, rel, skip); }
        let entries = match fs::read_dir(dir) { Ok(e) => e, Err(e) => { self.missed.push(format!("{}: {e}", dir.display())); return; } };
        for e in entries {
            let Ok(e) = e else { continue };
            let name = e.file_name();
            if is_noise(&name.to_string_lossy()) || skip(&e.path()) { continue; }
            let (Ok(kind), Ok(meta)) = (e.file_type(), e.metadata()) else { self.missed.push(e.path().display().to_string()); continue };
            if kind.is_symlink() { continue; }
            if kind.is_dir() { self.walk(&e.path(), &rel.join(&name), skip); continue; }
            if meta.file_attributes() & NOT_HERE != 0 { self.cloud += 1; continue; }
            self.files.push(Entry { from: e.path(), rel: rel.join(&name), bytes: meta.len(), raw: false });
        }
    }
    fn walk_raw(&mut self, dir: &Path, rel: &Path, skip: &dyn Fn(&Path) -> bool) {
        let entries = match file::list(dir) { Ok(e) => e, Err(e) => { self.missed.push(format!("{}: {e}", dir.display())); return; } };
        for c in entries {
            let path = dir.join(&c.name);
            if c.is_link() || is_noise(&c.name) || skip(&path) { continue; }
            if c.is_dir() { self.walk_raw(&path, &rel.join(&c.name), skip); continue; }
            if c.attributes & NOT_HERE != 0 { self.cloud += 1; continue; }
            // Không có bộ lọc đám mây thì file chưa tải về đọc ra toàn số 0 mà không báo lỗi.
            if c.is_cloud() { match file::is_whole(&path, c.bytes) { Ok(true) => {} Ok(false) => { self.cloud += 1; continue; } Err(e) => { self.missed.push(format!("{}: {e}", path.display())); continue; } } }
            self.files.push(Entry { rel: rel.join(&c.name), bytes: c.bytes, raw: c.is_cloud(), from: path });
        }
    }
    fn bytes(&self) -> u64 { self.files.iter().map(|f| f.bytes).sum() }
}

/// Dung lượng từng mục, theo mã.
pub fn sizes(from: &Origin, ids: &[&str]) -> HashMap<String, u64> {
    let groups = if ids.iter().any(|i| is_driver(i)) { from.driver_sizes().unwrap_or_default() } else { Vec::new() };
    ids.iter().map(|&id| {
        let bytes = match DRIVERS.iter().find(|d| d.0 == id) { Some(d) => groups.iter().filter(|g| g.0 == d.2).map(|g| g.1).sum(), None if id == "wifi" => 0, None => from.collect(id).map_or(0, |f| f.bytes()) };
        (id.to_owned(), bytes)
    }).collect()
}

fn is_running(exe: &str) -> bool {
    crate::hidden("tasklist.exe").args(["/nh", "/fo", "csv", "/fi", &format!("imagename eq {exe}")]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&exe.to_lowercase()))
}
/// Chương trình đang mở thì dữ liệu chép ra có thể hỏng.
fn must_close(id: &str) -> Step {
    let (exe, name) = match id { "zalo" => ("Zalo.exe", "Zalo"), "chrome" => ("chrome.exe", "Chrome"), _ => return Ok(()) };
    if is_running(exe) { Err(format!("{name} đang mở. Hãy thoát hẳn {name} (cả biểu tượng cạnh đồng hồ) rồi làm lại")) } else { Ok(()) }
}

fn hex(h: Sha256) -> String { h.finalize().iter().map(|b| format!("{b:02x}")).collect() }

/// Chép qua file tạm rồi mới đổi tên: mất điện không để lại file dở dang mang tên thật. Trả về SHA-256.
fn copy_file(from: &Path, raw: bool, to: &Path, tick: &mut dyn FnMut(u64) -> bool) -> Step<String> {
    let err = |e: std::io::Error| format!("{}: {e}", from.display());
    let to = &file::exact(to);
    let mut input = file::open(from, raw).map_err(err)?;
    let meta = input.metadata().map_err(err)?;
    fs::create_dir_all(to.parent().unwrap_or(to)).map_err(|e| format!("ghi {}: {e}", to.display()))?;
    let mut temp = to.as_os_str().to_owned();
    temp.push(".caiwin-tam");
    let temp = PathBuf::from(temp);
    let mut work = || -> Step<String> {
        let mut out = File::create(&temp).map_err(|e| format!("ghi {}: {e}", temp.display()))?;
        let (mut hash, mut buf) = (Sha256::new(), vec![0u8; 1 << 20]);
        loop {
            let n = input.read(&mut buf).map_err(err)?;
            if n == 0 { break; }
            hash.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(|e| format!("ghi {}: {e}", to.display()))?;
            if !tick(n as u64) { return Err(STOPPED.into()); }
        }
        let mut times = fs::FileTimes::new();
        if let Ok(t) = meta.modified() { times = times.set_modified(t); }
        let _ = out.set_times(times);
        Ok(hex(hash))
    };
    let result = work().and_then(|h| fs::rename(&temp, to).map(|_| h).map_err(|e| format!("ghi {}: {e}", to.display())));
    if result.is_err() { let _ = fs::remove_file(&temp); }
    result
}

/// Đọc thẳng từ đĩa, bỏ qua bộ nhớ đệm: không thì chỉ đọc lại đúng thứ vừa ghi trong RAM.
fn disk_hash(p: &Path, tick: &mut dyn FnMut(u64) -> bool) -> Step<String> {
    const NO_BUFFERING: u32 = 0x2000_0000;
    const SIZE: usize = 4 << 20;
    let err = |e: std::io::Error| format!("đọc lại {}: {e}", p.display());
    let mut f = fs::OpenOptions::new().read(true).custom_flags(NO_BUFFERING).open(file::exact(p)).map_err(err)?;
    // Windows đòi vùng nhớ canh theo sector.
    let mut buf = vec![0u8; SIZE + 4096];
    let start = buf.as_ptr().align_offset(4096);
    let mut hash = Sha256::new();
    loop {
        let n = f.read(&mut buf[start..start + SIZE]).map_err(err)?;
        if n == 0 { return Ok(hex(hash)); }
        hash.update(&buf[start..start + n]);
        if !tick(n as u64) { return Err(STOPPED.into()); }
        if n < SIZE { return Ok(hex(hash)); }
    }
}

/// dest: thư mục hoặc ổ do người dùng chọn. Trả về thư mục của bản sao lưu.
pub fn backup(from: &Origin, dest: &Path, ids: &[&str], report: Report) -> Step<(PathBuf, Manifest)> {
    let home = from.home()?;
    let all = sources(from, 'C');
    let picked: Vec<_> = all.iter().filter(|s| ids.contains(&s.id.as_str())).collect();
    if let Some(id) = ids.iter().find(|id| !all.iter().any(|s| s.id == **id)) { return Err(format!("máy này không có mục \"{id}\"")); }
    if picked.is_empty() { return Err("chưa chọn gì để sao lưu".into()); }
    if !dest.is_dir() { return Err(format!("không thấy nơi lưu {}", dest.display())); }
    for s in &picked {
        if !from.is_old() { must_close(&s.id)?; }
        if home.folder(&s.id).is_some_and(|f| dest.starts_with(f)) { return Err(format!("nơi lưu không được nằm trong thư mục {}", s.name)); }
    }
    if let Origin::Old { windows, .. } = from { if dest.starts_with(&windows.root) { return Err("nơi lưu nằm ngay trên ổ chứa Windows cũ. Hãy chọn ổ khác hoặc USB".into()); } }
    if !report("Đang xem dung lượng", 0.0) { return Err(STOPPED.into()); }
    let found: Vec<_> = picked.iter().filter(|s| s.group != Group::Driver).map(|s| from.collect(&s.id).map(|f| (*s, f))).collect::<Step<_>>()?;
    let classes: Vec<_> = DRIVERS.iter().filter(|d| ids.contains(&d.0)).collect();
    let driver_bytes: u64 = if classes.is_empty() { 0 } else { from.driver_sizes()?.iter().filter(|g| classes.iter().any(|c| c.2 == g.0)).map(|g| g.1).sum() };
    let file_bytes: u64 = found.iter().map(|f| f.1.bytes()).sum();
    let need = (file_bytes + driver_bytes) / 100 * 102 + (64 << 20);
    let free = volume::free_bytes(&dest.to_string_lossy()).map_err(|e| format!("đọc {}: {e}", dest.display()))?;
    if free < need { return Err(format!("nơi lưu cần {} MB, chỉ trống {} MB", need >> 20, free >> 20)); }

    // FAT32 không chứa được file từ 4 GB.
    if volume::file_system(&root_of(dest)).is_ok_and(|f| f.0 == "FAT32") { if let Some(e) = found.iter().flat_map(|f| &f.1.files).find(|e| e.bytes >= u64::from(u32::MAX)) { return Err(format!("nơi lưu là ổ FAT32, không chứa được file lớn hơn 4 GB như {}. Hãy dùng ổ NTFS hoặc exFAT", e.from.display())); } }

    let pc = match from { Origin::Live(_) => machine::computer_name(), Origin::Old { windows, .. } => windows.pc.clone() };
    let user = match from { Origin::Live(_) => std::env::var("USERNAME").unwrap_or_default(), Origin::Old { main, .. } => main.clone() };
    let made = machine::local_time();
    let dir = dest.join(ROOT).join(format!("{pc}_{made}"));
    if dir.exists() { return Err(format!("{} đã có, hãy thử lại", dir.display())); }
    fs::create_dir_all(&dir).map_err(|e| format!("tạo {}: {e}", dir.display()))?;
    let work = || -> Step<Manifest> {
        let mut m = Manifest { version: VERSION, id: format!("{pc}-{made}-{}", std::process::id()), pc: pc.clone(), user: user.clone(), made: made.clone(), items: vec![], missed: home.lost.iter().filter(|l| ids.contains(&l.0) || home.folder(l.0).is_none()).map(|l| l.1.clone()).collect(), cloud: 0 };
        let mut list: Vec<(String, u64, PathBuf)> = Vec::new();
        let name_of = |id: &str| all.iter().find(|s| s.id == id).map_or("", |s| &s.name).to_owned();
        if !classes.is_empty() {
            if !report("Đang sao lưu driver", 0.0) { return Err(STOPPED.into()); }
            if let Origin::Old { windows, .. } = from {
                for (package, class, _) in drivers::packages(&windows.root.join("Windows"))? {
                    let Some(c) = classes.iter().find(|c| c.2 == class) else { continue };
                    if !report("Đang sao lưu driver", 0.0) { return Err(STOPPED.into()); }
                    drivers::copy_extra(&package, &dir.join(c.0).join(package.file_name().unwrap_or_default()))?;
                }
            } else {
                let tmp = dir.join("driver-tam");
                for (package, class) in drivers::export(&tmp)? {
                    let Some(c) = classes.iter().find(|c| c.2 == class) else { continue };
                    let to = dir.join(c.0).join(package.file_name().unwrap_or_default());
                    fs::create_dir_all(dir.join(c.0)).and_then(|_| fs::rename(&package, &to)).map_err(|e| format!("chép driver: {e}"))?;
                }
                drivers::clean(&tmp)?;
            }
        }
        if ids.contains(&"wifi") {
            let to = dir.join("wifi");
            fs::create_dir_all(&to).map_err(|e| e.to_string())?;
            let ok = crate::hidden("netsh.exe").args(["wlan", "export", "profile", "key=clear"]).arg(format!("folder={}", to.display())).stdout(Stdio::null()).status().is_ok_and(|s| s.success());
            if !ok { m.missed.push("Mạng Wi-Fi: Windows không cho xuất".into()); }
        }
        for id in classes.iter().map(|c| c.0).chain(ids.contains(&"wifi").then_some("wifi")) {
            let base = dir.join(id);
            let files = if base.is_dir() { drivers::files(&base)? } else { vec![] };
            let mut bytes = 0;
            for f in &files { let n = fs::metadata(f).map_or(0, |x| x.len()); bytes += n; list.push((disk_hash(f, &mut |_| report("Đang sao lưu driver", 0.0))?, n, f.strip_prefix(&dir).map_err(|e| e.to_string())?.to_owned())); }
            m.items.push(Saved { id: id.into(), name: name_of(id), files: files.len() as u64, bytes, by_hand: false });
        }
        let checked = list.len();
        let mut done = 0u64;
        for (s, f) in &found {
            let label = format!("Đang chép {}", s.name);
            let mut saved = Saved { id: s.id.clone(), name: s.name.clone(), files: 0, bytes: 0, by_hand: s.group == Group::Extra || s.id == REST };
            m.cloud += f.cloud;
            m.missed.extend(f.missed.iter().cloned());
            for e in &f.files {
                let rel = Path::new(&s.id).join(&e.rel);
                match copy_file(&e.from, e.raw, &dir.join(&rel), &mut |n| { done += n; report(&label, done as f32 / file_bytes.max(1) as f32) }) {
                    Ok(h) => { let n = fs::metadata(file::exact(&dir.join(&rel))).map_or(e.bytes, |x| x.len()); saved.files += 1; saved.bytes += n; list.push((h, n, rel)); }
                    Err(e) if e == STOPPED => return Err(e),
                    // Hết chỗ hoặc rút USB: mọi file sau cũng hỏng, dừng luôn.
                    Err(e) if e.starts_with("ghi ") => return Err(e),
                    Err(e) => m.missed.push(e),
                }
            }
            if s.id == "chrome" { fs::write(dir.join("chrome-ho-so.json"), profile_names(home).to_string()).map_err(|e| e.to_string())?; }
            m.items.push(saved);
        }
        done = 0;
        for (want, _, rel) in &list[checked..] {
            let got = disk_hash(&dir.join(rel), &mut |n| { done += n; report("Đang đọc lại để kiểm tra", done as f32 / file_bytes.max(1) as f32) })?;
            if got != *want { return Err(format!("file {} chép sang bị sai. Ổ lưu có thể đang hỏng, hãy dùng ổ khác", rel.display())); }
        }
        let text: String = list.iter().map(|(h, n, p)| format!("{h}\t{n}\t{}\n", p.display())).collect();
        sync(&dir.join(LIST), text.as_bytes())?;
        sync(&dir.join(MANIFEST), &serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())?)?;
        Ok(m)
    };
    match work() {
        Ok(m) => Ok((dir, m)),
        // Bản dở dang do chính lần chạy này tạo ra.
        Err(e) => {
            let _ = fs::remove_dir_all(&dir); let _ = fs::remove_dir(dest.join(ROOT));
            let root = root_of(dest);
            Err(if Path::new(&root).is_dir() { e } else { format!("ổ lưu {root} bị rút hoặc mất kết nối. Dữ liệu cũ vẫn còn nguyên. Hãy cắm lại ổ rồi làm lại từ đầu") })
        }
    }
}

/// Gốc ổ chứa đường dẫn này, dạng `E:\`.
fn root_of(p: &Path) -> String { let t = p.to_string_lossy(); let t = t.trim_start_matches(r"\\?\"); t.get(..3).unwrap_or(t).to_owned() }

/// Lỗi của chính ổ cứng cũ (sector hỏng, mất kết nối), không phải do file đang mở hay phân quyền.
pub fn disk_failing(m: &Manifest) -> bool { m.missed.iter().any(|e| [23, 27, 483, 1117, 1392, 1393].iter().any(|n| e.ends_with(&format!("(os error {n})")))) }

fn sync(p: &Path, data: &[u8]) -> Step { File::create(p).and_then(|mut f| { f.write_all(data)?; f.sync_all() }).map_err(|e| format!("ghi {}: {e}", p.display())) }

/// Tên hiển thị của từng hồ sơ Chrome. Không lấy email hay phiên đăng nhập.
fn profile_names(home: &Home) -> serde_json::Value {
    let state: serde_json::Value = fs::read(home.chrome().join("Local State")).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    let names = home.profiles().into_iter().map(|p| { let n = state["profile"]["info_cache"][&p]["name"].as_str().unwrap_or(&p).to_owned(); (p, serde_json::json!({ "name": n })) }).collect::<serde_json::Map<_, _>>();
    serde_json::json!({ "profile": { "info_cache": names } })
}

pub fn open(dir: &Path) -> Step<Manifest> {
    let text = fs::read_to_string(dir.join(MANIFEST)).map_err(|_| format!("{} không phải bản sao lưu hoàn chỉnh của caiwin.net", dir.display()))?;
    let m: Manifest = serde_json::from_str(&text).map_err(|e| format!("{MANIFEST} hỏng: {e}"))?;
    if m.version != VERSION { return Err(format!("bản sao lưu phiên bản {} không hỗ trợ", m.version)); }
    if m.items.iter().any(|i| i.id.contains(['\\', '/', ':', '.'])) { return Err(format!("{MANIFEST} không hợp lệ")); }
    Ok(m)
}

/// Để Windows mới tự tìm lại bản sao lưu.
pub fn reference(dir: &Path, drivers: bool) -> Step<Restore> {
    let m = open(dir)?;
    let text = dir.to_string_lossy();
    let path = text.trim_start_matches(r"\\?\");
    let rel = path.split_once(":\\").map(|p| p.1.to_owned()).ok_or("bản sao lưu phải nằm trên một ổ có ký tự")?;
    Ok(Restore { path: rel, id: m.id, items: m.items.into_iter().filter(|i| i.files > 0 && !i.by_hand && (drivers || !is_driver(&i.id))).map(|i| RestoreItem { id: i.id, name: i.name }).collect() })
}

/// Ký tự ổ có thể đã đổi: tìm theo mã. USB nhận chậm, hoặc vừa phải rút ra để máy không vào lại WinPE, nên chờ tới 3 phút.
pub fn locate(r: &Restore) -> Step<PathBuf> {
    for _ in 0..90 {
        for v in volume::all() {
            let Some(l) = volume::letter(&v) else { continue };
            let dir = PathBuf::from(l).join(&r.path);
            if open(&dir).is_ok_and(|m| m.id == r.id) { return Ok(dir); }
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    Err("không thấy ổ chứa bản sao lưu. Cắm lại ổ, mở caiwin.net và chọn Khôi phục từ bản có sẵn".into())
}

/// Khôi phục một mục. Không bao giờ ghi đè file đang có.
pub fn restore(dir: &Path, id: &str, report: Report) -> Step<String> {
    let m = open(dir)?;
    let item = m.items.iter().find(|i| i.id == id).ok_or(format!("bản sao lưu không có mục {id}"))?;
    let from = dir.join(id);
    if item.by_hand { return Err(format!("mục này không tự khôi phục. Hãy tự chép từ {}", from.display())); }
    let label = format!("Đang khôi phục {}", item.name);
    if is_driver(id) {
        report(&label, 0.0);
        let code = crate::hidden("pnputil.exe").arg("/add-driver").arg(from.join("*.inf")).args(["/subdirs", "/install"]).stdout(Stdio::null()).status().map_err(|e| format!("pnputil: {e}"))?.code().unwrap_or(-1);
        // 259: driver đang dùng đã là bản này hoặc mới hơn. 3010: cần khởi động lại.
        return if matches!(code, 0 | 259 | 3010) { Ok(String::new()) } else { Err(format!("pnputil lỗi {code}")) };
    }
    if id == "wifi" {
        let mut bad = 0;
        for f in drivers::files(&from)? {
            let ok = crate::hidden("netsh.exe").args(["wlan", "add", "profile", "user=all"]).arg(format!("filename={}", f.display())).stdout(Stdio::null()).status().is_ok_and(|s| s.success());
            if !ok { bad += 1; }
        }
        return if bad == 0 { Ok(String::new()) } else { Err(format!("{bad} mạng Wi-Fi không nạp được. Máy cần có card Wi-Fi và driver")) };
    }
    must_close(id)?;
    let home = Home::live();
    let to = match id { "zalo" => home.zalo(), "chrome" => home.chrome(), _ => home.folder(id).ok_or("không biết thư mục đích")?.clone() };
    // Trộn hai cơ sở dữ liệu với nhau sẽ hỏng cả hai. Lần trước bị ngắt giữa chừng thì được làm tiếp.
    let mark = to.join("caiwin-dang-khoi-phuc.txt");
    if matches!(id, "zalo" | "chrome") {
        if to.is_dir() && !mark.is_file() && fs::read_dir(&to).is_ok_and(|mut d| d.next().is_some()) { return Err(format!("{} trên máy này đã có dữ liệu, không ghi đè", item.name)); }
        fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        sync(&mark, m.id.as_bytes())?;
    }
    let list = fs::read_to_string(dir.join(LIST)).map_err(|e| format!("đọc {LIST}: {e}"))?;
    let (mut done, mut bad, mut kept) = (0u64, Vec::new(), 0);
    for line in list.lines() {
        let mut f = line.splitn(3, '\t');
        let (Some(want), Some(size), Some(rel)) = (f.next(), f.next(), f.next()) else { continue };
        let Ok(rel) = Path::new(rel).strip_prefix(id) else { continue };
        if rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) { return Err(format!("{LIST} không hợp lệ")); }
        let (source, mut dest) = (from.join(rel), file::exact(&to.join(rel)));
        if dest.exists() {
            if fs::metadata(&dest).is_ok_and(|m| m.len().to_string() == size) && crate::prepare::hash(&dest).is_ok_and(|h| h == want) { continue; }
            dest = beside(&dest);
            kept += 1;
        }
        match copy_file(&source, false, &dest, &mut |n| { done += n; report(&label, done as f32 / item.bytes.max(1) as f32) }) {
            Ok(h) if h == want => {}
            Ok(_) => { let _ = fs::remove_file(&dest); bad.push(rel.display().to_string()); }
            Err(e) if e == STOPPED => return Err(e),
            Err(_) => bad.push(rel.display().to_string()),
        }
    }
    if id == "chrome" { fs::copy(dir.join("chrome-ho-so.json"), to.join("Local State")).map_err(|e| format!("ghi hồ sơ Chrome: {e}"))?; }
    let _ = fs::remove_file(&mark);
    if !bad.is_empty() { return Err(format!("{} file không khôi phục được, ví dụ {}", bad.len(), bad[0])); }
    Ok(if kept > 0 { format!("{kept} file trùng tên, bản cũ thêm chữ \"(sao lưu)\"") } else { String::new() })
}

/// "bao cao.docx" → "bao cao (sao lưu).docx", thêm số nếu vẫn trùng.
fn beside(p: &Path) -> PathBuf {
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..).map(|n| p.with_file_name(if n == 1 { format!("{stem} (sao lưu){ext}") } else { format!("{stem} (sao lưu {n}){ext}") })).find(|p| !p.exists()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn temp(name: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("caiwin-thu-{name}-{}", std::process::id())); let _ = fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap(); d }
    #[test] fn chep_va_doc_lai_khop() {
        let d = temp("chep");
        for size in [0usize, 1, 4096, (4 << 20) + 5, 4 << 20] {
            fs::write(d.join("a"), vec![7u8; size]).unwrap();
            let h = copy_file(&d.join("a"), false, &d.join("con\\b"), &mut |_| true).unwrap();
            assert_eq!(disk_hash(&d.join("con\\b"), &mut |_| true).unwrap(), h, "{size}");
        }
        assert!(copy_file(&d.join("a"), false, &d.join("c"), &mut |_| false).is_err() && !d.join("c").exists() && !d.join("c.caiwin-tam").exists());
        fs::remove_dir_all(d).unwrap();
    }
    #[test] fn ten_trung_khong_ghi_de() {
        let d = temp("trung");
        fs::write(d.join("a.txt"), "x").unwrap();
        assert_eq!(beside(&d.join("a.txt")).file_name().unwrap(), "a (sao lưu).txt");
        fs::write(d.join("a (sao lưu).txt"), "x").unwrap();
        assert_eq!(beside(&d.join("a.txt")).file_name().unwrap(), "a (sao lưu 2).txt");
        fs::remove_dir_all(d).unwrap();
    }
}
