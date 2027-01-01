//! Cài Windows lên một ổ khác ngay trong Windows đang chạy, để tháo ra lắp sang máy khác.
//! Xoá cả ổ đó. Không đụng tới ổ, mục khởi động và firmware của máy này.
//! Trong WinPE: cài cho chính máy này, lên cả ổ hoặc vào một phân vùng (--part, xem pe.rs).
use crate::{drivers::{self, Keep}, pe, prepare::{self, Opt, Report, STOPPED, Source, bundled, copy, file, partition_of, picked, run, write}, stage::{diskpart, letter_of, volume_of}, store};
use caiwin_core::{catalog::Catalog, disk::Partition, dism::{last_percent, package_ratio}, job::AFTER_DIR};
use caiwin_image::wim::Wim;
use caiwin_winsys::{disk::{self, Disk}, efi, machine, volume};
use std::{fmt, fs, io::Read, path::{Path, PathBuf}, process::Stdio, thread::sleep, time::Duration};

type Step<T = ()> = Result<T, String>;
const GB: u64 = 1 << 30;
/// MBR chỉ đánh địa chỉ được 2 TB.
const MBR_MAX: u64 = 2 << 40;

/// Một ổ cứng và lý do không được chọn. None: chọn được.
/// conflict: trên ổ có thứ đang dùng để cài. Trong WinPE vẫn cho bấm chọn để người dùng thấy lý do và cách xử lý, nhưng chưa cho cài.
pub struct Choice { pub disk: Disk, pub partitions: Vec<Partition>, pub locked: Option<String>, pub conflict: Option<String> }

/// Ổ chưa chia phân vùng nào (Windows có thể đã tạo sẵn phân vùng MSR 16 MB).
pub(crate) fn is_blank(partitions: &[Partition]) -> bool { !partitions.iter().any(|p| p.boots || p.reference.size > 32 << 20) }

/// "Ổ D: đang chứa bộ cài Windows".
pub(crate) fn conflict_text(p: &Partition, why: &str) -> String { format!("{} {why}", volume::find(p).and_then(|v| volume::letter(&v)).map_or("Một phân vùng".into(), |l| format!("Ổ {}", &l[..2]))) }

impl Choice {
    /// Người dùng nhận ra ổ qua các ký tự và dung lượng đang có trên đó.
    pub fn contents(&self) -> String {
        let shown: Vec<_> = self.partitions.iter().filter_map(|p| volume::letter(&volume::find(p)?)).map(|l| l[..2].to_owned()).collect();
        match (self.partitions.iter().any(|p| p.reference.size > 32 << 20), shown.is_empty()) { (false, _) => "Ổ trống".into(), (_, true) => "Có phân vùng, không có ký tự ổ".into(), _ => format!("Đang có {}", shown.join(" ")) }
    }
}

/// Phân vùng chứa file hoặc thư mục này. None: nằm trên mạng, hoặc trên RAM của WinPE.
fn partition_with(all: &[Partition], path: &Path) -> Step<Option<Partition>> {
    let real = path.canonicalize().map_err(|e| format!("không mở được {}: {e}", path.display()))?;
    let text = real.to_string_lossy().into_owned();
    if text.starts_with(r"\\?\UNC\") { return Ok(None); }
    let letter = text.trim_start_matches(r"\\?\").chars().next().filter(char::is_ascii_alphabetic).ok_or(format!("không rõ {} nằm ở ổ nào", path.display()))?.to_ascii_uppercase();
    if machine::is_winpe() && system_letter() == Some(letter) { return Ok(partition_of(all, letter).ok()); }
    partition_of(all, letter).map(Some)
}

fn system_letter() -> Option<char> { std::env::var("SystemDrive").ok()?.chars().next().map(|c| c.to_ascii_uppercase()) }

/// Các phân vùng đang được dùng cho chính việc cài, không được xoá.
pub(crate) fn busy(all: &[Partition], opt: &Opt) -> Step<Vec<(Partition, &'static str)>> {
    let mut used = Vec::new();
    if machine::is_winpe() { if let Some(p) = system_letter().and_then(|l| partition_of(all, l).ok()) { used.push((p, "đang chạy WinPE")); } }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Some(p) = partition_with(all, &exe)? { used.push((p, "đang chứa chương trình caiwin.net")); }
    for (key, why) in [("iso", "đang chứa bộ cài Windows"), ("image", "đang chứa bộ cài Windows"), ("driver-dir", "đang chứa thư mục driver"), ("restore", "đang chứa bản sao lưu"), ("save-to", "là nơi lưu bản sao lưu")] {
        if let Some(path) = opt.get(key).filter(|p| !p.is_empty()) { if let Some(p) = partition_with(all, Path::new(path))? { used.push((p, why)); } }
    }
    Ok(used)
}

/// Mọi ổ cứng, kèm lý do khoá. Không xác định được Windows đang chạy ở đâu thì báo lỗi, không cho chọn ổ nào.
pub fn disks(opt: &Opt) -> Step<Vec<Choice>> {
    let (all, pe) = (disk::partitions(), machine::is_winpe());
    let mut used: Vec<(u32, &str)> = Vec::new();
    // Trong WinPE, Windows cũ không chạy nên ổ nào cũng xoá được.
    if !pe {
        used.push((partition_of(&all, system_letter().ok_or("không rõ ổ Windows đang chạy")?)?.disk_number, "đang chạy Windows của máy này"));
        if let Some(now) = machine::system_device() {
            let boot = all.iter().find(|p| volume::find(p).and_then(|v| volume::device(&v)).is_some_and(|d| d.eq_ignore_ascii_case(&now)));
            used.push((boot.ok_or("không rõ máy này khởi động từ ổ nào")?.disk_number, "chứa file khởi động của máy này"));
        }
    }
    let busy = busy(&all, opt)?;
    if !pe { used.extend(busy.iter().map(|(p, why)| (p.disk_number, *why))); }
    if let Some(l) = prepare::pending().filter(|_| !pe) { used.push((partition_of(&all, l)?.disk_number, "đang chứa file của lần cài lại chưa chạy")); }
    Ok(disk::disks().into_iter().map(|d| {
        let locked = used.iter().find(|(n, _)| *n == d.number).map(|(_, why)| *why).or(if pe { pe::disk_problem(&d) } else { None })
            .or(d.removable.then_some("là USB nhỏ hoặc thẻ nhớ")).or(d.dynamic.then_some("là đĩa động, có thể dính với ổ khác"))
            .or((d.size < 32 * GB).then_some("nhỏ hơn 32 GB")).map(String::from);
        let conflict = busy.iter().find(|(p, _)| pe && p.disk_number == d.number).map(|(p, why)| conflict_text(p, why));
        Choice { conflict, partitions: all.iter().filter(|p| p.disk_number == d.number).cloned().collect(), disk: d, locked }
    }).collect())
}

/// Ổ đã chọn, còn nguyên như lúc người dùng xem và không bị khoá.
fn chosen_disk(opt: &Opt, id: &str) -> Step<Choice> {
    let mut same: Vec<_> = disks(opt)?.into_iter().filter(|c| c.disk.id() == id).collect();
    let (Some(c), true) = (same.pop(), same.is_empty()) else { return Err("không thấy ổ đã chọn, hoặc ổ vừa bị rút ra cắm lại. Hãy chọn lại ổ".into()) };
    match (&c.locked, &c.conflict) {
        (Some(why), _) => Err(format!("ổ {} {why}", c.disk.model)),
        (_, Some(why)) => Err(format!("{why}, mà xoá cả ổ thì mất luôn. Hãy chuyển sang USB hoặc ổ cứng khác rồi chọn lại, hoặc dùng kiểu \"Cài vào một phân vùng\" để chỉ xoá phân vùng Windows")),
        _ => Ok(c),
    }
}

/// Nơi cài.
pub enum Place { Disk(Choice), Part { disk: Disk, place: Box<pe::Place>, boot: Partition } }

impl Place {
    fn new(opt: &Opt) -> Step<Self> {
        let Some(part) = opt.get("part") else { return chosen_disk(opt, opt.get("disk").filter(|d| !d.is_empty()).ok_or("thiếu --disk")?).map(Self::Disk) };
        if let Some(id) = part.strip_prefix(pe::BLANK) {
            let c = chosen_disk(opt, id)?;
            return if is_blank(&c.partitions) { Ok(Self::Disk(c)) } else { Err("ổ đã chọn không còn trắng. Hãy chọn lại".into()) };
        }
        let (disk, place) = pe::chosen(opt)?;
        let boot = pe::boot_for(&place.partition)?;
        Ok(Self::Part { disk, place: Box::new(place), boot })
    }
    pub fn disk(&self) -> &Disk { match self { Self::Disk(c) => &c.disk, Self::Part { disk, .. } => disk } }
    fn size(&self) -> u64 { match self { Self::Disk(c) => c.disk.size, Self::Part { place, .. } => place.partition.reference.size } }
    fn wipes(&self, p: &Partition) -> bool { match self { Self::Disk(c) => p.disk_number == c.disk.number, Self::Part { place, .. } => p.reference == place.partition.reference } }
    fn name(&self) -> String { match self { Self::Disk(c) => format!("Ổ {}", c.disk.model), Self::Part { place, .. } => place.letter.map_or("Phân vùng đã chọn".into(), |l| format!("Ổ {l}:")) } }
}

pub struct Plan {
    opt: Opt, place: Place, pe: bool,
    /// Driver lấy lại từ Windows cũ sắp bị xoá. Chỉ có trong WinPE.
    keep: Keep, old: Vec<(PathBuf, u64)>, source: Source, index: u32, edition: String, bios: bool,
    unattend: Option<PathBuf>, extra: Option<PathBuf>, chosen: Catalog, notes: Vec<String>,
}

impl Plan {
    pub fn new(opt: &Opt) -> Step<Self> {
        let pe = machine::is_winpe();
        if pe { pe::check_tools()?; }
        let place = Place::new(opt)?;
        let bios = match (&place, opt.get("boot").map(String::as_str)) {
            (Place::Part { boot, .. }, _) => boot.reference.id.is_mbr(),
            (_, None) => pe && machine::is_bios(), (_, Some("uefi")) => false, (_, Some("bios")) => true, _ => return Err("--boot phải là uefi hoặc bios".into())
        };
        let source = Source::new(opt)?;
        let index = opt.get("index").and_then(|v| v.parse().ok()).filter(|&n| n > 0).ok_or("--index phải là số từ 1")?;
        let image = Wim::open(&source.image)?.images()?.into_iter().find(|i| i.index == index).ok_or(format!("bộ cài không có bản số {index}"))?;
        if image.arch != "9" { return Err("chỉ hỗ trợ Windows x64".into()); }
        if image.setup { return Err(format!("image số {index} không phải Windows để cài")); }
        if let Some(e) = prepare::cpu_problem(&image.build).filter(|_| pe) { return Err(e); }
        let unattend = opt.contains_key("unattend").then(|| file(opt, "unattend")).transpose()?;
        let extra = opt.get("driver-dir").map(PathBuf::from);
        if let Some(d) = &extra { drivers::check_extra(d, Path::new(""))?; }
        let chosen = picked(opt)?;
        if !chosen.is_empty() { bundled("caiwin.exe")?; }
        let keep = if pe { Keep::parse(opt.get("drivers").map_or("all", String::as_str))? } else { Keep::None };
        let old = match pe::windows_on(place.disk().number, match &place { Place::Part { place, .. } => Some(&place.partition), Place::Disk(_) => None }) { Some(w) if keep != Keep::None => drivers::offline(&w, keep)?, _ => Vec::new() };
        let kept: u64 = old.iter().map(|(_, n)| n).sum();
        if kept > 0 { pe::work_dir(opt, kept, |p| place.wipes(p))?; }
        // Dữ liệu khôi phục cũng phải vừa.
        let back = match opt.get("restore") { Some(d) => crate::backup::open(Path::new(d))?.items.iter().filter(|i| !i.by_hand).map(|i| i.bytes).sum(), None => 0 };
        let need = image.bytes + 10 * GB + back + store::size(&chosen)?.0 + kept + extra.as_deref().map_or(Ok(0), drivers::size)?;
        if need > place.size() { return Err(format!("{} quá nhỏ, cần ít nhất {:.0} GB", place.name(), need as f64 / 1e9)); }
        if bios && matches!(place, Place::Disk(_)) && place.size() > MBR_MAX { return Err("máy BIOS đời cũ không khởi động được từ ổ lớn hơn 2 TB theo cách này. Hãy chọn UEFI hoặc dùng ổ nhỏ hơn".into()); }
        let mut notes = Vec::new();
        let build = image.build.parse::<u32>().unwrap_or(0);
        if bios && build >= 22000 { notes.push("Microsoft không hỗ trợ Windows 11 trên máy BIOS đời cũ, nên dùng Windows 10.".into()); }
        if bios && build >= 26100 { notes.push("Máy nhận ổ phải có CPU hỗ trợ SSE4.2, máy quá cũ sẽ không khởi động được bản Windows này.".into()); }
        let locked = |p: &Partition| disk::is_bitlocker(p).unwrap_or(false);
        let all = disk::partitions();
        if let Some(d) = opt.get("restore") { if partition_with(&all, Path::new(d))?.is_none_or(|p| locked(&p)) { return Err("bản sao lưu phải nằm trên ổ cắm vào máy này và không bật BitLocker, không thì Windows mới không tự mở được".into()); } }
        if all.iter().any(|p| place.wipes(p) && locked(p)) { notes.push(format!("{} đang có dữ liệu mã hoá BitLocker, xoá rồi không lấy lại được.", place.name())); }
        if pe {
            for p in all.iter().filter(|p| !place.wipes(p) && locked(p)) {
                let l = volume::find(p).and_then(|v| volume::letter(&v)).map_or("Một phân vùng khác".into(), |l| format!("Ổ {}", &l[..2]));
                notes.push(format!("{l} đang mã hoá BitLocker. Cài xong phải có mã khôi phục 48 số mới mở được, hãy chắc chắn bạn có mã đó."));
            }
            if bios != machine::is_bios() {
                notes.push(if matches!(place, Place::Disk(_)) { format!("Bạn chọn khởi động kiểu {}, khác với kiểu WinPE đang chạy. Cài xong phải đặt máy khởi động đúng kiểu này.", if bios { "BIOS (Legacy)" } else { "UEFI" }) }
                    else if bios { "Ổ này khởi động kiểu BIOS (Legacy), còn WinPE đang chạy kiểu UEFI. Nếu máy không bật được CSM/Legacy thì hãy chọn kiểu \"Cài lên cả ổ\".".into() }
                    else { "Ổ này khởi động kiểu UEFI, còn WinPE đang chạy kiểu BIOS (Legacy). Cài xong phải để máy khởi động kiểu UEFI.".into() });
            }
            if matches!(place, Place::Disk(_)) && all.iter().any(|p| p.boots && p.disk_number != place.disk().number && !disk::is_external(p.disk_number)) {
                notes.push(if bios { "Trong máy còn ổ khác khởi động được. Cài xong hãy vào BIOS, đặt ổ này lên đầu thứ tự khởi động." } else { "Trong máy còn ổ khác khởi động được. Cài xong máy tự vào Windows mới, muốn vào Windows ở ổ kia thì chọn trong menu khởi động của máy." }.into());
            }
            if let Place::Part { disk, boot, .. } = &place { if boot.disk_number != disk.number { notes.push("File khởi động nằm ở ổ cứng khác trong máy, sau này không được tháo ổ đó ra.".into()); } }
        }
        Ok(Self { opt: opt.clone(), edition: format!("{} build {}", image.name, image.build), place, pe, keep, old, source, index, bios, unattend, extra, chosen, notes })
    }

    pub fn place(&self) -> &Place { &self.place }
    /// Driver lấy lại từ Windows cũ: số gói và dung lượng.
    pub fn old_drivers(&self) -> (usize, u64) { (self.old.len(), self.old.iter().map(|(_, n)| n).sum()) }
    pub fn edition(&self) -> &str { &self.edition }
    pub fn chosen(&self) -> &Catalog { &self.chosen }
    pub fn notes(&self) -> &[String] { &self.notes }

    /// Trả về những điều cần báo thêm. Lỗi hoặc dừng giữa chừng: ổ đó chưa dùng được, làm lại từ đầu là xong.
    pub fn execute(&self, report: Report) -> Step<Vec<String>> {
        let _awake = machine::stay_awake();
        // Tải trước khi xoá: thiếu mạng thì ổ còn nguyên.
        store::ensure(&self.chosen, report)?;
        let mut kept = None;
        if self.pe {
            // Xoá xong là không còn Windows nào để quay lại, nên bộ cài phải tốt.
            store::check_windows(Path::new(self.opt.get("iso").or(self.opt.get("image")).ok_or("thiếu --iso")?), report)?;
            if !self.old.is_empty() {
                let dir = pe::work_dir(&self.opt, self.old_drivers().1, |p| self.place.wipes(p))?;
                kept = Some(dir.clone());
                if let Err(e) = drivers::copy_offline(&self.old, &dir.join("driver"), report) { let _ = drivers::clean(&dir); return Err(e); }
            }
        }
        let result = self.wipe(kept.as_deref().map(|d| d.join("driver")).as_deref(), report);
        // Cài hỏng thì giữ lại driver: Windows cũ không còn, lần cài lại sau có thể cần.
        if let (Some(d), Ok(_)) = (&kept, &result) { let _ = drivers::clean(d); }
        result.map_err(|(wiped, e)| match (wiped, &kept) {
            (false, k) => { if let Some(d) = k { let _ = drivers::clean(d); } e }
            (true, k) => format!("{e}. {} đã bị xoá nhưng chưa cài xong, chưa dùng được. {}{}", self.place.name(), if self.pe { "Đừng khởi động lại, hãy bấm cài lại ngay trong WinPE." } else { "Hãy cài lại lên ổ này. Máy đang chạy không bị ảnh hưởng." },
                k.as_ref().map_or(String::new(), |d| format!(" Driver của Windows cũ còn ở {}, lần cài lại hãy bấm \"Thêm driver từ thư mục\" và chọn thư mục đó.", d.display()))),
        })
    }

    /// Lỗi kèm theo: đã xoá gì chưa.
    fn wipe(&self, kept: Option<&Path>, report: Report) -> Result<Vec<String>, (bool, String)> {
        let before = |e| (false, e);
        if !report("Đang chia lại ổ", 0.0) { return Err(before(STOPPED.into())); }
        // Đọc lại ngay trước khi xoá: ổ có thể vừa bị rút ra, số thứ tự có thể đã đổi.
        let (stages, boot, target) = match Place::new(&self.opt).map_err(before)? {
            Place::Disk(c) => {
                let stages = if self.pe { pe::waiting(c.disk.number) } else { Vec::new() };
                let (boot, target) = layout(c.disk.number, self.bios).map_err(|e| (true, e))?;
                (stages, boot, target)
            }
            Place::Part { place, boot, .. } => {
                let stages = pe::waiting(boot.disk_number);
                format(&place.partition)?;
                (stages, boot, place.partition)
            }
        };
        self.fill(boot, target, &stages, kept, report).map_err(|e| (true, e))
    }

    fn fill(&self, boot: Partition, target: Partition, stages: &[PathBuf], kept: Option<&Path>, report: Report) -> Step<Vec<String>> {
        let boot_root = format!("{}:\\", letter_of(&boot)?);
        let root = format!("{}:\\", letter_of(&target)?);
        // Ký tự ổ vừa gắn phải đúng là của phân vùng vừa tạo.
        for (r, p) in [(&boot_root, &boot), (&root, &target)] {
            let v = volume::from_letter(r.chars().next().unwrap_or(' ')).map_err(|e| format!("ổ {r} {e}"))?;
            if !volume::is_on(&v, p) { return Err(format!("ký tự ổ {r} không khớp phân vùng vừa tạo")); }
        }
        dism("Đang cài Windows", &["/Apply-Image", &format!("/ImageFile:{}", self.source.image.display()), &format!("/Index:{}", self.index), &format!("/ApplyDir:{root}")], |t| last_percent(t).map(|p| p / 100.0), report)?;
        let mut notes = Vec::new();
        // DISM cần chỗ giải nén; RAM của WinPE thường chỉ có 32 MB.
        let scratch = format!("/ScratchDir:{root}Windows\\Temp");
        for d in kept.into_iter().chain(self.extra.as_deref()) {
            // Một gói hỏng không được làm hỏng cả lần cài, nhưng phải nói cho người dùng biết.
            let mut args = vec![format!("/Image:{root}"), "/Add-Driver".into(), format!("/Driver:{}", d.display()), "/Recurse".into()];
            if self.pe { args.push(scratch.clone()); }
            match dism("Đang nạp driver", &args.iter().map(String::as_str).collect::<Vec<_>>(), package_ratio, report) {
                Err(e) if e == STOPPED => return Err(e),
                Err(e) => notes.push(format!("Có driver không nạp được ({e}). Windows mới có thể thiếu driver.")),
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
            write(&after.join("caiwin.log"), format!("[caiwin] {} {} {}\r\n", if self.pe { "cai-trong-winpe" } else { "cai-len-o-khac" }, self.edition, caiwin_core::BUILD).as_bytes())?;
        }
        // Khởi động ghi sau cùng: ổ làm dở thì không máy nào khởi động vào được.
        if !report("Đang tạo khởi động", 1.0) { return Err(STOPPED.into()); }
        let windows = PathBuf::from(format!("{root}Windows"));
        if self.pe {
            let bcd = matches!(self.place, Place::Part { .. }).then(|| format!("{boot_root}{}\\BCD", if self.bios { "Boot" } else { "EFI\\Microsoft\\Boot" }));
            pe::retire(stages, bcd.as_deref())?;
        }
        // Dùng bcdboot của chính Windows vừa cài: bản mới hơn (trong WinPE, trong Windows đang chạy) có thể đòi file khởi động ký năm 2023 mà bộ cài cũ không có.
        let source = format!("{root}Windows");
        let args = [&*source, "/s", boot_root.trim_end_matches('\\'), "/f", if self.bios { "BIOS" } else { "UEFI" }];
        run(&windows.join("System32\\bcdboot.exe").to_string_lossy(), &args).or_else(|first| run("bcdboot.exe", &args).map_err(|e| format!("{first}. {e}")))?;
        if self.bios {
            let mut args = vec!["/nt60", boot_root.trim_end_matches('\\'), "/force"];
            // Giữ nguyên mã khởi động của đĩa khi chỉ thay một phân vùng.
            if matches!(self.place, Place::Disk(_)) { args.push("/mbr"); }
            run(&pe::tool("bootsect.exe", &windows), &args)?;
        }
        // Máy khác chưa có mục khởi động nào cho ổ này, nên phải có file ở đường dẫn mặc định.
        let first = if self.bios { "bootmgr" } else { "EFI\\Boot\\bootx64.efi" };
        if !Path::new(&boot_root).join(first).is_file() { return Err(format!("thiếu {first} trên phân vùng khởi động")); }
        for p in [&target, &boot] { volume::flush(&volume_of(p)?).map_err(|e| format!("ghi xuống đĩa: {e}"))?; }
        if self.pe {
            // bcdboot /s không ghi gì vào bo mạch chủ: còn Windows ở ổ khác thì máy vẫn vào Windows đó.
            if !self.bios && !machine::is_bios() { if let Err(e) = efi::boot_first(&boot) { notes.push(format!("Chưa đặt được Windows mới khởi động đầu tiên ({e}). Nếu máy vào Windows khác, hãy vào BIOS đặt ổ {} lên đầu.", self.place.disk().model)); } }
            report("Đã cài xong", 1.0); return Ok(notes);
        }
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
        let d = self.place.disk();
        match &self.place {
            Place::Disk(c) => writeln!(f, "SẼ XOÁ TOÀN BỘ ổ {} ({:.1} GB, số {}). {}", d.model, d.size as f64 / 1e9, d.serial, c.contents())?,
            Place::Part { place, .. } => writeln!(f, "SẼ XOÁ {} ({:.1} GB) trên ổ {}. Các phân vùng khác giữ nguyên", self.place.name(), place.partition.reference.size as f64 / 1e9, d.model)?,
        }
        writeln!(f, "File cài: {} (bản số {}: {})", self.source.image.display(), self.index, self.edition)?;
        for n in &self.notes { writeln!(f, "CHÚ Ý: {n}")?; }
        if self.pe { writeln!(f, "Driver của Windows cũ: {}, {} gói, {} MB", self.keep.label(), self.old.len(), self.old_drivers().1 >> 20)?; }
        write!(f, "Khởi động: {}. Driver thêm: {}. Sau khi cài: {} phần mềm, {} tuỳ chỉnh, gỡ {} ứng dụng, khôi phục {} mục", if self.bios { "BIOS cũ" } else { "UEFI" }, self.extra.as_ref().map_or("không nạp".into(), |d| d.display().to_string()), self.chosen.apps.len() + self.chosen.office.len(), self.chosen.tweaks.len(), self.chosen.bloat.len(), self.chosen.restore.as_ref().map_or(0, |r| r.items.len()))
    }
}

/// Xoá sạch một phân vùng. Lỗi kèm theo: dữ liệu cũ đã mất chưa.
fn format(p: &Partition) -> Result<(), (bool, String)> {
    let l = letter_of(p).map_err(|e| (false, e))?;
    if !volume::from_letter(l).is_ok_and(|v| volume::is_on(&v, p)) { return Err((false, format!("ký tự ổ {l}: không khớp phân vùng đã chọn"))); }
    pe::lock_again(p, l).map_err(|e| (false, e))?;
    let files = || fs::read_dir(format!("{l}:\\")).map(|d| d.flatten().map(|e| e.file_name()).collect::<Vec<_>>()).ok();
    let before = files();
    diskpart(&[format!("select volume {l}"), "format fs=ntfs quick label=\"Windows\" override".into()])
        .map_err(|e| format!("không xoá được ổ {l}:, có thể WinPE đang dùng ổ này. Hãy đóng các chương trình khác rồi thử lại ({e})")).map_err(|e| (files() != before, e))?;
    if disk::is_bitlocker(p).unwrap_or(false) { return Err((true, format!("ổ {l}: vẫn còn mã hoá BitLocker sau khi xoá. Hãy chọn \"Cài lên cả ổ\""))); }
    Ok(())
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
