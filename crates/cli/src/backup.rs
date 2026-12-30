//! Sao lưu và khôi phục: driver theo nhóm, Wi-Fi, thư mục của người dùng, Chrome, Zalo.
//! Bản sao lưu chỉ được coi là đủ khi có manifest.json, và file đó chỉ được ghi sau khi đọc lại, đối chiếu mọi file.
use crate::drivers;
use caiwin_core::{catalog::{Restore, RestoreItem}, inf::Class};
use caiwin_winsys::{machine, volume};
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
pub enum Group { Driver, Folder, App }

pub struct Source { pub id: &'static str, pub name: &'static str, pub note: String, pub group: Group, pub recommend: bool }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Saved { pub id: String, pub name: String, pub files: u64, pub bytes: u64 }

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
const FOLDERS: [(&str, &str, &str); 6] = [("t-desktop", "Desktop", "Desktop"), ("t-documents", "Documents", "Personal"), ("t-downloads", "Downloads", "{374DE290-123F-4565-9164-39C4925E467B}"),
    ("t-pictures", "Pictures", "My Pictures"), ("t-videos", "Videos", "My Video"), ("t-music", "Music", "My Music")];
/// Mật khẩu và phiên đăng nhập của Chrome bị mã hoá theo Windows cũ nên không chép.
const CHROME: [&str; 6] = ["Bookmarks", "History", "Favicons", "Top Sites", "Shortcuts", "Custom Dictionary.txt"];
/// Bộ nhớ đệm của Zalo, tự tạo lại được.
const ZALO_SKIP: [&str; 13] = ["Cache", "Code Cache", "GPUCache", "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache", "Crashpad", "blob_storage", "sentry", "Shared Dictionary", "tf-models", "lockfile", "log.log"];

pub fn is_driver(id: &str) -> bool { DRIVERS.iter().any(|d| d.0 == id) }
fn env(name: &str) -> PathBuf { PathBuf::from(std::env::var_os(name).unwrap_or_default()) }
fn chrome_dir() -> PathBuf { env("LOCALAPPDATA").join("Google\\Chrome\\User Data") }
fn zalo_dir() -> PathBuf { env("APPDATA").join("ZaloData") }
fn folder(id: &str) -> Option<PathBuf> { FOLDERS.iter().find(|f| f.0 == id).map(|f| machine::user_folder(f.2).map_or_else(|| env("USERPROFILE").join(f.1), PathBuf::from)) }

fn chrome_profiles() -> Vec<String> {
    let mut all: Vec<_> = fs::read_dir(chrome_dir()).into_iter().flatten().flatten().filter(|e| e.path().join("Preferences").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n == "Default" || n.starts_with("Profile ")).collect();
    all.sort();
    all
}

fn has_wifi() -> bool {
    let sub = |p: &Path| fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    sub(&env("ProgramData").join("Microsoft\\Wlansvc\\Profiles\\Interfaces")).iter().any(|i| !sub(i).is_empty())
}

/// Những gì có trên máy này. target: ổ sẽ bị xoá, chỉ dữ liệu nằm trên đó mới được chọn sẵn.
pub fn sources(target: char) -> Vec<Source> {
    let mut out: Vec<_> = DRIVERS.iter().map(|d| Source { id: d.0, name: d.1, note: String::new(), group: Group::Driver, recommend: false }).collect();
    if has_wifi() { out.push(Source { id: "wifi", name: "Mạng Wi-Fi đã lưu", note: "Kèm mật khẩu Wi-Fi dạng chữ thường".into(), group: Group::Driver, recommend: true }); }
    for (id, name, _) in FOLDERS {
        let Some(dir) = folder(id).filter(|d| d.is_dir()) else { continue };
        let inside = crate::prepare::on_drive(&dir, target);
        out.push(Source { id, name, note: if inside { String::new() } else { format!("Nằm ở {}, không bị xoá", dir.display()) }, group: Group::Folder, recommend: inside });
    }
    if zalo_dir().is_dir() { out.push(Source { id: "zalo", name: "Zalo PC", note: "File, ảnh đã nhận. Tin nhắn chưa chắc khôi phục được, hãy sao lưu thêm trong chính Zalo".into(), group: Group::App, recommend: true }); }
    if !chrome_profiles().is_empty() { out.push(Source { id: "chrome", name: "Google Chrome", note: format!("Dấu trang, lịch sử của {} hồ sơ. Mật khẩu không mang theo được, hãy bật đồng bộ Google", chrome_profiles().len()), group: Group::App, recommend: true }); }
    out
}

struct Entry { from: PathBuf, rel: PathBuf, bytes: u64 }
#[derive(Default)] struct Found { files: Vec<Entry>, missed: Vec<String>, cloud: u64 }

impl Found {
    /// Không đi theo liên kết (My Music, My Pictures cũ... trỏ vòng lại chính nó).
    fn walk(&mut self, dir: &Path, rel: &Path, skip: &dyn Fn(&str) -> bool) {
        let entries = match fs::read_dir(dir) { Ok(e) => e, Err(e) => { self.missed.push(format!("{}: {e}", dir.display())); return; } };
        for e in entries {
            let Ok(e) = e else { continue };
            let name = e.file_name();
            let text = name.to_string_lossy();
            if skip(&text) || text.eq_ignore_ascii_case("desktop.ini") || text.eq_ignore_ascii_case("thumbs.db") { continue; }
            let (Ok(kind), Ok(meta)) = (e.file_type(), e.metadata()) else { self.missed.push(e.path().display().to_string()); continue };
            if kind.is_symlink() { continue; }
            if kind.is_dir() { self.walk(&e.path(), &rel.join(&name), skip); continue; }
            // FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | OFFLINE: file OneDrive chưa tải về máy.
            if meta.file_attributes() & 0x0040_1000 != 0 { self.cloud += 1; continue; }
            self.files.push(Entry { from: e.path(), rel: rel.join(&name), bytes: meta.len() });
        }
    }
    fn bytes(&self) -> u64 { self.files.iter().map(|f| f.bytes).sum() }
}

fn collect(id: &str) -> Found {
    let mut f = Found::default();
    match id {
        "zalo" => for e in fs::read_dir(zalo_dir()).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if ZALO_SKIP.iter().any(|s| s.eq_ignore_ascii_case(&name)) { continue; }
            if e.path().is_dir() { f.walk(&e.path(), Path::new(&name), &|_| false); } else if let Ok(m) = e.metadata() { f.files.push(Entry { from: e.path(), rel: name.into(), bytes: m.len() }); }
        },
        "chrome" => for p in chrome_profiles() { for name in CHROME {
            let from = chrome_dir().join(&p).join(name);
            if let Ok(m) = fs::metadata(&from) { f.files.push(Entry { from, rel: Path::new(&p).join(name), bytes: m.len() }); }
        } },
        _ => if let Some(d) = folder(id) { f.walk(&d, Path::new(""), &|_| false); }
    }
    f
}

/// Dung lượng từng mục, theo mã.
pub fn sizes(ids: &[&str]) -> HashMap<String, u64> {
    let groups = drivers::sizes().unwrap_or_default();
    ids.iter().map(|&id| {
        let bytes = match DRIVERS.iter().find(|d| d.0 == id) { Some(d) => groups.iter().filter(|g| g.0 == d.2).map(|g| g.1).sum(), None if id == "wifi" => 0, None => collect(id).bytes() };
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
fn copy_file(from: &Path, to: &Path, tick: &mut dyn FnMut(u64) -> bool) -> Step<String> {
    let err = |e: std::io::Error| format!("{}: {e}", from.display());
    let mut input = File::open(from).map_err(err)?;
    let meta = input.metadata().map_err(err)?;
    fs::create_dir_all(to.parent().unwrap_or(to)).map_err(err)?;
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
    let mut f = fs::OpenOptions::new().read(true).custom_flags(NO_BUFFERING).open(p).map_err(err)?;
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
pub fn backup(dest: &Path, ids: &[&str], report: Report) -> Step<(PathBuf, Manifest)> {
    let all = sources('C');
    let picked: Vec<_> = all.iter().filter(|s| ids.contains(&s.id)).collect();
    if let Some(id) = ids.iter().find(|id| !all.iter().any(|s| s.id == **id)) { return Err(format!("máy này không có mục \"{id}\"")); }
    if picked.is_empty() { return Err("chưa chọn gì để sao lưu".into()); }
    if !dest.is_dir() { return Err(format!("không thấy nơi lưu {}", dest.display())); }
    for s in &picked {
        must_close(s.id)?;
        if folder(s.id).is_some_and(|f| dest.starts_with(&f)) { return Err(format!("nơi lưu không được nằm trong thư mục {}", s.name)); }
    }
    if !report("Đang xem dung lượng", 0.0) { return Err(STOPPED.into()); }
    let found: Vec<_> = picked.iter().filter(|s| s.group != Group::Driver).map(|s| (*s, collect(s.id))).collect();
    let classes: Vec<_> = DRIVERS.iter().filter(|d| ids.contains(&d.0)).collect();
    let driver_bytes: u64 = if classes.is_empty() { 0 } else { drivers::sizes()?.iter().filter(|g| classes.iter().any(|c| c.2 == g.0)).map(|g| g.1).sum() };
    let file_bytes: u64 = found.iter().map(|f| f.1.bytes()).sum();
    let need = (file_bytes + driver_bytes) / 100 * 102 + (64 << 20);
    let free = volume::free_bytes(&dest.to_string_lossy()).map_err(|e| format!("đọc {}: {e}", dest.display()))?;
    if free < need { return Err(format!("nơi lưu cần {} MB, chỉ trống {} MB", need >> 20, free >> 20)); }

    let (pc, made) = (machine::computer_name(), machine::local_time());
    let dir = dest.join(ROOT).join(format!("{pc}_{made}"));
    if dir.exists() { return Err(format!("{} đã có, hãy thử lại", dir.display())); }
    fs::create_dir_all(&dir).map_err(|e| format!("tạo {}: {e}", dir.display()))?;
    let work = || -> Step<Manifest> {
        let mut m = Manifest { version: VERSION, id: format!("{pc}-{made}-{}", std::process::id()), pc: pc.clone(), user: std::env::var("USERNAME").unwrap_or_default(), made: made.clone(), items: vec![], missed: vec![], cloud: 0 };
        let mut list: Vec<(String, u64, PathBuf)> = Vec::new();
        let name_of = |id: &str| all.iter().find(|s| s.id == id).map_or("", |s| s.name).to_owned();
        if !classes.is_empty() {
            if !report("Đang sao lưu driver", 0.0) { return Err(STOPPED.into()); }
            let tmp = dir.join("driver-tam");
            for (package, class) in drivers::export(&tmp)? {
                let Some(c) = classes.iter().find(|c| c.2 == class) else { continue };
                let to = dir.join(c.0).join(package.file_name().unwrap_or_default());
                fs::create_dir_all(dir.join(c.0)).and_then(|_| fs::rename(&package, &to)).map_err(|e| format!("chép driver: {e}"))?;
            }
            drivers::clean(&tmp)?;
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
            m.items.push(Saved { id: id.into(), name: name_of(id), files: files.len() as u64, bytes });
        }
        let checked = list.len();
        let mut done = 0u64;
        for (s, f) in &found {
            let label = format!("Đang chép {}", s.name);
            let mut saved = Saved { id: s.id.into(), name: s.name.into(), files: 0, bytes: 0 };
            m.cloud += f.cloud;
            m.missed.extend(f.missed.iter().cloned());
            for e in &f.files {
                let rel = Path::new(s.id).join(&e.rel);
                match copy_file(&e.from, &dir.join(&rel), &mut |n| { done += n; report(&label, done as f32 / file_bytes.max(1) as f32) }) {
                    Ok(h) => { let n = fs::metadata(dir.join(&rel)).map_or(e.bytes, |x| x.len()); saved.files += 1; saved.bytes += n; list.push((h, n, rel)); }
                    Err(e) if e == STOPPED => return Err(e),
                    // Hết chỗ hoặc rút USB: mọi file sau cũng hỏng, dừng luôn.
                    Err(e) if e.starts_with("ghi ") => return Err(e),
                    Err(e) => m.missed.push(e),
                }
            }
            if s.id == "chrome" { fs::write(dir.join("chrome-ho-so.json"), profile_names().to_string()).map_err(|e| e.to_string())?; }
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
        Err(e) => { let _ = fs::remove_dir_all(&dir); let _ = fs::remove_dir(dest.join(ROOT)); Err(e) }
    }
}

fn sync(p: &Path, data: &[u8]) -> Step { File::create(p).and_then(|mut f| { f.write_all(data)?; f.sync_all() }).map_err(|e| format!("ghi {}: {e}", p.display())) }

/// Tên hiển thị của từng hồ sơ Chrome. Không lấy email hay phiên đăng nhập.
fn profile_names() -> serde_json::Value {
    let state: serde_json::Value = fs::read(chrome_dir().join("Local State")).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
    let names = chrome_profiles().into_iter().map(|p| { let n = state["profile"]["info_cache"][&p]["name"].as_str().unwrap_or(&p).to_owned(); (p, serde_json::json!({ "name": n })) }).collect::<serde_json::Map<_, _>>();
    serde_json::json!({ "profile": { "info_cache": names } })
}

pub fn open(dir: &Path) -> Step<Manifest> {
    let text = fs::read_to_string(dir.join(MANIFEST)).map_err(|_| format!("{} không phải bản sao lưu hoàn chỉnh của caiwin", dir.display()))?;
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
    Ok(Restore { path: rel, id: m.id, items: m.items.into_iter().filter(|i| i.files > 0 && (drivers || !is_driver(&i.id))).map(|i| RestoreItem { id: i.id, name: i.name }).collect() })
}

/// Ký tự ổ có thể đã đổi: tìm theo mã. USB nhận chậm nên chờ tới 60 giây.
pub fn locate(r: &Restore) -> Step<PathBuf> {
    for _ in 0..30 {
        for v in volume::all() {
            let Some(l) = volume::letter(&v) else { continue };
            let dir = PathBuf::from(l).join(&r.path);
            if open(&dir).is_ok_and(|m| m.id == r.id) { return Ok(dir); }
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    Err("không thấy ổ chứa bản sao lưu. Cắm lại ổ, mở caiwin và chọn Khôi phục từ bản có sẵn".into())
}

/// Khôi phục một mục. Không bao giờ ghi đè file đang có.
pub fn restore(dir: &Path, id: &str, report: Report) -> Step<String> {
    let m = open(dir)?;
    let item = m.items.iter().find(|i| i.id == id).ok_or(format!("bản sao lưu không có mục {id}"))?;
    let from = dir.join(id);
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
    let to = match id { "zalo" => zalo_dir(), "chrome" => chrome_dir(), _ => folder(id).ok_or("không biết thư mục đích")? };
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
        let (source, mut dest) = (from.join(rel), to.join(rel));
        if dest.exists() {
            if fs::metadata(&dest).is_ok_and(|m| m.len().to_string() == size) && crate::prepare::hash(&dest).is_ok_and(|h| h == want) { continue; }
            dest = beside(&dest);
            kept += 1;
        }
        match copy_file(&source, &dest, &mut |n| { done += n; report(&label, done as f32 / item.bytes.max(1) as f32) }) {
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
            let h = copy_file(&d.join("a"), &d.join("con\\b"), &mut |_| true).unwrap();
            assert_eq!(disk_hash(&d.join("con\\b"), &mut |_| true).unwrap(), h, "{size}");
        }
        assert!(copy_file(&d.join("a"), &d.join("c"), &mut |_| false).is_err() && !d.join("c").exists() && !d.join("c.caiwin-tam").exists());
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
