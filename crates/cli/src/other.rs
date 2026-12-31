//! Cài Windows lên một ổ khác ngay trong Windows đang chạy, để tháo ra lắp sang máy khác.
//! Xoá cả ổ đó. Không đụng tới ổ, mục khởi động và firmware của máy này.
use crate::{drivers, prepare::{self, Opt, Report, STOPPED, Source, bundled, copy, file, partition_of, picked, run, write}, stage::{diskpart, letter_of, volume_of}, store};
use caiwin_core::{catalog::Catalog, disk::Partition, dism::{last_percent, package_ratio}, job::AFTER_DIR};
use caiwin_image::wim::Wim;
use caiwin_winsys::{disk::{self, Disk}, machine, volume};
use std::{fmt, fs, io::Read, path::{Path, PathBuf}, process::Stdio, thread::sleep, time::Duration};

type Step<T = ()> = Result<T, String>;
const GB: u64 = 1 << 30;
/// MBR chỉ đánh địa chỉ được 2 TB.
const MBR_MAX: u64 = 2 << 40;

/// Một ổ cứng và lý do không được chọn. None: chọn được.
pub struct Choice { pub disk: Disk, pub partitions: Vec<Partition>, pub locked: Option<String> }

impl Choice {
    /// Người dùng nhận ra ổ qua các ký tự và dung lượng đang có trên đó.
    pub fn contents(&self) -> String {
        let shown: Vec<_> = self.partitions.iter().filter_map(|p| volume::letter(&volume::find(p)?)).map(|l| l[..2].to_owned()).collect();
        match (self.partitions.iter().any(|p| p.reference.size > 32 << 20), shown.is_empty()) { (false, _) => "Ổ trống".into(), (_, true) => "Có phân vùng, không có ký tự ổ".into(), _ => format!("Đang có {}", shown.join(" ")) }
    }
}

/// Đĩa chứa file hoặc thư mục này. None: nằm trên mạng.
fn disk_of(all: &[Partition], path: &Path) -> Step<Option<u32>> {
    let real = path.canonicalize().map_err(|e| format!("không mở được {}: {e}", path.display()))?;
    let text = real.to_string_lossy().into_owned();
    if text.starts_with(r"\\?\UNC\") { return Ok(None); }
    let letter = text.trim_start_matches(r"\\?\").chars().next().filter(char::is_ascii_alphabetic).ok_or(format!("không rõ {} nằm ở ổ nào", path.display()))?;
    partition_of(all, letter.to_ascii_uppercase()).map(|p| Some(p.disk_number))
}

/// Mọi ổ cứng, kèm lý do khoá. Không xác định được Windows đang chạy ở đâu thì báo lỗi, không cho chọn ổ nào.
pub fn disks(opt: &Opt) -> Step<Vec<Choice>> {
    let all = disk::partitions();
    let mut used: Vec<(u32, &str)> = Vec::new();
    let windows = std::env::var("SystemDrive").ok().and_then(|d| d.chars().next()).ok_or("không rõ ổ Windows đang chạy")?;
    used.push((partition_of(&all, windows)?.disk_number, "đang chạy Windows của máy này"));
    if let Some(now) = machine::system_device() {
        let boot = all.iter().find(|p| volume::find(p).and_then(|v| volume::device(&v)).is_some_and(|d| d.eq_ignore_ascii_case(&now)));
        used.push((boot.ok_or("không rõ máy này khởi động từ ổ nào")?.disk_number, "chứa file khởi động của máy này"));
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Some(n) = disk_of(&all, &exe)? { used.push((n, "đang chứa chương trình caiwin.net")); }
    for (key, why) in [("iso", "đang chứa bộ cài Windows"), ("image", "đang chứa bộ cài Windows"), ("driver-dir", "đang chứa thư mục driver")] {
        if let Some(p) = opt.get(key).filter(|p| !p.is_empty()) { if let Some(n) = disk_of(&all, Path::new(p))? { used.push((n, why)); } }
    }
    if let Some(l) = prepare::pending() { used.push((partition_of(&all, l)?.disk_number, "đang chứa file của lần cài lại chưa chạy")); }
    Ok(disk::disks().into_iter().map(|d| {
        let locked = used.iter().find(|(n, _)| *n == d.number).map(|(_, why)| *why)
            .or(d.removable.then_some("là USB nhỏ hoặc thẻ nhớ")).or(d.dynamic.then_some("là đĩa động, có thể dính với ổ khác"))
            .or((d.size < 32 * GB).then_some("nhỏ hơn 32 GB")).map(String::from);
        Choice { partitions: all.iter().filter(|p| p.disk_number == d.number).cloned().collect(), disk: d, locked }
    }).collect())
}

/// Ổ đã chọn, còn nguyên như lúc người dùng xem và không bị khoá.
fn chosen_disk(opt: &Opt) -> Step<Choice> {
    let id = opt.get("disk").filter(|d| !d.is_empty()).ok_or("thiếu --disk")?;
    let mut same: Vec<_> = disks(opt)?.into_iter().filter(|c| c.disk.id() == *id).collect();
    let (Some(c), true) = (same.pop(), same.is_empty()) else { return Err("không thấy ổ đã chọn, hoặc ổ vừa bị rút ra cắm lại. Hãy chọn lại ổ".into()) };
    match &c.locked { Some(why) => Err(format!("ổ {} {why}", c.disk.model)), None => Ok(c) }
}

pub struct Plan {
    opt: Opt, disk: Choice, source: Source, index: u32, edition: String, bios: bool,
    unattend: Option<PathBuf>, extra: Option<PathBuf>, chosen: Catalog, notes: Vec<String>,
}

impl Plan {
    pub fn new(opt: &Opt) -> Step<Self> {
        let bios = match opt.get("boot").map(String::as_str) { None | Some("uefi") => false, Some("bios") => true, _ => return Err("--boot phải là uefi hoặc bios".into()) };
        let disk = chosen_disk(opt)?;
        let source = Source::new(opt)?;
        let index = opt.get("index").and_then(|v| v.parse().ok()).filter(|&n| n > 0).ok_or("--index phải là số từ 1")?;
        let image = Wim::open(&source.image)?.images()?.into_iter().find(|i| i.index == index).ok_or(format!("bộ cài không có bản số {index}"))?;
        if image.arch != "9" { return Err("chỉ hỗ trợ Windows x64".into()); }
        if image.setup { return Err(format!("image số {index} không phải Windows để cài")); }
        let unattend = opt.contains_key("unattend").then(|| file(opt, "unattend")).transpose()?;
        let extra = opt.get("driver-dir").map(PathBuf::from);
        if let Some(d) = &extra { drivers::check_extra(d, Path::new(""))?; }
        let chosen = picked(opt)?;
        if !chosen.is_empty() { bundled("caiwin.exe")?; }
        let need = image.bytes + 10 * GB + store::size(&chosen)?.0 + extra.as_deref().map_or(Ok(0), drivers::size)?;
        if need > disk.disk.size { return Err(format!("ổ {} quá nhỏ, cần ít nhất {:.0} GB", disk.disk.model, need as f64 / 1e9)); }
        if bios && disk.disk.size > MBR_MAX { return Err("máy BIOS đời cũ không khởi động được từ ổ lớn hơn 2 TB theo cách này. Hãy chọn UEFI hoặc dùng ổ nhỏ hơn".into()); }
        let mut notes = Vec::new();
        let build = image.build.parse::<u32>().unwrap_or(0);
        if bios && build >= 22000 { notes.push("Microsoft không hỗ trợ Windows 11 trên máy BIOS đời cũ, nên dùng Windows 10.".into()); }
        if bios && build >= 26100 { notes.push("Máy nhận ổ phải có CPU hỗ trợ SSE4.2, máy quá cũ sẽ không khởi động được bản Windows này.".into()); }
        if disk.partitions.iter().any(|p| disk::is_bitlocker(p).unwrap_or(false)) { notes.push("Ổ này đang có phân vùng mã hoá BitLocker, xoá rồi không lấy lại được.".into()); }
        Ok(Self { opt: opt.clone(), edition: format!("{} build {}", image.name, image.build), disk, source, index, bios, unattend, extra, chosen, notes })
    }

    pub fn disk(&self) -> &Choice { &self.disk }
    pub fn edition(&self) -> &str { &self.edition }
    pub fn chosen(&self) -> &Catalog { &self.chosen }
    pub fn notes(&self) -> &[String] { &self.notes }

    /// Trả về những điều cần báo thêm. Lỗi hoặc dừng giữa chừng: ổ đó chưa dùng được, làm lại từ đầu là xong.
    pub fn execute(&self, report: Report) -> Step<Vec<String>> {
        let _awake = machine::stay_awake();
        // Tải trước khi xoá: thiếu mạng thì ổ còn nguyên.
        store::ensure(&self.chosen, report)?;
        if !report("Đang chia lại ổ", 0.0) { return Err(STOPPED.into()); }
        // Đọc lại ngay trước khi xoá: ổ có thể vừa bị rút ra, số thứ tự có thể đã đổi.
        let number = chosen_disk(&self.opt)?.disk.number;
        self.fill(number, report).map_err(|e| format!("{e}. Ổ {} đã bị xoá nhưng chưa cài xong, chưa dùng được. Hãy cài lại lên ổ này. Máy đang chạy không bị ảnh hưởng.", self.disk.disk.model))
    }

    fn fill(&self, number: u32, report: Report) -> Step<Vec<String>> {
        let (boot, target) = layout(number, self.bios)?;
        let boot_root = format!("{}:\\", letter_of(&boot)?);
        let root = format!("{}:\\", letter_of(&target)?);
        // Ký tự ổ vừa gắn phải đúng là của phân vùng vừa tạo.
        for (r, p) in [(&boot_root, &boot), (&root, &target)] {
            let v = volume::from_letter(r.chars().next().unwrap_or(' ')).map_err(|e| format!("ổ {r} {e}"))?;
            if !volume::is_on(&v, p) { return Err(format!("ký tự ổ {r} không khớp phân vùng vừa tạo")); }
        }
        dism("Đang cài Windows", &["/Apply-Image", &format!("/ImageFile:{}", self.source.image.display()), &format!("/Index:{}", self.index), &format!("/ApplyDir:{root}")], |t| last_percent(t).map(|p| p / 100.0), report)?;
        let mut notes = Vec::new();
        if let Some(d) = &self.extra {
            // Một gói hỏng không được làm hỏng cả lần cài, nhưng phải nói cho người dùng biết.
            match dism("Đang nạp driver", &[&format!("/Image:{root}"), "/Add-Driver", &format!("/Driver:{}", d.display()), "/Recurse"], package_ratio, report) {
                Err(e) if e == STOPPED => return Err(e),
                Err(e) => notes.push(format!("Có driver không nạp được ({e}). Máy nhận ổ có thể thiếu driver.")),
                Ok(()) => {}
            }
        }
        if let Some(u) = &self.unattend {
            let panther = format!("{root}Windows\\Panther");
            fs::create_dir_all(&panther).map_err(|e| format!("tạo {panther}: {e}"))?;
            copy(u, &Path::new(&panther).join("unattend.xml"))?;
        }
        let after = Path::new(&root).join(AFTER_DIR);
        if !self.chosen.is_empty() {
            fs::create_dir_all(&after).map_err(|e| format!("tạo {AFTER_DIR}: {e}"))?;
            self.source.after_to(&self.chosen, &after, report)?;
            write(&after.join("caiwin.log"), format!("[caiwin] cai-len-o-khac {} {}\r\n", self.edition, caiwin_core::BUILD).as_bytes())?;
        }
        // Khởi động ghi sau cùng: ổ làm dở thì không máy nào khởi động vào được.
        if !report("Đang tạo khởi động", 1.0) { return Err(STOPPED.into()); }
        run("bcdboot.exe", &[&format!("{root}Windows"), "/s", boot_root.trim_end_matches('\\'), "/f", if self.bios { "BIOS" } else { "UEFI" }])?;
        if self.bios { run("bootsect.exe", &["/nt60", boot_root.trim_end_matches('\\'), "/mbr", "/force"])?; }
        // Máy khác chưa có mục khởi động nào cho ổ này, nên phải có file ở đường dẫn mặc định.
        let first = if self.bios { "bootmgr" } else { "EFI\\Boot\\bootx64.efi" };
        if !Path::new(&boot_root).join(first).is_file() { return Err(format!("thiếu {first} trên phân vùng khởi động")); }
        for p in [&target, &boot] { volume::flush(&volume_of(p)?).map_err(|e| format!("ghi xuống đĩa: {e}"))?; }
        // Tháo hẳn khỏi Windows này: khởi động nhanh (Fast Startup) không còn giữ gì của ổ.
        for r in [&boot_root, &root] {
            if diskpart(&[format!("select volume {}", &r[..1]), "remove all dismount".into()]).is_err() { notes.push(format!("Chưa ngắt được ổ {} khỏi Windows này. Hãy tắt hẳn máy rồi mới tháo ổ.", &r[..2])); }
        }
        report("Đã cài xong", 1.0);
        Ok(notes)
    }
}

impl fmt::Display for Plan {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        writeln!(f, "SẼ XOÁ TOÀN BỘ ổ {} ({:.1} GB, số {}). {}", self.disk.disk.model, self.disk.disk.size as f64 / 1e9, self.disk.disk.serial, self.disk.contents())?;
        writeln!(f, "File cài: {} (bản số {}: {})", self.source.image.display(), self.index, self.edition)?;
        for n in &self.notes { writeln!(f, "CHÚ Ý: {n}")?; }
        write!(f, "Khởi động: {}. Driver: {}. Sau khi cài: {} phần mềm, {} tuỳ chỉnh, gỡ {} ứng dụng", if self.bios { "BIOS cũ" } else { "UEFI" }, self.extra.as_ref().map_or("không nạp".into(), |d| d.display().to_string()), self.chosen.apps.len() + self.chosen.office.len(), self.chosen.tweaks.len(), self.chosen.bloat.len())
    }
}

/// Xoá và chia lại cả ổ. Trả về (phân vùng khởi động, phân vùng Windows).
fn layout(number: u32, bios: bool) -> Step<(Partition, Partition)> {
    let select = format!("select disk {number}");
    let mine = || disk::partitions().into_iter().filter(|p| p.disk_number == number).collect::<Vec<_>>();
    // Ổ mới hoặc ổ nhân bản có thể đang tắt (offline) hay chỉ đọc. diskpart tự từ chối xoá ổ đang chạy Windows.
    diskpart(&[select.clone(), "online disk noerr".into(), "attributes disk clear readonly noerr".into(), "clean".into(), format!("convert {} noerr", if bios { "mbr" } else { "gpt" })])?;
    // Windows tự thêm một phân vùng MSR khi đổi sang GPT; bỏ đi để phân vùng khởi động đứng đầu.
    if !mine().is_empty() { diskpart(&[select.clone(), "select partition 1".into(), "delete partition override".into()])?; }
    if !mine().is_empty() { return Err("ổ vẫn còn phân vùng sau khi xoá".into()); }
    let mut lines = vec![select];
    lines.extend(if bios { ["create partition primary size=500", "format quick fs=ntfs label=\"System\"", "active", "create partition primary", "format quick fs=ntfs label=\"Windows\""].map(String::from).to_vec() }
        // 260 MB: đủ cho cả ổ có sector 4 KB.
        else { ["create partition efi size=260", "format quick fs=fat32 label=\"SYSTEM\"", "create partition msr size=16", "create partition primary", "format quick fs=ntfs label=\"Windows\""].map(String::from).to_vec() });
    diskpart(&lines)?;
    for _ in 0..20 {
        let now = mine();
        let boots: Vec<_> = now.iter().filter(|p| p.boots).collect();
        let big = now.iter().filter(|p| !p.boots).max_by_key(|p| p.reference.size);
        if let ([b], Some(w)) = (&boots[..], big) { if b.reference.id.is_mbr() == bios { return Ok(((*b).clone(), w.clone())); } }
        sleep(Duration::from_millis(500));
    }
    Err("không đọc lại được các phân vùng vừa tạo".into())
}

/// Chạy dism và báo tiến độ. Người dùng dừng thì tắt nó đi.
fn dism(label: &str, args: &[&str], ratio: fn(&str) -> Option<f32>, report: Report) -> Step {
    if !report(label, 0.0) { return Err(STOPPED.into()); }
    let log = std::env::temp_dir().join("caiwin-dism.log");
    let mut child = crate::hidden("dism.exe").arg("/English").args(args).arg(format!("/LogPath:{}", log.display())).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("dism: {e}"))?;
    let mut out = child.stdout.take().ok_or("dism: không đọc được đầu ra")?;
    let (mut buf, mut tail) = ([0u8; 512], String::new());
    while let Ok(n @ 1..) = out.read(&mut buf) {
        tail.push_str(&String::from_utf8_lossy(&buf[..n]));
        if !report(label, ratio(&tail).unwrap_or(0.0)) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(STOPPED.into());
        }
        if tail.len() > 2000 { tail = tail.chars().rev().take(500).collect::<Vec<_>>().into_iter().rev().collect(); }
    }
    let status = child.wait().map_err(|e| format!("dism: {e}"))?;
    if status.success() { return Ok(()); }
    let last: Vec<_> = tail.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    Err(format!("dism lỗi {}: {}", status.code().unwrap_or(-1), last[last.len().saturating_sub(2)..].join(" ")))
}
