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

fn read_disk(number: u32) -> io::Result<Vec<Partition>> {
    let disk = open_device(&format!(r"\\.\PhysicalDrive{number}"))?;
    let buf = query(&disk, IOCTL_DISK_GET_DRIVE_LAYOUT_EX, 64 * 1024)?;
    // An toàn: bộ đệm 64 KB đủ cho hơn 400 phân vùng, và Windows vừa điền PartitionCount phần tử.
    unsafe {
        let layout = buf.as_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>();
        let count = (*layout).PartitionCount as usize;
        let entries = std::slice::from_raw_parts((&raw const (*layout).PartitionEntry).cast::<PARTITION_INFORMATION_EX>(), count);
        Ok(entries.iter().filter(|p| p.PartitionLength > 0).filter_map(|p| {
            let id = match p.PartitionStyle {
                PARTITION_STYLE_GPT => PartitionId::Gpt { disk_guid: guid(&(*layout).Anonymous.Gpt.DiskId), partition_guid: guid(&p.Anonymous.Gpt.PartitionId) },
                PARTITION_STYLE_MBR if p.Anonymous.Mbr.PartitionType != 0 => PartitionId::Mbr { disk_signature: (*layout).Anonymous.Mbr.Signature },
                _ => return None,
            };
            let is_efi = p.PartitionStyle == PARTITION_STYLE_GPT && guid(&p.Anonymous.Gpt.PartitionType) == EFI_SYSTEM;
            Some(Partition { disk_number: number, is_efi, reference: PartitionRef { id, offset: p.StartingOffset as u64, size: p.PartitionLength as u64 } })
        }).collect())
    }
}

/// Mọi phân vùng trên mọi đĩa đọc được.
pub fn partitions() -> Vec<Partition> {
    (0..64).filter_map(|n| read_disk(n).ok()).flatten().collect()
}
