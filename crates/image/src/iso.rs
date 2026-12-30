//! Gắn ISO chỉ đọc bằng VirtDisk API, không hiện ký tự ổ. Tự gỡ khi Iso bị huỷ.
use crate::wide;
use std::{io, path::Path, ptr::{null, null_mut}, time::Duration};
use windows_sys::{Win32::{Foundation::{CloseHandle, HANDLE}, Storage::Vhd::*}, core::GUID};

const MICROSOFT: GUID = GUID { data1: 0xEC984AEC, data2: 0xA0F9, data3: 0x47e9, data4: [0x90, 0x1F, 0x71, 0x41, 0x5A, 0x66, 0x34, 0x5B] };

pub struct Iso { handle: HANDLE, /** Gốc volume, dạng `\\?\Volume{...}\`. */ pub root: String }

impl Iso {
    pub fn open(file: &Path) -> io::Result<Self> {
        let check = |rc: u32| if rc == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(rc as i32)) };
        let kind = VIRTUAL_STORAGE_TYPE { DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_ISO, VendorId: MICROSOFT };
        let mut iso = Self { handle: null_mut(), root: String::new() };
        let mut path = [0u16; 260];
        let mut bytes = size_of_val(&path) as u32;
        unsafe {
            check(OpenVirtualDisk(&kind, wide(&file.to_string_lossy()).as_ptr(), VIRTUAL_DISK_ACCESS_ATTACH_RO | VIRTUAL_DISK_ACCESS_GET_INFO, 0, null(), &mut iso.handle))?;
            check(AttachVirtualDisk(iso.handle, null_mut(), ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY | ATTACH_VIRTUAL_DISK_FLAG_NO_DRIVE_LETTER, 0, null(), null()))?;
            check(GetVirtualDiskPhysicalPath(iso.handle, &mut bytes, path.as_mut_ptr()))?;
        }
        let device = String::from_utf16_lossy(&path).trim_end_matches('\0').to_owned();
        let number = device.to_ascii_uppercase().rsplit("CDROM").next().and_then(|n| n.parse().ok())
            .ok_or_else(|| io::Error::other(format!("thiết bị ISO lạ: {device}")))?;
        // Windows cần một lúc để tạo volume sau khi gắn.
        for _ in 0..50 {
            if let Some(v) = caiwin_winsys::volume::cdrom(number) { iso.root = v; return Ok(iso); }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err(io::Error::other("Windows không tạo volume cho ISO"))
    }
}

impl Drop for Iso { fn drop(&mut self) { if !self.handle.is_null() { unsafe { CloseHandle(self.handle) }; } } }
