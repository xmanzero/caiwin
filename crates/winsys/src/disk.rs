//! Đọc bảng phân vùng trực tiếp từ đĩa vật lý.
use caiwin_core::disk::{Partition, PartitionId, PartitionRef};
use std::{fs::{File, OpenOptions}, io, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}, ptr::{null, null_mut}};
use windows_sys::{Win32::{Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE}, System::{IO::DeviceIoControl, Ioctl::*}}, core::GUID};

const EFI_SYSTEM: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";

/// Mở thiết bị chỉ để hỏi thông tin. access 0 là đủ cho các IOCTL metadata.
pub(crate) fn open_device(path: &str) -> io::Result<File> {
    OpenOptions::new().access_mode(0).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).open(path)
}

/// Bộ đệm u64 để các cấu trúc Windows luôn được căn chỉnh đúng.
pub(crate) fn query(device: &File, code: u32, bytes: usize) -> io::Result<Vec<u64>> {
    let mut buf = vec![0u64; bytes.div_ceil(8)];
    let mut got = 0;
    let ok = unsafe {
        DeviceIoControl(device.as_raw_handle(), code, null(), 0, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut got, null_mut())
    };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(buf) }
}

fn guid(g: &GUID) -> String {
    let d = g.data4;
    format!("{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}", g.data1, g.data2, g.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7])
}

/// Đĩa MBR đã đủ 4 phân vùng chính (tính cả vỏ phân vùng mở rộng): không tạo thêm được.
pub fn is_full(number: u32) -> bool {
    let count = || -> io::Result<usize> {
        let buf = layout(number)?;
        // An toàn: như read_disk. Bốn phần tử đầu của đĩa MBR là bảng phân vùng chính.
        unsafe {
            let l = buf.as_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>();
            if (*l).PartitionStyle != PARTITION_STYLE_MBR as u32 { return Ok(0); }
            let first = std::slice::from_raw_parts((&raw const (*l).PartitionEntry).cast::<PARTITION_INFORMATION_EX>(), ((*l).PartitionCount as usize).min(4));
            Ok(first.iter().filter(|p| p.Anonymous.Mbr.PartitionType != 0).count())
        }
    };
    count().is_ok_and(|n| n >= 4)
}

fn layout(number: u32) -> io::Result<Vec<u64>> { query(&open_device(&format!(r"\\.\PhysicalDrive{number}"))?, IOCTL_DISK_GET_DRIVE_LAYOUT_EX, 64 * 1024) }

fn read_disk(number: u32) -> io::Result<Vec<Partition>> {
    let buf = layout(number)?;
    // An toàn: bộ đệm 64 KB đủ cho hơn 400 phân vùng, và Windows vừa điền PartitionCount phần tử.
    unsafe {
        let layout = buf.as_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>();
        let count = (*layout).PartitionCount as usize;
        let entries = std::slice::from_raw_parts((&raw const (*layout).PartitionEntry).cast::<PARTITION_INFORMATION_EX>(), count);
        Ok(entries.iter().filter(|p| p.PartitionLength > 0).filter_map(|p| {
            let id = match p.PartitionStyle {
                PARTITION_STYLE_GPT => PartitionId::Gpt { disk_guid: guid(&(*layout).Anonymous.Gpt.DiskId), partition_guid: guid(&p.Anonymous.Gpt.PartitionId) },
                // 5, 0F, 85: vỏ của phân vùng mở rộng, các ổ logic bên trong được liệt kê riêng.
                PARTITION_STYLE_MBR if !matches!(p.Anonymous.Mbr.PartitionType, 0 | 5 | 0x0F | 0x85) => PartitionId::Mbr { disk_signature: (*layout).Anonymous.Mbr.Signature },
                _ => return None,
            };
            let boots = if id.is_mbr() { p.Anonymous.Mbr.BootIndicator } else { guid(&p.Anonymous.Gpt.PartitionType) == EFI_SYSTEM };
            Some(Partition { disk_number: number, boots, reference: PartitionRef { id, offset: p.StartingOffset as u64, size: p.PartitionLength as u64 } })
        }).collect())
    }
}

/// Mọi phân vùng trên mọi đĩa đọc được.
pub fn partitions() -> Vec<Partition> {
    (0..64).filter_map(|n| read_disk(n).ok()).flatten().collect()
}

/// Đĩa cắm ngoài (USB, FireWire, thẻ SD). Không đọc được thì coi là cắm ngoài cho an toàn.
pub fn is_external(number: u32) -> bool {
    let read = || -> io::Result<i32> {
        let disk = open_device(&format!(r"\\.\PhysicalDrive{number}"))?;
        // PropertyId = StorageDeviceProperty (0), QueryType = PropertyStandardQuery (0).
        let (ask, mut out, mut got) = ([0u32; 3], [0u32; 256], 0);
        let ok = unsafe { DeviceIoControl(disk.as_raw_handle(), IOCTL_STORAGE_QUERY_PROPERTY, ask.as_ptr().cast(), 12, out.as_mut_ptr().cast(), 1024, &mut got, null_mut()) };
        // STORAGE_DEVICE_DESCRIPTOR: BusType nằm ở byte 28.
        if ok == 0 || got < 32 { Err(io::Error::last_os_error()) } else { Ok(out[7] as i32) }
    };
    const FIREWIRE: i32 = 4;
    const USB: i32 = 7;
    const SD: i32 = 12;
    read().map_or(true, |bus| matches!(bus, FIREWIRE | USB | SD))
}

/// Phân vùng mã hoá BitLocker, kể cả đang mở khoá: đọc thẳng từ đĩa nên thấy dữ liệu thô. Cần quyền quản trị.
pub fn is_bitlocker(p: &Partition) -> io::Result<bool> {
    let disk = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).open(format!(r"\\.\PhysicalDrive{}", p.disk_number))?;
    let mut sector = [0u8; 4096];
    let n = std::os::windows::fs::FileExt::seek_read(&disk, &mut sector, p.reference.offset)?;
    Ok(n >= 11 && &sector[3..11] == b"-FVE-FS-")
}
