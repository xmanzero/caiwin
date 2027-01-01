//! Đọc thư mục, file của một Windows không chạy: bỏ qua phân quyền, và mở được file OneDrive khi máy không có bộ lọc đám mây.
use std::{fs::{File, OpenOptions}, io, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}, path::{Path, PathBuf}, ptr::null_mut};
use windows_sys::Win32::{Foundation::{CloseHandle, ERROR_MORE_DATA, ERROR_NO_MORE_FILES, ERROR_SUCCESS, GetLastError}, Security::*, Storage::FileSystem::*, System::{IO::DeviceIoControl, Threading::{GetCurrentProcess, OpenProcessToken}}};

pub struct Child { pub name: String, pub attributes: u32, pub bytes: u64, /// 0: không phải reparse point.
    pub tag: u32 }

impl Child {
    pub fn is_dir(&self) -> bool { self.attributes & FILE_ATTRIBUTE_DIRECTORY != 0 }
    /// Liên kết tới chỗ khác: symlink, junction.
    pub fn is_link(&self) -> bool { self.tag & 0x2000_0000 != 0 }
    /// File, thư mục do OneDrive và các ứng dụng đám mây tương tự quản lý.
    pub fn is_cloud(&self) -> bool { self.tag & 0xFFFF_0FFF == 0x9000_001A }
}

/// Cho phép đọc mọi file bất kể phân quyền. Cần chạy bằng quyền quản trị.
pub fn allow_backup() -> bool { allow("SeBackupPrivilege") }

pub(crate) fn allow(privilege: &str) -> bool {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 { return false; }
        let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: std::mem::zeroed(), Attributes: SE_PRIVILEGE_ENABLED }] };
        let ok = LookupPrivilegeValueW(std::ptr::null(), crate::wide(privilege).as_ptr(), &mut p.Privileges[0].Luid) != 0
            && AdjustTokenPrivileges(token, 0, &p, 0, null_mut(), null_mut()) != 0 && GetLastError() == ERROR_SUCCESS;
        CloseHandle(token);
        ok
    }
}

/// Dạng `\\?\C:\...`: không giới hạn độ dài, và cho phép tên mà Windows cấm như `con`, `aux`, tên kết thúc bằng dấu chấm.
pub fn exact(path: &Path) -> PathBuf {
    match path.to_str() { Some(t) if t.as_bytes().get(1..3) == Some(b":\\") && !t.contains('/') => PathBuf::from(format!(r"\\?\{t}")), _ => path.to_owned() }
}

/// raw: mở chính file mang nhãn đám mây, không nhờ bộ lọc của OneDrive (WinPE không có).
pub fn open(path: &Path, raw: bool) -> io::Result<File> {
    OpenOptions::new().read(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS | if raw { FILE_FLAG_OPEN_REPARSE_POINT } else { 0 }).open(exact(path))
}

/// Nội dung một thư mục. std::fs::read_dir không vào được thư mục OneDrive khi thiếu bộ lọc đám mây.
pub fn list(dir: &Path) -> io::Result<Vec<Child>> {
    let handle = open(dir, true)?;
    let mut buf = vec![0u64; 8192];
    let mut out = Vec::new();
    loop {
        if unsafe { GetFileInformationByHandleEx(handle.as_raw_handle(), FileFullDirectoryInfo, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32) } == 0 {
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) { Ok(out) } else { Err(e) };
        }
        let mut at = 0;
        loop {
            // An toàn: Windows vừa điền các mục nối nhau, NextEntryOffset luôn nằm trong bộ đệm và canh 8 byte.
            unsafe {
                let e = buf.as_ptr().cast::<u8>().add(at).cast::<FILE_FULL_DIR_INFO>();
                let name = String::from_utf16_lossy(std::slice::from_raw_parts((&raw const (*e).FileName).cast::<u16>(), (*e).FileNameLength as usize / 2));
                let reparse = (*e).FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
                if name != "." && name != ".." { out.push(Child { name, attributes: (*e).FileAttributes, bytes: (*e).EndOfFile as u64, tag: if reparse { (*e).EaSize } else { 0 } }); }
                if (*e).NextEntryOffset == 0 { break; }
                at += (*e).NextEntryOffset as usize;
            }
        }
    }
}

/// Mọi byte của file có thật trên đĩa. File đám mây chưa tải về, hoặc tải dở, có chỗ trống: đọc ra toàn số 0.
pub fn is_whole(path: &Path, bytes: u64) -> io::Result<bool> {
    const FSCTL_QUERY_ALLOCATED_RANGES: u32 = 0x0009_40CF;
    if bytes == 0 { return Ok(true); }
    let file = open(path, true)?;
    let (ask, mut got, mut n) = ([0u64, bytes], [0u64; 2], 0);
    let ok = unsafe { DeviceIoControl(file.as_raw_handle(), FSCTL_QUERY_ALLOCATED_RANGES, ask.as_ptr().cast(), 16, got.as_mut_ptr().cast(), 16, &mut n, null_mut()) };
    if ok == 0 { let e = io::Error::last_os_error(); return if e.raw_os_error() == Some(ERROR_MORE_DATA as i32) { Ok(false) } else { Err(e) }; }
    Ok(n == 16 && got[0] == 0 && got[1] >= bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn ten_bi_windows_cam_van_mo_duoc() {
        assert_eq!(exact(Path::new(r"C:\a\con")), Path::new(r"\\?\C:\a\con"));
        for p in [r"\\?\C:\a", r"\\may\chung", "a", "C:/a"] { assert_eq!(exact(Path::new(p)), Path::new(p)); }
        let d = std::env::temp_dir().join(format!("caiwin-cam-{}", std::process::id()));
        for name in ["con", "aux.txt", "cuối."] { let p = d.join(name); std::fs::create_dir_all(exact(&p)).unwrap(); std::fs::write(exact(&p.join("nul")), name).unwrap(); assert_eq!(list(&p).unwrap()[0].name, "nul"); }
        assert_eq!(list(&d).unwrap().len(), 3);
        std::fs::remove_dir_all(exact(&d)).unwrap();
    }
    #[test] fn liet_ke_giong_read_dir_va_nhan_ra_cho_trong() {
        let d = std::env::temp_dir().join(format!("caiwin-file-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Thư mục")).unwrap();
        for n in 0..900 { std::fs::write(d.join(format!("tệp có tên khá dài để tràn bộ đệm {n}.txt")), vec![1u8; n]).unwrap(); }
        let all = list(&d).unwrap();
        assert_eq!(all.len(), 901);
        assert!(all.iter().all(|c| c.is_dir() == (c.name == "Thư mục") && !c.is_link() && !c.is_cloud()));
        assert_eq!(all.iter().map(|c| if c.is_dir() { 0 } else { c.bytes }).sum::<u64>(), (0..900u64).sum::<u64>());
        assert!(is_whole(&d.join("tệp có tên khá dài để tràn bộ đệm 5.txt"), 5).unwrap());
        let big = d.join("to"); std::fs::write(&big, vec![7u8; 300_000]).unwrap();
        assert!(is_whole(&big, 300_000).unwrap());
        // File thưa: dài 1 MB, không có dữ liệu thật.
        let thin = d.join("thua"); let f = File::create(&thin).unwrap(); let mut n = 0;
        assert_ne!(unsafe { DeviceIoControl(f.as_raw_handle(), 0x0009_00C4, std::ptr::null(), 0, null_mut(), 0, &mut n, null_mut()) }, 0);
        f.set_len(1 << 20).unwrap(); drop(f);
        assert!(!is_whole(&thin, 1 << 20).unwrap());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
