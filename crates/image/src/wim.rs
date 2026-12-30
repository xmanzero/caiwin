//! Gọi libwim-15.dll đặt cạnh chương trình (DLL rời theo LGPL).
use crate::wide;
use std::{ffi::c_void, path::Path, ptr::null_mut, sync::OnceLock};
use windows_sys::Win32::{Foundation::HMODULE, System::LibraryLoader::{GetProcAddress, LoadLibraryW}};

type Handle = *mut c_void;

/// struct wimlib_wim_info của wimlib 1.14.
#[repr(C)] #[derive(Default)]
struct WimInfo { guid: [u8; 16], image_count: u32, boot_index: u32, version: u32, chunk: u32, part: u16, parts: u16, compression: i32, bytes: u64, flags: u32, reserved: [u32; 9] }

/// Phần đầu của struct wimlib_dir_entry.
#[repr(C)] struct Entry { name: *const u16 }

struct Api {
    open: unsafe extern "C" fn(*const u16, i32, *mut Handle) -> i32,
    info: unsafe extern "C" fn(Handle, *mut WimInfo) -> i32,
    property: unsafe extern "C" fn(Handle, i32, *const u16) -> *const u16,
    add_tree: unsafe extern "C" fn(Handle, i32, *const u16, *const u16, i32) -> i32,
    overwrite: unsafe extern "C" fn(Handle, i32, u32) -> i32,
    iterate: unsafe extern "C" fn(Handle, i32, *const u16, i32, unsafe extern "C" fn(*const Entry, *mut c_void) -> i32, *mut c_void) -> i32,
    create: unsafe extern "C" fn(i32, *mut Handle) -> i32,
    export: unsafe extern "C" fn(Handle, i32, Handle, *const u16, *const u16, i32) -> i32,
    write: unsafe extern "C" fn(Handle, *const u16, i32, i32, u32) -> i32,
    extract: unsafe extern "C" fn(Handle, i32, *const u16, *const *const u16, usize, i32) -> i32,
    error: unsafe extern "C" fn(i32) -> *const u16,
    free: unsafe extern "C" fn(Handle),
}

fn text(p: *const u16) -> Option<String> {
    if p.is_null() { return None; }
    unsafe { let n = (0..).take_while(|&i| *p.add(i) != 0).count(); Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n))) }
}

fn load() -> Result<Api, String> {
    // Đường dẫn đầy đủ: không để Windows tìm DLL cùng tên ở nơi khác (chạy quyền admin).
    let dll = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("libwim-15.dll");
    let module: HMODULE = unsafe { LoadLibraryW(wide(&dll.to_string_lossy()).as_ptr()) };
    if module.is_null() { return Err(format!("không nạp được {}: {}", dll.display(), std::io::Error::last_os_error())); }
    macro_rules! get { ($n:literal) => { unsafe { std::mem::transmute(GetProcAddress(module, $n.as_ptr().cast()).ok_or("libwim-15.dll sai phiên bản")?) } } }
    Ok(Api { open: get!(c"wimlib_open_wim"), info: get!(c"wimlib_get_wim_info"), property: get!(c"wimlib_get_image_property"),
        add_tree: get!(c"wimlib_add_tree"), overwrite: get!(c"wimlib_overwrite"), iterate: get!(c"wimlib_iterate_dir_tree"), create: get!(c"wimlib_create_new_wim"), export: get!(c"wimlib_export_image"), write: get!(c"wimlib_write"), extract: get!(c"wimlib_extract_paths"), error: get!(c"wimlib_get_error_string"), free: get!(c"wimlib_free") })
}

fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    API.get_or_init(load).as_ref().map_err(Clone::clone)
}

#[derive(Debug)]
pub struct ImageInfo { pub index: u32, pub name: String, pub build: String, pub arch: String, pub bytes: u64, /** Không phải Windows để cài: WinPE, hoặc phần file của bộ cài. */ pub setup: bool }

pub struct Wim { handle: Handle, api: &'static Api }

impl Wim {
    fn open_with(path: &Path, flags: i32) -> Result<Self, String> {
        let api = api()?;
        let mut w = Self { handle: null_mut(), api };
        let rc = unsafe { (api.open)(wide(&path.to_string_lossy()).as_ptr(), flags, &mut w.handle) };
        w.check(rc, &format!("mở {}", path.display()))?;
        Ok(w)
    }
    pub fn open(path: &Path) -> Result<Self, String> { Self::open_with(path, 0) }

    fn check(&self, rc: i32, what: &str) -> Result<(), String> {
        if rc == 0 { Ok(()) } else { Err(format!("{what}: {}", text(unsafe { (self.api.error)(rc) }).unwrap_or_default())) }
    }
    fn info(&self) -> Result<WimInfo, String> {
        let mut i = WimInfo::default();
        self.check(unsafe { (self.api.info)(self.handle, &mut i) }, "đọc WIM")?;
        Ok(i)
    }
    fn prop(&self, image: u32, name: &str) -> String {
        text(unsafe { (self.api.property)(self.handle, image as i32, wide(name).as_ptr()) }).unwrap_or_default()
    }

    pub fn images(&self) -> Result<Vec<ImageInfo>, String> {
        Ok((1..=self.info()?.image_count).map(|i| ImageInfo {
            index: i, name: self.prop(i, "NAME"), build: self.prop(i, "WINDOWS/VERSION/BUILD"),
            arch: self.prop(i, "WINDOWS/ARCH"), bytes: self.prop(i, "TOTALBYTES").parse().unwrap_or(0),
            setup: matches!(self.prop(i, "WINDOWS/INSTALLATIONTYPE").as_str(), "" | "WindowsPE"),
        }).collect())
    }

    /// Tên các mục nằm ngay trong một thư mục của image.
    pub fn list(&self, image: u32, dir: &str) -> Result<Vec<String>, String> {
        unsafe extern "C" fn add(e: *const Entry, out: *mut c_void) -> i32 {
            let out = unsafe { &mut *out.cast::<Vec<String>>() };
            out.extend(text(unsafe { (*e).name }));
            0
        }
        const CHILDREN: i32 = 2;
        let mut out: Vec<String> = Vec::new();
        self.check(unsafe { (self.api.iterate)(self.handle, image as i32, wide(dir).as_ptr(), CHILDREN, add, (&raw mut out).cast()) }, &format!("đọc {dir} trong bộ cài"))?;
        Ok(out)
    }

    /// Tách một image ra thành boot.wim. File .esd nén kiểu LZMS, trình khởi động không đọc được nên phải nén lại kiểu LZX.
    pub fn export_boot(&self, image: u32, to: &Path) -> Result<(), String> {
        const LZX: i32 = 2;
        const BOOT: i32 = 1;
        const FSYNC: i32 = 0x20;
        const ALL: i32 = -1;
        let mut new = Self { handle: null_mut(), api: self.api };
        self.check(unsafe { (self.api.create)(LZX, &mut new.handle) }, "tạo boot.wim")?;
        self.check(unsafe { (self.api.export)(self.handle, image as i32, new.handle, null_mut(), null_mut(), BOOT) }, "tách WinPE khỏi bộ cài")?;
        self.check(unsafe { (self.api.write)(new.handle, wide(&to.to_string_lossy()).as_ptr(), ALL, FSYNC, 0) }, "ghi boot.wim")
    }

    /// Chép một file hoặc thư mục trong image ra thư mục `to`.
    pub fn extract(&self, image: u32, path: &str, to: &Path) -> Result<(), String> {
        const NO_ACLS: i32 = 0x40;
        const FLAT: i32 = 0x0020_0000;
        let name = wide(path);
        self.check(unsafe { (self.api.extract)(self.handle, image as i32, wide(&to.to_string_lossy()).as_ptr(), &name.as_ptr(), 1, NO_ACLS | FLAT) }, &format!("lấy {path} khỏi bộ cài"))
    }

    /// Chép các file hoặc cả thư mục vào image khởi động của boot.wim, thay file cũ nếu có.
    pub fn patch_boot(path: &Path, files: &[(&Path, &str)]) -> Result<(), String> {
        const WRITE_ACCESS: i32 = 4;
        const FSYNC: i32 = 0x20;
        let w = Self::open_with(path, WRITE_ACCESS)?;
        let boot = w.info()?.boot_index;
        if boot == 0 { return Err("boot.wim không có image khởi động".into()); }
        for (from, to) in files {
            let rc = unsafe { (w.api.add_tree)(w.handle, boot as i32, wide(&from.to_string_lossy()).as_ptr(), wide(to).as_ptr(), 0) };
            w.check(rc, &format!("thêm {to}"))?;
        }
        w.check(unsafe { (w.api.overwrite)(w.handle, FSYNC, 0) }, "ghi boot.wim")
    }
}

impl Drop for Wim { fn drop(&mut self) { unsafe { (self.api.free)(self.handle) } } }
