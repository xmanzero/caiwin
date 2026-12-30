use crate::wide;
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::*;

fn reg_dword(key: &str, name: &str) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let rc = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_DWORD,
            null_mut(), (&raw mut value).cast(), &mut size)
    };
    (rc == 0).then_some(value)
}

/// Đang chạy trong WinPE? Mọi thao tác format đều phải kiểm tra điều này trước.
pub fn is_winpe() -> bool {
    let mut key: HKEY = null_mut();
    let ok = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(r"SYSTEM\CurrentControlSet\Control\MiniNT").as_ptr(), 0, KEY_READ, &mut key) } == 0;
    if ok { unsafe { RegCloseKey(key) }; }
    ok
}

/// None: không xác định (thường là máy không hỗ trợ).
pub fn secure_boot() -> Option<bool> {
    reg_dword(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State", "UEFISecureBootEnabled").map(|v| v == 1)
}
