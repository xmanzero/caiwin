//! Đọc thông tin máy: Secure Boot, WinPE, danh sách đĩa.
use std::{ffi::c_void, fs::OpenOptions, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE},
    System::{
        IO::DeviceIoControl,
        Ioctl::{GET_LENGTH_INFORMATION, IOCTL_DISK_GET_LENGTH_INFO},
        Registry::{HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RegCloseKey, RegGetValueW, RegOpenKeyExW},
    },
};

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

fn reg_dword(key: &str, name: &str) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let rc = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_DWORD,
            null_mut(), &mut value as *mut u32 as *mut c_void, &mut size)
    };
    (rc == 0).then_some(value)
}

fn reg_key_exists(key: &str) -> bool {
    let mut handle: HKEY = null_mut();
    let ok = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), 0, KEY_READ, &mut handle) } == 0;
    if ok { unsafe { RegCloseKey(handle) }; }
    ok
}

fn disk_size(number: u32) -> Option<u64> {
    let disk = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(format!(r"\\.\PhysicalDrive{number}")).ok()?;
    let mut out: GET_LENGTH_INFORMATION = unsafe { std::mem::zeroed() };
    let mut returned = 0;
    let ok = unsafe {
        DeviceIoControl(disk.as_raw_handle() as _, IOCTL_DISK_GET_LENGTH_INFO, null(), 0,
            &mut out as *mut _ as *mut c_void, size_of::<GET_LENGTH_INFORMATION>() as u32, &mut returned, null_mut())
    };
    (ok != 0).then_some(out.Length as u64)
}

pub fn report() -> String {
    let winpe = reg_key_exists(r"SYSTEM\CurrentControlSet\Control\MiniNT");
    let secure = match reg_dword(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State", "UEFISecureBootEnabled") {
        Some(1) => "on", Some(_) => "off", None => "unknown",
    };
    let mut lines = vec![format!("winpe={winpe}"), format!("secureboot={secure}")];
    for n in 0..16 {
        if let Some(size) = disk_size(n) { lines.push(format!("disk{n}={size} bytes")); }
    }
    lines.join("\n")
}
