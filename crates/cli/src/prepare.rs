use crate::drivers;
use caiwin_core::{disk::Partition, job::{Image, JOB_VERSION, Job, STAGE_DIR}};
use caiwin_image::{iso::Iso, wim::Wim};
use caiwin_winsys::{disk, volume};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fmt, fs::{self, File}, io::{Read, Write}, path::{Path, PathBuf}, process::Command, time::SystemTime};

/// wpeinit nhận thiết bị trước, rồi mới tới chương trình của ta.
const WINPESHL: &str = "[LaunchApps]\r\n%SYSTEMROOT%\\System32\\wpeinit.exe\r\n%SYSTEMDRIVE%\\caiwin\\pe-agent.exe\r\n";

type Opt = HashMap<String, String>;
type Step<T = ()> = Result<T, String>;

pub struct Plan {
    target_letter: char, stage_letter: char,
    target: Partition, efi: Partition,
    source: Source, index: u32, edition: String, agent: PathBuf, unattend: Option<PathBuf>,
    backup: bool, extra: Option<PathBuf>,
    need: u64, free: u64,
}

fn letter(opt: &Opt, key: &str) -> Step<char> {
    let v = opt.get(key).ok_or(format!("thiếu --{key}"))?;
    match v.trim_end_matches([':', '\\']).chars().collect::<Vec<_>>()[..] {
        [c] if c.is_ascii_alphabetic() => Ok(c.to_ascii_uppercase()),
        _ => Err(format!("--{key} phải là một ký tự ổ")),
    }
}

fn file(opt: &Opt, key: &str) -> Step<PathBuf> {
    let p = PathBuf::from(opt.get(key).ok_or(format!("thiếu --{key}"))?);
    if p.is_file() { Ok(p) } else { Err(format!("không thấy file {}", p.display())) }
}

/// Nguồn cài: ISO đang gắn, hoặc các file đã tách sẵn.
struct Source { image: PathBuf, pe: PathBuf, sdi: PathBuf, _iso: Option<Iso> }

impl Source {
    fn new(opt: &Opt) -> Step<Self> {
        if !opt.contains_key("iso") { return Ok(Self { image: file(opt, "image")?, pe: file(opt, "pe")?, sdi: file(opt, "sdi")?, _iso: None }); }
        let iso = Iso::open(&file(opt, "iso")?).map_err(|e| format!("gắn ISO: {e}"))?;
        let root = PathBuf::from(&iso.root);
        let image = ["install.wim", "install.esd"].map(|f| root.join("sources").join(f)).into_iter().find(|p| p.is_file())
            .ok_or("ISO không có install.wim hoặc install.esd")?;
        let (pe, sdi) = (root.join("sources\\boot.wim"), root.join("boot\\boot.sdi"));
        if !pe.is_file() || !sdi.is_file() { return Err("ISO thiếu boot.wim hoặc boot.sdi".into()); }
        Ok(Self { image, pe, sdi, _iso: Some(iso) })
    }
}

pub fn info(opt: &Opt) -> Step {
    let iso;
    let image = if opt.contains_key("iso") { iso = Source::new(opt)?; iso.image.clone() } else { file(opt, "image")? };
    for i in Wim::open(&image)?.images()? {
        println!("{:>2}  {}  build {}  {}  {:.1} GB", i.index, i.name, i.build, if i.arch == "9" { "x64" } else { "không phải x64" }, i.bytes as f64 / (1u64 << 30) as f64);
    }
    Ok(())
}

/// File đi kèm, nằm cạnh chương trình.
fn bundled(name: &str) -> Step<PathBuf> {
    let p = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(name);
    if p.is_file() { Ok(p) } else { Err(format!("thiếu {name} cạnh chương trình")) }
}

fn partition_of(all: &[Partition], letter: char) -> Step<Partition> {
    let v = volume::from_letter(letter).map_err(|e| format!("ổ {letter}: {e}"))?;
    all.iter().find(|p| volume::is_on(&v, p)).cloned().ok_or(format!("ổ {letter}: không nằm trọn trên một phân vùng thường"))
}

impl Plan {
    pub fn new(opt: &Opt) -> Step<Self> {
        let (target_letter, stage_letter) = (letter(opt, "target")?, letter(opt, "stage")?);
        if target_letter == stage_letter { return Err("vùng tạm không được nằm trên ổ sẽ bị xoá".into()); }
        let all = disk::partitions();
        let target = partition_of(&all, target_letter)?;
        partition_of(&all, stage_letter)?;
        let efis: Vec<_> = all.iter().filter(|p| p.is_efi && p.disk_number == target.disk_number).collect();
        let [efi] = efis[..] else { return Err(format!("đĩa cài cần đúng 1 phân vùng EFI, tìm thấy {}", efis.len())); };
        let (source, agent) = (Source::new(opt)?, bundled("pe-agent.exe")?);
        let index = opt.get("index").and_then(|v| v.parse().ok()).filter(|&n| n > 0).ok_or("--index phải là số từ 1")?;
        let images = Wim::open(&source.image)?.images()?;
        let chosen = images.into_iter().find(|i| i.index == index).ok_or(format!("bộ cài không có bản số {index}"))?;
        if chosen.arch != "9" { return Err("chỉ hỗ trợ Windows x64".into()); }
        if chosen.bytes + (10 << 30) > target.reference.size { return Err(format!("phân vùng cài quá nhỏ cho {}", chosen.name)); }
        let edition = format!("{} build {}", chosen.name, chosen.build);
        let unattend = opt.contains_key("unattend").then(|| file(opt, "unattend")).transpose()?;
        let stage = stage_dir(stage_letter);
        let backup = match opt.get("drivers").map_or("backup", String::as_str) { "backup" => true, "none" => false, _ => return Err("--drivers phải là backup hoặc none".into()) };
        let extra = opt.get("driver-dir").map(PathBuf::from);
        if let Some(d) = &extra { drivers::check_extra(d, &stage)?; }
        // Chỉ tính file chưa nằm sẵn trong vùng tạm, cộng 10% dự phòng.
        let size = |p: &PathBuf| if same_file(p, &stage.join(p.file_name().unwrap_or_default())) { 0 } else { fs::metadata(p).map_or(0, |m| m.len()) };
        let need = [&source.image, &source.pe, &source.sdi].into_iter().map(size).sum::<u64>() / 10 * 11 + (64 << 20) + extra.as_deref().map_or(Ok(0), drivers::size)?;
        let free = volume::free_bytes(&format!("{stage_letter}:\\")).map_err(|e| e.to_string())?;
        if free < need { return Err(format!("ổ {stage_letter}: cần {} MB, chỉ trống {} MB", need >> 20, free >> 20)); }
        Ok(Self { target_letter, stage_letter, target, efi: efi.clone(), source, index, edition, agent, unattend, backup, extra, need, free })
    }

    /// Mọi bước đều có thể huỷ; hẹn khởi động là bước cuối cùng.
    pub fn execute(&self) -> Step {
        let dir = stage_dir(self.stage_letter);
        fs::create_dir_all(&dir).map_err(|e| format!("tạo vùng tạm: {e}"))?;
        remove_boot(&dir)?;
        // Xoá kế hoạch cũ trước: nếu hỏng giữa chừng thì WinPE không thấy job nào để chạy.
        for f in ["job.json", "state.json", "state.new"] { remove(&dir.join(f))?; }
        let backup = dir.join("bcd-goc.bak");
        remove(&backup)?;
        bcd(&["/export", &backup.to_string_lossy()])?;

        // Driver trước: dung lượng của chúng chỉ biết được sau khi xuất.
        let mut sets = Vec::new();
        for old in [drivers::BACKUP, drivers::EXTRA] { drivers::clean(&dir.join(old))?; }
        if self.backup {
            let count = drivers::backup(&dir.join(drivers::BACKUP))?;
            println!("Sao lưu driver: {count} gói");
            if count > 0 { sets.push(drivers::BACKUP.to_string()); }
        }
        if let Some(d) = &self.extra {
            drivers::copy_extra(d, &dir.join(drivers::EXTRA))?;
            sets.push(drivers::EXTRA.to_string());
        }
        let free = volume::free_bytes(&format!("{}:\\", self.stage_letter)).map_err(|e| e.to_string())?;
        if free < self.need { return Err(format!("sau khi sao lưu driver, ổ {}: cần {} MB, chỉ trống {} MB", self.stage_letter, self.need >> 20, free >> 20)); }

        let sha256 = copy(&self.source.image, &dir.join("install.wim"))?;
        let boot = dir.join("boot.wim");
        copy(&self.source.pe, &boot)?;
        let shell = dir.join("winpeshl.ini");
        write(&shell, WINPESHL.as_bytes())?;
        let mut storage = Vec::new();
        for s in &sets { storage.extend(drivers::storage(&dir.join(s))?); }
        println!("Driver ổ cứng cho WinPE: {}", storage.len());
        let storage: Vec<_> = storage.into_iter().enumerate().map(|(i, p)| (p, format!("\\caiwin\\driver\\{i}"))).collect();
        let mut files = vec![(self.agent.as_path(), "\\caiwin\\pe-agent.exe"), (shell.as_path(), "\\Windows\\System32\\winpeshl.ini")];
        files.extend(storage.iter().map(|(from, to)| (from.as_path(), to.as_str())));
        Wim::patch_boot(&boot, &files)?;
        copy(&self.source.sdi, &dir.join("boot.sdi"))?;
        if let Some(u) = &self.unattend { copy(u, &dir.join("unattend.xml"))?; }

        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        copy(&me, &dir.join("caiwin-cli.exe"))?;
        copy(&bundled("libwim-15.dll")?, &dir.join("libwim-15.dll"))?;

        let entry = add_boot(&dir, self.stage_letter)?;
        let id = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos().to_string();
        let job = Job {
            version: JOB_VERSION, id, target: self.target.reference.clone(), efi: self.efi.reference.clone(),
            image: Image { file: "install.wim".into(), index: self.index, sha256 },
            unattend: self.unattend.as_ref().map(|_| "unattend.xml".into()), drivers: sets, pe_boot_entry: Some(entry.clone()),
        };
        let text = serde_json::to_string_pretty(&job).map_err(|e| e.to_string())?;
        Job::parse(&text)?;
        write(&dir.join("job.json"), text.as_bytes())?;
        bcd(&["/bootsequence", &entry])?;
        println!("SAN SANG: khởi động lại để cài. Huỷ: caiwin-cli cancel --stage {}", self.stage_letter);
        Ok(())
    }
}

impl fmt::Display for Plan {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
        writeln!(f, "SẼ XOÁ SẠCH ổ {}: ({:.1} GB, đĩa {})", self.target_letter, gb(self.target.reference.size), self.target.disk_number)?;
        writeln!(f, "EFI: {} MB, đĩa {}", self.efi.reference.size >> 20, self.efi.disk_number)?;
        writeln!(f, "File cài: {} (bản số {}: {})", self.source.image.display(), self.index, self.edition)?;
        writeln!(f, "Driver: {}{}", if self.backup { "sao lưu và nạp lại driver đang có" } else { "không sao lưu" }, self.extra.as_ref().map(|d| format!(", thêm {}", d.display())).unwrap_or_default())?;
        write!(f, "Vùng tạm: {} (cần {:.1} GB, trống {:.1} GB)", stage_dir(self.stage_letter).display(), gb(self.need), gb(self.free))
    }
}

/// Chạy trong Windows mới ở lần đăng nhập đầu: dọn mục khởi động còn sót nếu mất điện trước khi WinPE kịp dọn.
pub fn finish() -> Step {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().filter(|d| d.ends_with(STAGE_DIR)).ok_or("finish phải chạy từ vùng tạm")?;
    remove_boot(dir)
}

pub fn cancel(opt: &Opt) -> Step {
    let dir = stage_dir(letter(opt, "stage")?);
    remove_boot(&dir)?;
    for f in ["job.json", "state.json"] { remove(&dir.join(f))?; }
    println!("Đã huỷ. File cài vẫn còn trong {}", dir.display());
    Ok(())
}

fn stage_dir(letter: char) -> PathBuf { PathBuf::from(format!("{letter}:\\{STAGE_DIR}")) }

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn remove(p: &Path) -> Step {
    match fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("xoá {}: {e}", p.display())),
        _ => Ok(()),
    }
}

fn write(p: &Path, data: &[u8]) -> Step {
    File::create(p).and_then(|mut f| { f.write_all(data)?; f.sync_all() }).map_err(|e| format!("ghi {}: {e}", p.display()))
}

/// Chép và trả về SHA-256 của dữ liệu đã đọc. Nguồn đã là đích thì chỉ tính hash.
fn copy(from: &Path, to: &Path) -> Step<String> {
    let err = |e: std::io::Error| format!("chép {}: {e}", from.display());
    let mut input = File::open(from).map_err(err)?;
    let mut output = if same_file(from, to) { None } else { Some(File::create(to).map_err(err)?) };
    let (mut hash, mut buf) = (Sha256::new(), vec![0u8; 4 << 20]);
    loop {
        let n = input.read(&mut buf).map_err(err)?;
        if n == 0 { break; }
        hash.update(&buf[..n]);
        if let Some(o) = &mut output { o.write_all(&buf[..n]).map_err(err)?; }
    }
    if let Some(o) = output { o.sync_all().map_err(err)?; }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn bcd(args: &[&str]) -> Step<String> {
    let out = Command::new("bcdedit.exe").args(args).output().map_err(|e| format!("bcdedit: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() { Ok(text) } else { Err(format!("bcdedit {args:?}: {}", text.trim())) }
}

/// Lấy GUID đầu tiên trong đầu ra; câu chữ của bcdedit đổi theo ngôn ngữ Windows nên không dựa vào.
fn guid_in(text: &str) -> Option<String> {
    let start = text.find('{')?;
    let g = text.get(start..start + 38)?;
    (g.ends_with('}') && g[1..37].chars().all(|c| c.is_ascii_hexdigit() || c == '-')).then(|| g.to_owned())
}

/// Tạo mục WinPE nhưng chưa hẹn chạy. GUID ghi ra file ngay khi có, để luôn dọn được.
fn add_boot(dir: &Path, letter: char) -> Step<String> {
    let ids = dir.join("bcd-ids.txt");
    let new = |args: &[&str]| guid_in(&bcd(args)?).ok_or("không đọc được GUID từ bcdedit".to_string());
    let ram = new(&["/create", "/d", "CaiWin ramdisk", "/device"])?;
    write(&ids, ram.as_bytes())?;
    let os = new(&["/create", "/d", "CaiWin WinPE", "/application", "osloader"])?;
    write(&ids, format!("{os}\n{ram}").as_bytes())?;
    bcd(&["/set", &ram, "ramdisksdidevice", &format!("partition={letter}:")])?;
    bcd(&["/set", &ram, "ramdisksdipath", &format!("\\{STAGE_DIR}\\boot.sdi")])?;
    let device = format!("ramdisk=[{letter}:]\\{STAGE_DIR}\\boot.wim,{ram}");
    for (k, v) in [("device", device.as_str()), ("osdevice", &device), ("path", "\\windows\\system32\\boot\\winload.efi"),
        ("systemroot", "\\windows"), ("winpe", "yes"), ("detecthal", "yes")] { bcd(&["/set", &os, k, v])?; }
    Ok(os)
}

fn remove_boot(dir: &Path) -> Step {
    let ids = dir.join("bcd-ids.txt");
    let Ok(text) = fs::read_to_string(&ids) else { return Ok(()) };
    for id in text.split_whitespace() {
        // bcdedit trả mã 0 cả khi mục không còn, nên phải tìm GUID trong đầu ra (/v: không in tên tắt).
        if bcd(&["/enum", id, "/v"]).is_ok_and(|t| guid_in(&t).is_some()) { bcd(&["/delete", id])?; }
    }
    remove(&ids)
}

#[cfg(test)]
mod tests {
    use super::guid_in;
    #[test] fn doc_guid_moi_ngon_ngu() {
        let g = "{c03a631b-0409-11f2-907b-345a604670e6}";
        assert_eq!(guid_in(&format!("Mục nhập {g} đã được tạo.")).as_deref(), Some(g));
        assert_eq!(guid_in("The entry {bootmgr} was"), None);
        assert_eq!(guid_in("không có"), None);
    }
}
