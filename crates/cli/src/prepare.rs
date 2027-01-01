use crate::{backup, bitlocker, drivers::{self, Keep}, stage::{self, Created}, store};
use caiwin_core::{catalog::{CHOSEN_FILE, Catalog, Install, PAYLOAD_DIR}, disk::{Partition, PartitionRef, locate}, drive::Drive, job::{AFTER_DIR, DriveLetter, Image, JOB_VERSION, Job, Phase, STAGE_DIR, State, TempStage}};
use caiwin_image::{iso::Iso, wim::Wim};
use caiwin_winsys::{disk, machine, volume};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fmt, fs::{self, File}, io::{Read, Write}, os::windows::fs::OpenOptionsExt, path::{Path, PathBuf}, time::SystemTime};

/// wpeinit nhận thiết bị trước, rồi mới tới chương trình của ta.
const WINPESHL: &str = "[LaunchApps]\r\n%SYSTEMROOT%\\System32\\wpeinit.exe\r\n%SYSTEMDRIVE%\\caiwin\\pe-agent.exe\r\n";

/// Dư ra cho NTFS và nhật ký khi tạo phân vùng tạm.
const SPARE: u64 = 1 << 30;

pub type Opt = HashMap<String, String>;
pub(crate) const STOPPED: &str = "đã dừng theo yêu cầu";

type Step<T = ()> = Result<T, String>;

pub struct Plan {
    target_letter: char,
    /// None: tạo vùng tạm bằng cách thu nhỏ ổ cài.
    stage_letter: Option<char>,
    /// Giữ lại ổ cài đặt vừa tạo sau khi cài xong.
    keep_stage: bool,
    /// Bộ cài nằm trên ổ sẽ bị xoá: phải báo người dùng.
    source_lost: bool,
    target: Partition,
    /// EFI, hoặc phân vùng active của máy BIOS cũ (có thể chính là ổ cài).
    boot: Partition,
    source: Source, index: u32, edition: String, agent: PathBuf, unattend: Option<PathBuf>,
    keep: Keep, extra: Option<PathBuf>,
    need: u64, files: u64, free: u64,
    /// Phần mềm, tuỳ chỉnh, ứng dụng rác đã chọn ở Tab 3, và dung lượng ước tính của bộ cài.
    chosen: Catalog, payload: u64,
    /// Điều người dùng cần biết về BitLocker.
    bitlocker: Vec<String>,
}

/// --pick: các mã trong danh mục, cách nhau bằng dấu phẩy.
pub(crate) fn picked(opt: &Opt) -> Step<Catalog> {
    let mut c = picked_items(opt)?;
    if let Some(dir) = opt.get("restore") {
        // Tab 1 đã nạp lại mọi driver thì không nạp lần nữa.
        let r = backup::reference(Path::new(dir), opt.get("drivers").is_some_and(|d| d != "all"))?;
        if !r.items.is_empty() { c.version = caiwin_core::catalog::VERSION; c.restore = Some(r); }
    }
    Ok(c)
}

fn picked_items(opt: &Opt) -> Step<Catalog> {
    match opt.get("pick").filter(|p| !p.is_empty()) { None => Ok(Catalog::default()), Some(p) => store::catalog()?.pick(&p.split(',').collect::<Vec<_>>()) }
}

fn letter(opt: &Opt, key: &str) -> Step<char> {
    let v = opt.get(key).ok_or(format!("thiếu --{key}"))?;
    match v.trim_end_matches([':', '\\']).chars().collect::<Vec<_>>()[..] {
        [c] if c.is_ascii_alphabetic() => Ok(c.to_ascii_uppercase()),
        _ => Err(format!("--{key} phải là một ký tự ổ")),
    }
}

pub(crate) fn file(opt: &Opt, key: &str) -> Step<PathBuf> {
    let p = PathBuf::from(opt.get(key).ok_or(format!("thiếu --{key}"))?);
    if p.is_file() { Ok(p) } else { Err(format!("không thấy file {}", p.display())) }
}

/// Nguồn cài: ISO đang gắn, hoặc các file đã tách sẵn.
pub(crate) struct Source { pub image: PathBuf, boot: Boot, _iso: Option<Iso> }

/// Phần khởi động của bộ cài.
pub(crate) enum Boot {
    Files { pe: PathBuf, sdi: PathBuf, sxs: Option<PathBuf> },
    /// File .esd của Microsoft: mọi thứ nằm chung. pe, media: số thứ tự image.
    Inside { pe: u32, media: u32 },
}
/// boot.wim tách từ file .esd, ước tính dư.
const INSIDE_BOOT: u64 = 900 << 20;

impl Source {
    pub fn new(opt: &Opt) -> Step<Self> {
        if !opt.contains_key("iso") { return Ok(Self { image: file(opt, "image")?, boot: Boot::Files { pe: file(opt, "pe")?, sdi: file(opt, "sdi")?, sxs: None }, _iso: None }); }
        let path = file(opt, "iso")?;
        // Trong WinPE không cần phần khởi động của bộ cài: file install.wim hoặc install.esd lấy riêng ra cũng dùng được.
        let alone = |path: &Path| Self { image: path.to_owned(), boot: Boot::Files { pe: PathBuf::new(), sdi: PathBuf::new(), sxs: Some(path.with_file_name("sxs")).filter(|p| p.is_dir()) }, _iso: None };
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wim")) { return if machine::is_winpe() { Ok(alone(&path)) } else { Err("trong Windows hãy chọn file ISO, không chọn file .wim".into()) }; }
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("esd")) {
            let all = Wim::open(&path)?.images()?;
            // Ba image đầu: file của bộ cài, WinPE, WinPE kèm trình cài. Dùng image WinPE cuối, giống image khởi động trong boot.wim của ISO.
            let pe = all.iter().rfind(|i| i.setup && !i.build.is_empty()).map(|i| i.index);
            let media = all.iter().find(|i| i.setup && i.build.is_empty()).map(|i| i.index);
            let (Some(pe), Some(media)) = (pe, media) else { return if machine::is_winpe() { Ok(alone(&path)) } else { Err("file .esd này không kèm phần khởi động. Hãy dùng file ISO, hoặc tải bằng nút Tải về".into()) } };
            return Ok(Self { image: path, boot: Boot::Inside { pe, media }, _iso: None });
        }
        let iso = Iso::open(&path).map_err(|e| format!("gắn ISO: {e}"))?;
        let root = PathBuf::from(&iso.root);
        let image = ["install.wim", "install.esd"].map(|f| root.join("sources").join(f)).into_iter().find(|p| p.is_file())
            .ok_or("ISO không có install.wim hoặc install.esd")?;
        let (pe, sdi) = (root.join("sources\\boot.wim"), root.join("boot\\boot.sdi"));
        if !pe.is_file() || !sdi.is_file() { return Err("ISO thiếu boot.wim hoặc boot.sdi".into()); }
        Ok(Self { image, boot: Boot::Files { pe, sdi, sxs: Some(root.join("sources\\sxs")) }, _iso: Some(iso) })
    }

    /// Dung lượng file cài và file khởi động.
    fn bytes(&self, size: impl Fn(&PathBuf) -> u64) -> u64 {
        size(&self.image) + match &self.boot { Boot::Files { pe, sdi, .. } => size(pe) + size(sdi), Boot::Inside { .. } => INSIDE_BOOT }
    }

    /// Đặt boot.wim và boot.sdi vào vùng tạm.
    fn boot_to(&self, dir: &Path) -> Step {
        let (wim, sdi_to) = (dir.join("boot.wim"), dir.join("boot.sdi"));
        match &self.boot {
            Boot::Files { pe, sdi, .. } => { copy(pe, &wim)?; copy(sdi, &sdi_to)?; }
            Boot::Inside { pe, media } => { let w = Wim::open(&self.image)?; remove(&wim)?; w.export_boot(*pe, &wim)?; remove(&sdi_to)?; w.extract(*media, "\\boot\\boot.sdi", dir)?; }
        }
        Ok(())
    }

    /// Đặt phần mềm và các mục đã chọn cho Windows mới vào `dir`. Trả về false nếu không chọn gì.
    pub fn after_to(&self, chosen: &Catalog, dir: &Path, report: Report) -> Step<bool> {
        remove(&dir.join(CHOSEN_FILE))?;
        if chosen.is_empty() { return Ok(false); }
        let inside = dir.join("sxs-tam");
        let sxs = match &self.boot {
            Boot::Files { sxs, .. } => sxs.clone(),
            Boot::Inside { media, .. } => {
                drivers::clean(&inside)?;
                if chosen.apps.iter().any(|a| a.install == Install::Netfx3) { fs::create_dir_all(&inside).map_err(|e| e.to_string())?; Wim::open(&self.image)?.extract(*media, "\\sources\\sxs", &inside)?; }
                Some(inside.join("sxs"))
            }
        };
        store::copy(chosen, &dir.join(PAYLOAD_DIR), sxs.as_deref(), report)?;
        drivers::clean(&inside)?;
        copy(&bundled("caiwin.exe")?, &dir.join("caiwin.exe"))?;
        write(&dir.join(CHOSEN_FILE), &serde_json::to_vec_pretty(chosen).map_err(|e| e.to_string())?)?;
        Ok(true)
    }
}

/// Windows 11 24H2 trở đi không khởi động được trên CPU không có SSE4.2.
pub(crate) fn cpu_problem(build: &str) -> Option<String> { cpu_check(build, std::is_x86_feature_detected!("sse4.2") && std::is_x86_feature_detected!("popcnt")) }
fn cpu_check(build: &str, sse42: bool) -> Option<String> {
    (!sse42 && build.parse::<u32>().is_ok_and(|b| b >= 26100)).then(|| "CPU máy này quá cũ (không có SSE4.2), bản Windows này cài xong sẽ không khởi động được. Hãy chọn Windows 10".into())
}

pub use caiwin_image::wim::ImageInfo;

/// Các bản Windows trong bộ cài.
pub fn images(opt: &Opt) -> Step<Vec<ImageInfo>> {
    let iso;
    let image = if opt.contains_key("iso") { iso = Source::new(opt)?; iso.image.clone() } else { file(opt, "image")? };
    Ok(Wim::open(&image)?.images()?.into_iter().filter(|i| !i.setup).collect())
}

/// Tên các ứng dụng Store kèm sẵn trong một bản Windows, ví dụ Microsoft.BingNews.
pub fn packages(opt: &Opt, index: u32) -> Step<Vec<String>> {
    let source = Source::new(opt)?;
    let mut all: Vec<_> = Wim::open(&source.image)?.list(index, "\\Program Files\\WindowsApps")?.iter().filter_map(|n| n.split_once('_')).map(|(n, _)| n.to_lowercase()).collect();
    all.sort();
    all.dedup();
    Ok(all)
}

/// Báo bước đang làm và tỉ lệ 0..1. Trả về false để dừng; mọi thứ đã tạo sẽ được dọn.
pub type Report<'a> = &'a dyn Fn(&str, f32) -> bool;

/// File đi kèm, nằm cạnh chương trình.
pub(crate) fn bundled(name: &str) -> Step<PathBuf> {
    let p = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(name);
    if !p.is_file() { return Err(format!("thiếu {name} cạnh chương trình")); }
    // WinPE chạy pe-agent của bản khác thì không đọc được kế hoạch, và chỉ báo lỗi sau khi máy đã khởi động lại.
    if name.ends_with(".exe") && !caiwin_core::same_build(&fs::read(&p).map_err(|e| format!("đọc {name}: {e}"))?) {
        return Err(format!("{} khác bản với chương trình đang chạy. Hãy chép lại cả thư mục caiwin.net", p.display()));
    }
    Ok(p)
}

pub(crate) fn partition_of(all: &[Partition], letter: char) -> Step<Partition> {
    let v = volume::from_letter(letter).map_err(|e| format!("ổ {letter}: {e}"))?;
    all.iter().find(|p| volume::is_on(&v, p)).cloned().ok_or(format!("ổ {letter}: không nằm trọn trên một phân vùng thường"))
}

/// Phân vùng mà Windows đang chạy dùng để khởi động. Phải nằm trên đĩa cài, vì WinPE và Windows mới đều khởi động từ đó.
fn boot_partition(all: &[Partition], target: &Partition) -> Step<Partition> {
    let mbr = target.reference.id.is_mbr();
    match (machine::is_bios(), mbr) {
        (true, false) => return Err("máy khởi động kiểu BIOS cũ (Legacy) nhưng đĩa cài là GPT, Windows cài lên sẽ không khởi động được".into()),
        (false, true) => return Err("máy khởi động kiểu UEFI nhưng đĩa cài là MBR, Windows cài lên sẽ không khởi động được".into()),
        _ => {}
    }
    let found: Vec<_> = all.iter().filter(|p| p.boots && p.disk_number == target.disk_number).collect();
    let [boot] = found[..] else { return Err(format!("đĩa cài cần đúng 1 phân vùng {}, tìm thấy {}", if mbr { "khởi động (active)" } else { "EFI" }, found.len())); };
    let device = volume::find(boot).and_then(|v| volume::device(&v));
    if let (Some(now), Some(have)) = (machine::system_device(), device) {
        if !now.eq_ignore_ascii_case(&have) { return Err("file khởi động của máy nằm trên đĩa khác với đĩa cài. Hãy rút bớt đĩa hoặc chọn đúng ổ Windows đang chạy".into()); }
    }
    Ok(boot.clone())
}

pub fn on_drive(path: &Path, letter: char) -> bool {
    path.to_string_lossy().trim_start_matches(r"\\?\").to_ascii_uppercase().starts_with(&format!("{letter}:"))
}

fn drive(all: &[Partition], letter: char, target: char) -> Step<Drive> {
    let p = partition_of(all, letter)?;
    let root = format!("{letter}:\\");
    let bitlocker = disk::is_bitlocker(&p).map_err(|e| format!("đọc ổ {letter}: {e} (cần quyền quản trị)"))?;
    // Ổ BitLocker đang khoá không đọc được hệ thống file; vẫn phải hiện ra kèm lý do.
    let (fs, read_only) = volume::file_system(&root).unwrap_or_default();
    Ok(Drive { letter, target: letter == target, external: disk::is_external(p.disk_number), ntfs: fs == "NTFS", read_only, bitlocker, free: volume::free_bytes(&root).unwrap_or(0) })
}

/// Các ổ có ký tự, kèm lý do nếu không chứa được file cài.
pub fn drives(opt: &Opt) -> Step<Vec<Drive>> {
    let target = letter(opt, "target")?;
    let all = disk::partitions();
    // Ổ CD, ổ mạng, đĩa động: không nằm trên phân vùng thường nên bị bỏ qua.
    Ok(('A'..='Z').filter(|&l| volume::from_letter(l).is_ok()).filter_map(|l| drive(&all, l, target).ok()).collect())
}

impl Plan {
    pub fn new(opt: &Opt) -> Step<Self> {
        let target_letter = letter(opt, "target")?;
        let stage_letter = if opt.get("stage").is_some_and(|s| s == "new") { None } else { Some(letter(opt, "stage")?) };
        let keep_stage = match opt.get("keep-stage").map(String::as_str) { None | Some("no") => false, Some("yes") if stage_letter.is_none() => true, _ => return Err("--keep-stage yes chỉ dùng cùng --stage new".into()) };
        // Tạo ổ cài đặt thì chương trình được chép sang đó, nên máy chỉ có ổ C: vẫn chạy được.
        if stage_letter.is_some() && std::env::current_exe().is_ok_and(|e| on_drive(&e, target_letter)) {
            return Err(format!("chương trình đang nằm ở ổ {target_letter}:, ổ này sẽ bị xoá khi cài Windows. Hãy chép cả thư mục sang ổ khác rồi chạy lại, hoặc chọn tạo ổ cài đặt"));
        }
        let all = disk::partitions();
        let target = partition_of(&all, target_letter)?;
        // Kiểm tra sớm, chưa tính dung lượng.
        if let Some(l) = stage_letter { if let Some(why) = drive(&all, l, target_letter)?.problem(0) { return Err(format!("ổ {l}: không chứa được file cài: {why}")); } }
        let boot = boot_partition(&all, &target)?;
        if let Some(l) = stage_letter { if partition_of(&all, l)?.reference == boot.reference { return Err(format!("ổ {l}: đang chứa file khởi động của máy, hãy chọn ổ khác")); } }
        if stage_letter.is_none() && disk::is_full(target.disk_number) { return Err("đĩa kiểu cũ (MBR) đã đủ 4 phân vùng, không tạo thêm ổ cài đặt được. Hãy dùng ổ khác hoặc USB".into()); }
        let (source, agent) = (Source::new(opt)?, bundled("pe-agent.exe")?);
        bundled("caiwin-cli.exe")?;
        let index = opt.get("index").and_then(|v| v.parse().ok()).filter(|&n| n > 0).ok_or("--index phải là số từ 1")?;
        let images = Wim::open(&source.image)?.images()?;
        let chosen = images.into_iter().find(|i| i.index == index).ok_or(format!("bộ cài không có bản số {index}"))?;
        if chosen.arch != "9" { return Err("chỉ hỗ trợ Windows x64".into()); }
        if chosen.bytes + (10 << 30) > target.reference.size { return Err(format!("phân vùng cài quá nhỏ cho {}", chosen.name)); }
        if let Some(e) = cpu_problem(&chosen.build) { return Err(e); }
        if chosen.setup { return Err(format!("image số {index} không phải Windows để cài")); }
        let edition = format!("{} build {}", chosen.name, chosen.build);
        let unattend = opt.contains_key("unattend").then(|| file(opt, "unattend")).transpose()?;
        let stage = stage_dir(stage_letter.unwrap_or(target_letter));
        let keep = Keep::parse(opt.get("drivers").map_or("all", String::as_str))?;
        let extra = opt.get("driver-dir").map(PathBuf::from);
        if let Some(d) = &extra { drivers::check_extra(d, &stage)?; }
        // Chỉ tính file chưa nằm sẵn trong vùng tạm, cộng 10% dự phòng.
        let files_size = |p: &PathBuf| if same_file(p, &stage.join(p.file_name().unwrap_or_default())) { 0 } else { fs::metadata(p).map_or(0, |m| m.len()) };
        let need = source.bytes(files_size) / 10 * 11 + (64 << 20);
        let files = need;
        let need = need + extra.as_deref().map_or(Ok(0), drivers::size)? + drivers::estimate(keep)? / 10 * 11;
        let chosen = picked(opt)?;
        if opt.get("restore").is_some_and(|d| on_drive(Path::new(d), target_letter)) { return Err(format!("bản sao lưu đang nằm trên ổ {target_letter}:, ổ này sẽ bị xoá. Hãy sao lưu sang ổ khác")); }
        let (payload, missing) = store::size(&chosen)?;
        let need = need + payload;
        let disk = stage_letter.unwrap_or(target_letter);
        // File phải tải nằm trong kho cạnh chương trình trước, có thể cùng ổ này.
        let download = if store::dir().is_ok_and(|d| on_drive(&d, disk)) { missing } else { 0 };
        // Thu nhỏ ổ đang chạy Windows thì phải chừa chỗ cho chính nó.
        let need = if stage_letter.is_none() { need + SPARE } else { need };
        let free = volume::free_bytes(&format!("{disk}:\\")).map_err(|e| e.to_string())?;
        if free < need + download + if stage_letter.is_none() { 2 * SPARE } else { 0 } { return Err(format!("ổ {disk}: cần {} MB, chỉ trống {} MB", (need + download) >> 20, free >> 20)); }
        let locks = bitlocker::drives()?;
        let keys = opt.get("bitlocker-keys").map(PathBuf::from);
        if keys.as_deref().is_some_and(|k| on_drive(k, target_letter)) { return Err(format!("file mã khôi phục đang nằm trên ổ {target_letter}:, ổ này sẽ bị xoá")); }
        if let Some(why) = bitlocker::problem(&locks, target_letter, keys.as_deref()) { return Err(why); }
        // Bản sao lưu nằm trên ổ sẽ bị khoá thì Windows mới không tự khôi phục được.
        if let Some(d) = opt.get("restore").and_then(|r| locks.iter().find(|d| d.state() != bitlocker::State::Free && ('A'..='Z').any(|l| d.is(l) && on_drive(Path::new(r), l)))) { return Err(format!("bản sao lưu nằm trên ổ {} đang bật BitLocker, Windows mới không tự mở được. Hãy lưu sang ổ khác", d.name())); }
        let mut notes = Vec::new();
        if locks.iter().any(|d| d.is(target_letter) && d.state() == bitlocker::State::Protected) { notes.push(format!("BitLocker ổ {target_letter}: được tạm ngưng để cài.")); }
        for d in bitlocker::others(&locks, target_letter) {
            notes.push(match (d.state(), &keys) {
                (bitlocker::State::Protected, Some(k)) => format!("Cài xong, ổ {} sẽ bị khoá. Mở bằng mã trong {}.", d.name(), k.display()),
                _ => format!("Ổ {} đang bị khoá sẵn. Không có mã khôi phục thì cài xong vẫn không mở được.", d.name()),
            });
        }
        let source_lost = opt.get("iso").or(opt.get("image")).is_some_and(|p| Path::new(p).canonicalize().is_ok_and(|p| on_drive(&p, target_letter)));
        Ok(Self { target_letter, stage_letter, keep_stage, source_lost, target, boot, source, index, edition, agent, unattend, keep, extra, need, files, free, chosen, payload, bitlocker: notes })
    }

    /// Mọi bước đều có thể huỷ; hẹn khởi động là bước cuối cùng.
    /// Trả về ký tự ổ chứa vùng tạm.
    pub fn execute(&self, report: Report) -> Step<char> {
        // Tải trước khi đụng tới ổ đĩa: thiếu mạng thì dừng ở đây, máy còn nguyên.
        store::ensure(&self.chosen, report)?;
        let (payload, _) = store::size(&self.chosen)?;
        let need = self.need - self.payload + payload;
        let Some(letter) = self.stage_letter else {
            // Phân vùng tạm luôn được xoá nếu có bước nào sau đó hỏng.
            others(None)?;
            report("Đang tạo ổ cài đặt", 0.0);
            let Created { letter, target, stage } = stage::create(&self.target, self.target_letter, need.div_ceil(1 << 20))?;
            report(&format!("Đã tạo vùng tạm {letter}: ({} MB lấy từ ổ {}:)", stage.shrunk_mb, self.target_letter), 0.0);
            return self.fill(letter, &target, Some(&stage), payload, report).map(|_| letter).map_err(|e| {
                let e = self.resumed(letter, e);
                match remove_boot(&stage_dir(letter)).and_then(|_| stage::remove(&target.reference, &stage)) { Ok(()) => format!("{e}. Đã trả lại ổ {}: như cũ", self.target_letter), Err(b) => format!("{e}; {b}") }
            });
        };
        others(Some(letter))?;
        self.fill(letter, &self.target, None, payload, report).map(|_| letter).map_err(|e| self.resumed(letter, e))
    }

    fn resumed(&self, stage: char, e: String) -> String {
        match bitlocker::resume(&stage_dir(stage)) { Ok(()) => e, Err(b) => format!("{e}; {b}") }
    }

    fn fill(&self, letter: char, target: &Partition, temp: Option<&TempStage>, payload: u64, report: Report) -> Step {
        let dir = stage_dir(letter);
        fs::create_dir_all(&dir).map_err(|e| format!("tạo vùng tạm: {e}"))?;
        remove_boot(&dir)?;
        // Xoá kế hoạch cũ trước: nếu hỏng giữa chừng thì WinPE không thấy job nào để chạy.
        for f in ["job.json", "state.json", "state.new"] { remove(&dir.join(f))?; }
        let backup = dir.join("bcd-goc.bak");
        remove(&backup)?;
        bcd(&["/export", &backup.to_string_lossy()])?;

        // Driver trước: dung lượng của chúng chỉ biết được sau khi xuất.
        let mut sets = Vec::new();
        for old in [drivers::BACKUP, drivers::EXTRA, PAYLOAD_DIR] { drivers::clean(&dir.join(old))?; }
        if self.keep != Keep::None {
            if !report("Đang sao lưu driver", 0.0) { return Err(STOPPED.into()); }
            let count = drivers::backup(&dir.join(drivers::BACKUP), self.keep)?;
            report(&format!("Sao lưu driver: {count} gói"), 1.0);
            if count > 0 { sets.push(drivers::BACKUP.to_string()); }
        }
        if let Some(d) = &self.extra {
            drivers::copy_extra(d, &dir.join(drivers::EXTRA))?;
            sets.push(drivers::EXTRA.to_string());
        }
        let free = volume::free_bytes(&format!("{letter}:\\")).map_err(|e| e.to_string())?;
        let files = self.files + payload;
        if free < files { return Err(format!("sau khi sao lưu driver, ổ {letter}: cần {} MB, chỉ trống {} MB", files >> 20, free >> 20)); }

        let sha256 = copy_with(&self.source.image, &dir.join("install.wim"), &|r| report("Đang chép file cài", r))?;
        let boot = dir.join("boot.wim");
        if !report("Đang lấy phần khởi động", 0.0) { return Err(STOPPED.into()); }
        self.source.boot_to(&dir)?;
        let shell = dir.join("winpeshl.ini");
        write(&shell, WINPESHL.as_bytes())?;
        let mut storage = Vec::new();
        for s in &sets { storage.extend(drivers::storage(&dir.join(s))?); }
        if !report(&format!("Driver ổ cứng cho WinPE: {}", storage.len()), 1.0) || !report("Đang tạo WinPE", 0.0) { return Err(STOPPED.into()); }
        let storage: Vec<_> = storage.into_iter().enumerate().map(|(i, p)| (p, format!("\\caiwin\\driver\\{i}"))).collect();
        let mut files = vec![(self.agent.as_path(), "\\caiwin\\pe-agent.exe"), (shell.as_path(), "\\Windows\\System32\\winpeshl.ini")];
        files.extend(storage.iter().map(|(from, to)| (from.as_path(), to.as_str())));
        Wim::patch_boot(&boot, &files)?;
        if let Some(u) = &self.unattend { copy(u, &dir.join("unattend.xml"))?; }

        copy(&bundled("caiwin-cli.exe")?, &dir.join("caiwin-cli.exe"))?;
        copy(&bundled("libwim-15.dll")?, &dir.join("libwim-15.dll"))?;

        let mut carry = Vec::new();
        if self.source.after_to(&self.chosen, &dir, report)? {
            carry = ["caiwin.exe", CHOSEN_FILE, PAYLOAD_DIR].map(String::from).to_vec();
        }

        bitlocker::suspend(self.target_letter, &dir)?;
        let entry = add_boot(&dir, letter)?;
        let id = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos().to_string();
        let job = Job {
            version: JOB_VERSION, id, target: target.reference.clone(), 
            // Thu nhỏ ổ cài thì tham chiếu của nó đổi theo.
            boot: if self.boot.reference == self.target.reference { target.reference.clone() } else { self.boot.reference.clone() },
            image: Image { file: "install.wim".into(), index: self.index, sha256 },
            unattend: self.unattend.as_ref().map(|_| "unattend.xml".into()), drivers: sets, carry, letters: letters(&[Some(&target.reference), temp.filter(|_| !self.keep_stage).map(|t| &t.partition)]), temp_stage: temp.filter(|_| !self.keep_stage).cloned(), pe_boot_entry: Some(entry.clone()),
        };
        let text = serde_json::to_string_pretty(&job).map_err(|e| e.to_string())?;
        Job::parse(&text)?;
        write(&dir.join("job.json"), text.as_bytes())?;
        if !report("Đang hẹn khởi động", 1.0) { return Err(STOPPED.into()); }
        bcd(&["/bootsequence", &entry])?;
        Ok(())
    }
}

impl Plan {
    pub fn need(&self) -> u64 { self.need }
    pub fn edition(&self) -> &str { &self.edition }
    pub fn target_size(&self) -> u64 { self.target.reference.size }
    pub fn chosen(&self) -> &Catalog { &self.chosen }
    pub fn source_lost(&self) -> bool { self.source_lost }
    pub fn bitlocker(&self) -> &[String] { &self.bitlocker }
}

/// Dung lượng cần cho file cài và driver, để giao diện so với từng ổ trước khi người dùng chọn ổ.
pub fn need(opt: &Opt) -> Step<u64> {
    let source = Source::new(opt)?;
    let files = source.bytes(|p| fs::metadata(p).map_or(0, |m| m.len()));
    let extra = opt.get("driver-dir").map_or(Ok(0), |d| drivers::size(Path::new(d)))?;
    Ok(files / 10 * 11 + (64 << 20) + extra + drivers::estimate(Keep::parse(opt.get("drivers").map_or("all", String::as_str))?)? / 10 * 11 + store::size(&picked(opt)?)?.0)
}

impl fmt::Display for Plan {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
        writeln!(f, "SẼ XOÁ SẠCH ổ {}: ({:.1} GB, đĩa {})", self.target_letter, gb(self.target.reference.size), self.target.disk_number)?;
        let kind = if self.boot.reference.id.is_mbr() { "BIOS cũ" } else { "UEFI" };
        if self.boot.reference == self.target.reference { writeln!(f, "Khởi động: {kind}, file khởi động nằm chung ổ {}:", self.target_letter)?; } else { writeln!(f, "Khởi động: {kind}, phân vùng {} MB, đĩa {}", self.boot.reference.size >> 20, self.boot.disk_number)?; }
        writeln!(f, "File cài: {} (bản số {}: {})", self.source.image.display(), self.index, self.edition)?;
        if self.source_lost { writeln!(f, "CHÚ Ý: file bộ cài đang nằm trên ổ {}:, file này sẽ mất sau khi cài", self.target_letter)?; }
        for n in &self.bitlocker { writeln!(f, "CHÚ Ý: {n}")?; }
        writeln!(f, "Driver: {}{}", self.keep.label(), self.extra.as_ref().map(|d| format!(", thêm {}", d.display())).unwrap_or_default())?;
        if !self.chosen.is_empty() { writeln!(f, "Sau khi cài: {} phần mềm, {} tuỳ chỉnh, gỡ {} ứng dụng, khôi phục {} mục", self.chosen.apps.len() + self.chosen.office.len(), self.chosen.tweaks.len(), self.chosen.bloat.len(), self.chosen.restore.as_ref().map_or(0, |r| r.items.len()))?; }
        match self.stage_letter {
            Some(l) => write!(f, "Vùng tạm: {} (cần {:.1} GB, trống {:.1} GB)", stage_dir(l).display(), gb(self.need), gb(self.free)),
            None => write!(f, "Tạo ổ cài đặt: lấy {:.1} GB của ổ {}: (trống {:.1} GB), cài xong {}", gb(self.need), self.target_letter, gb(self.free), if self.keep_stage { "giữ lại" } else { "tự trả lại" }),
        }
    }
}

/// Lần cài đã chuẩn bị xong nhưng chưa khởi động lại: ký tự ổ chứa nó.
pub fn pending() -> Option<char> {
    ('A'..='Z').find(|&l| {
        let dir = stage_dir(l);
        let job = fs::read_to_string(dir.join("job.json")).ok().and_then(|t| Job::parse(&t).ok());
        let state = fs::read(dir.join("state.json")).ok().and_then(|t| serde_json::from_slice::<State>(&t).ok()).unwrap_or_default();
        job.is_some_and(|j| state.for_job(&j).phase == Phase::Pending)
    })
}

/// WinPE chỉ chạy khi có đúng một vùng tạm. Vùng tạm của lần đã cài xong thì cất đi; của lần chưa xong thì dừng.
fn others(mine: Option<char>) -> Step {
    let mine = mine.map(volume::from_letter).transpose().map_err(|e| e.to_string())?;
    for v in volume::all().into_iter().filter(|v| Some(v) != mine.as_ref()) {
        let dir = PathBuf::from(format!("{v}{STAGE_DIR}"));
        if !dir.join("job.json").is_file() { continue; }
        let state = fs::read(dir.join("state.json")).ok().and_then(|t| serde_json::from_slice::<State>(&t).ok()).unwrap_or_default();
        let shown = volume::letter(&v).unwrap_or(v);
        if state.phase != Phase::Installed { return Err(format!("đang có lần cài khác chưa xong ở {shown}{STAGE_DIR}, hãy huỷ trước")); }
        fs::rename(dir.join("job.json"), dir.join("job-cu.json")).map_err(|e| format!("cất kế hoạch cũ ở {shown}: {e}"))?;
    }
    Ok(())
}

/// Chạy trong Windows mới ở lần đăng nhập đầu: dọn mục khởi động còn sót và xoá phân vùng tạm.
pub fn finish() -> Step {
    const TASK: &str = "CaiWinDon";
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().filter(|d| d.ends_with(AFTER_DIR)).ok_or("finish phải chạy từ ProgramData\\CaiWin")?;
    let job = Job::parse(&fs::read_to_string(dir.join("job.json")).map_err(|e| format!("đọc job.json: {e}"))?)?;
    let log = |line: &str| { let _ = fs::OpenOptions::new().create(true).append(true).open(dir.join("caiwin.log")).and_then(|mut f| { f.write_all(format!("[caiwin] {line}\r\n").as_bytes())?; f.sync_all() }); };
    // Sau khi mất điện, lệnh đăng nhập đầu và tác vụ dự phòng có thể cùng chạy: chỉ một bên được làm.
    let Ok(_lock) = fs::OpenOptions::new().create(true).write(true).truncate(false).share_mode(0).open(dir.join("don.lock")) else { return Ok(()) };
    // Trước phần khôi phục và cài phần mềm, để chúng thấy đúng ổ. Không trả được thì vẫn dọn tiếp.
    match exe.to_string_lossy().chars().next().ok_or("không rõ ổ Windows".to_string()).and_then(|c| return_letters(&job, c)) {
        Ok(did) => log(&format!("ky-tu-o {}", if did.is_empty() { "giu-nguyen".into() } else { did.join(" ") })),
        Err(e) => log(&format!("ky-tu-o LOI {e}")),
    }
    let work = || -> Step {
        remove_boot(dir)?;
        let Some(stage) = &job.temp_stage else {
            // Ổ cài đặt được giữ lại thành ổ thường: bỏ dấu, để lệnh huỷ sau này không xoá nó.
            for v in volume::all() {
                let kept = PathBuf::from(format!("{v}{STAGE_DIR}"));
                let same = fs::read_to_string(kept.join("job.json")).ok().and_then(|t| Job::parse(&t).ok()).is_some_and(|j| j.id == job.id);
                // File này có mật khẩu tài khoản dạng chữ thường.
                if same { stage::unmark(&kept)?; remove(&kept.join("unattend.xml"))?; }
            }
            return Ok(());
        };
        // Mất điện giữa lúc xoá và nới ổ: tác vụ này chạy tiếp ở lần khởi động sau.
        let task = format!("\"{}\" finish", exe.display());
        run("schtasks.exe", &["/create", "/f", "/tn", TASK, "/sc", "onstart", "/ru", "SYSTEM", "/rl", "highest", "/tr", &task])?;
        machine::flush_software().map_err(|e| format!("ghi Registry xuống đĩa: {e}"))?;
        let windows = exe.to_string_lossy().chars().next().ok_or("không rõ ổ Windows")?;
        volume::from_letter(windows).and_then(|v| volume::flush(&v)).map_err(|e| format!("ghi ổ Windows xuống đĩa: {e}"))?;
        if let Some(v) = volume::all().into_iter().find(|v| volume::exists(v, &format!("{STAGE_DIR}\\job.json"))) {
            // Nhật ký của WinPE nằm trong vùng sắp xoá.
            let old = fs::read_to_string(format!("{v}{STAGE_DIR}\\caiwin.log")).unwrap_or_default();
            let new = fs::read_to_string(dir.join("caiwin.log")).unwrap_or_default();
            write(&dir.join("caiwin.log"), format!("{old}{new}").as_bytes())?;
        }
        log("don bat-dau");
        // Lúc Windows vừa khởi động, dịch vụ đĩa có thể chưa sẵn sàng. remove() gọi lại nhiều lần vẫn an toàn.
        let mut left = 12;
        while let Err(e) = stage::remove(&job.target, stage) {
            left -= 1;
            if left == 0 { return Err(e); }
            log(&format!("don thu-lai: {e}"));
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
        run("schtasks.exe", &["/delete", "/f", "/tn", TASK]).map(|_| ())
    };
    let result = work();
    log(&match &result { Ok(()) => "don xong".to_string(), Err(e) => format!("don LOI {e}") });
    result
}

pub fn cancel(opt: &Opt) -> Step<String> {
    let dir = stage_dir(letter(opt, "stage")?);
    remove_boot(&dir)?;
    for f in ["job.json", "state.json"] { remove(&dir.join(f))?; }
    bitlocker::resume(&dir)?;
    Ok(if stage::remove_marked(&dir)? { "Đã huỷ, đã xoá vùng tạm và trả lại dung lượng".into() } else { format!("Đã huỷ. File cài vẫn còn trong {}", dir.display()) })
}

/// Ký tự hiện tại của mọi phân vùng, trừ những phân vùng sẽ không còn.
fn letters(skip: &[Option<&PartitionRef>]) -> Vec<DriveLetter> {
    disk::partitions().into_iter().filter(|p| !skip.contains(&Some(&p.reference)))
        .filter_map(|p| Some(DriveLetter { letter: volume::letter(&volume::find(&p)?)?.chars().next()?, partition: p.reference })).collect()
}

/// Windows mới tự phát ký tự theo thứ tự nhận ổ, máy có hai đĩa hay bị đổi D: với E:. Ổ đã rút ra thì bỏ qua.
fn return_letters(job: &Job, system: char) -> Result<Vec<String>, String> {
    let all = disk::partitions();
    let wanted: Vec<_> = job.letters.iter().filter_map(|l| Some((l.letter, volume::find(locate(&all, &l.partition).ok()?)?))).collect();
    volume::restore_letters(&wanted, system).map_err(|e| e.to_string())
}

fn stage_dir(letter: char) -> PathBuf { PathBuf::from(format!("{letter}:\\{STAGE_DIR}")) }

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

pub fn remove(p: &Path) -> Step {
    match fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("xoá {}: {e}", p.display())),
        _ => Ok(()),
    }
}

pub(crate) fn write(p: &Path, data: &[u8]) -> Step {
    File::create(p).and_then(|mut f| { f.write_all(data)?; f.sync_all() }).map_err(|e| format!("ghi {}: {e}", p.display()))
}

/// Chép và trả về SHA-256 của dữ liệu đã đọc. Nguồn đã là đích thì chỉ tính hash.
pub fn copy(from: &Path, to: &Path) -> Step<String> { copy_with(from, to, &|_| true) }

pub fn hash(file: &Path) -> Step<String> { copy(file, file) }

pub(crate) fn copy_with(from: &Path, to: &Path, report: &dyn Fn(f32) -> bool) -> Step<String> {
    let err = |e: std::io::Error| format!("chép {}: {e}", from.display());
    let mut input = File::open(from).map_err(err)?;
    let (total, mut done) = (input.metadata().map_err(err)?.len().max(1), 0u64);
    let mut output = if same_file(from, to) { None } else { Some(File::create(to).map_err(err)?) };
    let (mut hash, mut buf) = (Sha256::new(), vec![0u8; 4 << 20]);
    loop {
        let n = input.read(&mut buf).map_err(err)?;
        if n == 0 { break; }
        hash.update(&buf[..n]);
        done += n as u64;
        if !report(done as f32 / total as f32) { return Err(STOPPED.into()); }
        if let Some(o) = &mut output { o.write_all(&buf[..n]).map_err(err)?; }
    }
    if let Some(o) = output { o.sync_all().map_err(err)?; }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn bcd(args: &[&str]) -> Step<String> { run("bcdedit.exe", args) }

pub(crate) fn run(program: &str, args: &[&str]) -> Step<String> {
    let out = crate::hidden(program).args(args).output().map_err(|e| format!("{program}: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() { Ok(text) } else { Err(format!("{program} {args:?} mã {}: {}", out.status.code().unwrap_or(-1), text.trim())) }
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
    let ram = new(&["/create", "/d", "caiwin.net", "/device"])?;
    write(&ids, ram.as_bytes())?;
    let os = new(&["/create", "/d", "caiwin.net", "/application", "osloader"])?;
    write(&ids, format!("{os}\n{ram}").as_bytes())?;
    bcd(&["/set", &ram, "ramdisksdidevice", &format!("partition={letter}:")])?;
    bcd(&["/set", &ram, "ramdisksdipath", &format!("\\{STAGE_DIR}\\boot.sdi")])?;
    let device = format!("ramdisk=[{letter}:]\\{STAGE_DIR}\\boot.wim,{ram}");
    let loader = if machine::is_bios() { "\\windows\\system32\\boot\\winload.exe" } else { "\\windows\\system32\\boot\\winload.efi" };
    for (k, v) in [("device", device.as_str()), ("osdevice", &device), ("path", loader),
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
    // BCD nằm trong bộ nhớ đệm: phải xuống đĩa trước khi quên các GUID, không thì mất điện sẽ để sót mục WinPE.
    for p in disk::partitions().iter().filter(|p| p.boots) {
        if let Some(v) = volume::find(p) { volume::flush(&v).map_err(|e| format!("ghi BCD xuống đĩa: {e}"))?; }
    }
    remove(&ids)
}

#[cfg(test)]
mod tests {
    use super::guid_in;
    #[test] fn cpu_cu_khong_cai_ban_moi() {
        use super::cpu_check;
        assert!(cpu_check("26300", false).is_some());
        assert!(cpu_check("26300", true).is_none() && cpu_check("22631", false).is_none() && cpu_check("19041", false).is_none());
    }
    #[test] fn doc_guid_moi_ngon_ngu() {
        let g = "{c03a631b-0409-11f2-907b-345a604670e6}";
        assert_eq!(guid_in(&format!("Mục nhập {g} đã được tạo.")).as_deref(), Some(g));
        assert_eq!(guid_in("The entry {bootmgr} was"), None);
        assert_eq!(guid_in("không có"), None);
    }
}
