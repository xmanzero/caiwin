//! Nối phân vùng với volume của Windows và gắn ký tự ổ tạm.
use crate::{disk::{open_device, query}, wide};
use caiwin_core::disk::Partition;
use std::{io, os::windows::fs::OpenOptionsExt, path::Path};
use windows_sys::Win32::{Foundation::{INVALID_HANDLE_VALUE, MAX_PATH}, Storage::FileSystem::*, System::Ioctl::VOLUME_DISK_EXTENTS};

/// CTL_CODE('V', 0, METHOD_BUFFERED, FILE_ANY_ACCESS); windows-sys không khai báo sẵn.
const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;

fn text(buf: &[u16]) -> String { String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]) }

/// Danh sách volume dạng `\\?\Volume{...}\`.
pub fn all() -> Vec<String> {
    let mut buf = [0u16; MAX_PATH as usize];
    let mut out = Vec::new();
    unsafe {
        let h = FindFirstVolumeW(buf.as_mut_ptr(), MAX_PATH);
        if h == INVALID_HANDLE_VALUE { return out; }
        loop {
            out.push(text(&buf));
            if FindNextVolumeW(h, buf.as_mut_ptr(), MAX_PATH) == 0 { break; }
        }
        FindVolumeClose(h);
    }
    out
}

/// Volume nằm trọn trên đúng phân vùng này (một extent, cùng đĩa, offset và dung lượng).
pub fn is_on(volume: &str, p: &Partition) -> bool {
    let read = || -> io::Result<bool> {
        let dev = open_device(volume.trim_end_matches('\\'))?;
        let buf = query(&dev, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, 1024)?;
        let ext = unsafe { &*buf.as_ptr().cast::<VOLUME_DISK_EXTENTS>() };
        let e = &ext.Extents[0];
        Ok(ext.NumberOfDiskExtents == 1 && e.DiskNumber == p.disk_number
            && e.StartingOffset as u64 == p.reference.offset && e.ExtentLength as u64 == p.reference.size)
    };
    read().unwrap_or(false)
}

/// Volume của ổ CD (kể cả ISO đang gắn) có số thiết bị này.
pub fn cdrom(number: u32) -> Option<String> {
    const IOCTL_STORAGE_GET_DEVICE_NUMBER: u32 = 0x002D_1080;
    const FILE_DEVICE_CD_ROM: u32 = 2;
    all().into_iter().find(|v| {
        // Kết quả: DeviceType u32, DeviceNumber u32, PartitionNumber u32.
        let got = open_device(v.trim_end_matches('\\')).and_then(|d| query(&d, IOCTL_STORAGE_GET_DEVICE_NUMBER, 16));
        got.is_ok_and(|b| b[0] as u32 == FILE_DEVICE_CD_ROM && (b[0] >> 32) as u32 == number)
    })
}

pub fn find(p: &Partition) -> Option<String> { all().into_iter().find(|v| is_on(v, p)) }

/// Tên thiết bị, ví dụ `\Device\HarddiskVolume1`.
pub fn device(volume: &str) -> Option<String> {
    let mut buf = [0u16; 512];
    let name = volume.trim_start_matches(r"\\?\").trim_end_matches('\\');
    (unsafe { QueryDosDeviceW(wide(name).as_ptr(), buf.as_mut_ptr(), 512) } != 0).then(|| text(&buf))
}

/// Volume đang gắn với một ký tự ổ, ví dụ `C`.
pub fn from_letter(letter: char) -> io::Result<String> {
    let mut buf = [0u16; 64];
    if unsafe { GetVolumeNameForVolumeMountPointW(wide(&format!("{letter}:\\")).as_ptr(), buf.as_mut_ptr(), 64) } == 0 { return Err(io::Error::last_os_error()); }
    Ok(text(&buf))
}

/// Đẩy mọi thứ còn trong bộ nhớ đệm của volume xuống đĩa, kể cả metadata.
/// sync_all trên từng file KHÔNG đủ: đổi tên file và ghi BCD vẫn mất khi mất điện.
pub fn flush(volume: &str) -> io::Result<()> {
    const GENERIC_WRITE: u32 = 0x4000_0000;
    std::fs::OpenOptions::new().write(true).access_mode(GENERIC_WRITE).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(volume.trim_end_matches('\\'))?.sync_all()
}

pub fn free_bytes(root: &str) -> io::Result<u64> {
    let mut free = 0;
    if unsafe { GetDiskFreeSpaceExW(wide(root).as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } == 0 { return Err(io::Error::last_os_error()); }
    Ok(free)
}

/// Ký tự ổ hiện có của volume, dạng `C:\`.
pub fn letter(volume: &str) -> Option<String> {
    let (mut buf, mut len) = (vec![0u16; 1024], 0);
    let ok = unsafe { GetVolumePathNamesForVolumeNameW(wide(volume).as_ptr(), buf.as_mut_ptr(), 1024, &mut len) };
    if ok == 0 { return None; }
    buf.split(|&c| c == 0).map(String::from_utf16_lossy).find(|s| s.len() == 3 && s.ends_with(":\\"))
}

/// Trả về ký tự ổ của volume, gắn một ký tự trống nếu chưa có.
pub fn ensure_letter(volume: &str) -> io::Result<String> {
    if let Some(l) = letter(volume) { return Ok(l); }
    let used = unsafe { GetLogicalDrives() };
    let c = (b'G'..=b'W').rev().find(|c| used & (1 << (c - b'A')) == 0).ok_or_else(|| io::Error::other("hết ký tự ổ trống"))?;
    let root = format!("{}:\\", c as char);
    if unsafe { SetVolumeMountPointW(wide(&root).as_ptr(), wide(volume).as_ptr()) } == 0 { return Err(io::Error::last_os_error()); }
    Ok(root)
}

/// Đưa các volume về đúng ký tự mong muốn. Ổ đang chiếm ký tự đó (ổ khác hoặc ổ CD) nhận một ký tự trống.
/// Không đụng tới ổ `system`. Trả về các việc đã làm.
pub fn restore_letters(wanted: &[(char, String)], system: char) -> io::Result<Vec<String>> {
    let done = |ok: i32| if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) };
    let free = |l: char| done(unsafe { DeleteVolumeMountPointW(wide(&format!("{l}:\\")).as_ptr()) });
    let now = |v: &str| letter(v).and_then(|l| l.chars().next());
    let (mut moved, mut out) = (Vec::new(), Vec::new());
    for (want, volume) in wanted {
        let old = now(volume);
        if *want == system || old == Some(system) || old == Some(*want) { continue; }
        if let Ok(other) = from_letter(*want) { free(*want)?; moved.push(other); }
        if let Some(l) = old { free(l)?; }
        done(unsafe { SetVolumeMountPointW(wide(&format!("{want}:\\")).as_ptr(), wide(volume).as_ptr()) })?;
        out.push(format!("{}>{want}", old.unwrap_or('-')));
    }
    for v in moved.into_iter().filter(|v| letter(v).is_none()) {
        let used = unsafe { GetLogicalDrives() };
        if let Some(l) = ('D'..='Z').find(|l| used & (1 << (*l as u32 - 'A' as u32)) == 0) {
            done(unsafe { SetVolumeMountPointW(wide(&format!("{l}:\\")).as_ptr(), wide(&v).as_ptr()) })?;
        }
    }
    Ok(out)
}

pub fn exists(volume: &str, relative: &str) -> bool { Path::new(&format!("{volume}{relative}")).exists() }

/// Tên hệ thống file và có bị khoá ghi không.
pub fn file_system(root: &str) -> io::Result<(String, bool)> {
    const READ_ONLY_VOLUME: u32 = 0x0008_0000;
    let (mut name, mut flags) = ([0u16; 32], 0);
    let none = std::ptr::null_mut();
    if unsafe { GetVolumeInformationW(wide(root).as_ptr(), none, 0, none.cast(), none.cast(), &mut flags, name.as_mut_ptr(), 32) } == 0 { return Err(io::Error::last_os_error()); }
    Ok((text(&name), flags & READ_ONLY_VOLUME != 0))
}
