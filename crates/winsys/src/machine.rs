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

/// Máy khởi động kiểu BIOS cũ (hoặc UEFI ở chế độ CSM/Legacy).
pub fn is_bios() -> bool {
    use windows_sys::Win32::System::SystemInformation::{FirmwareTypeBios, GetFirmwareType};
    let mut kind = 0;
    unsafe { GetFirmwareType(&mut kind) != 0 && kind == FirmwareTypeBios }
}

/// Thiết bị chứa file khởi động của Windows đang chạy, ví dụ `\Device\HarddiskVolume1`.
pub fn system_device() -> Option<String> { reg_text(r"SYSTEM\Setup", "SystemPartition").filter(|t| !t.is_empty()) }

/// None: không xác định (thường là máy không hỗ trợ).
pub fn secure_boot() -> Option<bool> {
    reg_dword(r"SYSTEM\CurrentControlSet\Control\SecureBoot\State", "UEFISecureBootEnabled").map(|v| v == 1)
}

/// Ghi HKLM\SOFTWARE xuống đĩa ngay. Windows giữ thay đổi Registry trong bộ nhớ nhiều giây;
/// tác vụ hẹn giờ vừa tạo sẽ mất nếu mất điện, dù file của nó vẫn còn.
pub fn flush_software() -> std::io::Result<()> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegFlushKey, RegOpenKeyExW};
    let mut key = std::ptr::null_mut();
    let rc = unsafe {
        let rc = RegOpenKeyExW(HKEY_LOCAL_MACHINE, crate::wide("SOFTWARE").as_ptr(), 0, KEY_READ, &mut key);
        if rc != 0 { rc } else { let rc = RegFlushKey(key); RegCloseKey(key); rc }
    };
    if rc == 0 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(rc as i32)) }
}

fn reg_text(key: &str, name: &str) -> Option<String> {
    let (mut buf, mut size) = ([0u16; 256], 512u32);
    let rc = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut size) };
    (rc == 0).then(|| String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(256)]).trim().to_owned())
}

pub fn cpu() -> String { reg_text(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").unwrap_or_default() }

pub fn computer_name() -> String { reg_text(r"SYSTEM\CurrentControlSet\Control\ComputerName\ActiveComputerName", "ComputerName").unwrap_or_default() }

/// RAM lắp trong máy, làm tròn GB.
pub fn ram_gb() -> u64 {
    let mut kb = 0;
    unsafe { windows_sys::Win32::System::SystemInformation::GetPhysicallyInstalledSystemMemory(&mut kb) };
    (kb + (1 << 19)) >> 20
}

/// Card màn hình đang nối với màn hình chính, hoặc card đầu tiên.
pub fn gpu() -> String {
    use windows_sys::Win32::Graphics::Gdi::{DISPLAY_DEVICE_PRIMARY_DEVICE, DISPLAY_DEVICEW, EnumDisplayDevicesW};
    let mut all = Vec::new();
    for i in 0.. {
        let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..unsafe { std::mem::zeroed() } };
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut d, 0) } == 0 { break; }
        let name = String::from_utf16_lossy(&d.DeviceString[..d.DeviceString.iter().position(|&c| c == 0).unwrap_or(128)]);
        all.push((d.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE == 0, name));
    }
    all.into_iter().min().map(|(_, n)| n).unwrap_or_default()
}

/// Bộ điều khiển Intel VMD đang bật: thiếu driver thì WinPE không thấy ổ.
pub fn has_vmd() -> bool {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW};
    const IDS: [&str; 6] = ["DEV_201D", "DEV_9A0B", "DEV_467F", "DEV_A77F", "DEV_7D0B", "DEV_AD0B"];
    let (flags, pci, mut len) = (CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT, wide("PCI"), 0);
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut len, pci.as_ptr(), flags) } != 0 { return false; }
    let mut buf = vec![0u16; len as usize];
    if unsafe { CM_Get_Device_ID_ListW(pci.as_ptr(), buf.as_mut_ptr(), len, flags) } != 0 { return false; }
    String::from_utf16_lossy(&buf).split('\0').any(|d| d.contains("VEN_8086") && IDS.iter().any(|i| d.contains(i)))
}

/// Máy có key Windows nhúng trong BIOS (bảng ACPI MSDM). Không đọc nội dung key.
pub fn has_oem_key() -> bool {
    let table = u32::from_le_bytes(*b"MSDM");
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemFirmwareTable(u32::from_be_bytes(*b"ACPI"), table, null_mut(), 0) > 0 }
}

/// Số build của Windows đang chạy, ví dụ 22631.
pub fn build() -> u32 { reg_text(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|v| v.parse().ok()).unwrap_or(0) }

pub fn has_netfx3() -> bool { reg_dword(r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.5", "Install") == Some(1) }

/// Các bản Office kiểu Click-to-Run đã cài, cách nhau bằng dấu phẩy.
pub fn office_products() -> String { reg_text(r"SOFTWARE\Microsoft\Office\ClickToRun\Configuration", "ProductReleaseIds").unwrap_or_default() }

/// Tên trong "Ứng dụng đã cài": cả máy (64 và 32 bit) và riêng người dùng này.
pub fn installed_programs() -> Vec<String> {
    const KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut out = Vec::new();
    for (root, view) in [(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY), (HKEY_CURRENT_USER, 0)] {
        let mut key: HKEY = null_mut();
        if unsafe { RegOpenKeyExW(root, wide(KEY).as_ptr(), 0, KEY_READ | view, &mut key) } != 0 { continue; }
        for i in 0.. {
            let (mut name, mut len) = ([0u16; 256], 256u32);
            if unsafe { RegEnumKeyExW(key, i, name.as_mut_ptr(), &mut len, null_mut(), null_mut(), null_mut(), null_mut()) } != 0 { break; }
            let (mut buf, mut size) = ([0u16; 512], 1024u32);
            if unsafe { RegGetValueW(key, name.as_ptr(), wide("DisplayName").as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut size) } == 0 {
                out.push(String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(512)]));
            }
        }
        unsafe { RegCloseKey(key) };
    }
    out
}

/// Giữ máy không ngủ cho tới khi giá trị này bị huỷ.
pub struct Awake;
pub fn stay_awake() -> Awake {
    use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED) };
    Awake
}
impl Drop for Awake {
    fn drop(&mut self) { unsafe { windows_sys::Win32::System::Power::SetThreadExecutionState(windows_sys::Win32::System::Power::ES_CONTINUOUS) }; }
}

/// Đường dẫn thật của thư mục người dùng (có thể đã chuyển sang ổ khác hoặc OneDrive). name: tên trong "User Shell Folders".
pub fn user_folder(name: &str) -> Option<String> {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders";
    let (mut buf, mut size) = ([0u16; 1024], 2048u32);
    // RRF_RT_REG_SZ tự thay %USERPROFILE%.
    let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut size) };
    (rc == 0).then(|| String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(1024)]))
}

/// Giờ máy, dạng 20261230-221530.
pub fn local_time() -> String {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
