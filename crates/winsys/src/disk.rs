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

/// Số thứ tự của phân vùng trong bảng phân vùng.
pub(crate) fn slot(p: &Partition) -> io::Result<u32> {
    let buf = layout(p.disk_number)?;
    // An toàn: như read_disk.
    let all = unsafe { let l = buf.as_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>(); std::slice::from_raw_parts((&raw const (*l).PartitionEntry).cast::<PARTITION_INFORMATION_EX>(), (*l).PartitionCount as usize) };
    all.iter().find(|e| e.StartingOffset as u64 == p.reference.offset && e.PartitionLength as u64 == p.reference.size).map(|e| e.PartitionNumber).ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// Số byte mỗi sector. DISK_GEOMETRY_EX: BytesPerSector nằm ở byte 20.
pub(crate) fn sector(number: u32) -> io::Result<u64> {
    let n = query(&open_device(&format!(r"\\.\PhysicalDrive{number}"))?, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, 1024)?[2] >> 32;
    if n == 0 { Err(io::ErrorKind::InvalidData.into()) } else { Ok(n) }
}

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

/// STORAGE_DEVICE_DESCRIPTOR của đĩa. BusType ở byte 28, RemovableMedia ở byte 10.
fn descriptor(number: u32) -> io::Result<Vec<u8>> {
    let disk = open_device(&format!(r"\\.\PhysicalDrive{number}"))?;
    // PropertyId = StorageDeviceProperty (0), QueryType = PropertyStandardQuery (0).
    let (ask, mut out, mut got) = ([0u32; 3], [0u32; 256], 0);
    let ok = unsafe { DeviceIoControl(disk.as_raw_handle(), IOCTL_STORAGE_QUERY_PROPERTY, ask.as_ptr().cast(), 12, out.as_mut_ptr().cast(), 1024, &mut got, null_mut()) };
    if ok == 0 || got < 32 { return Err(io::Error::last_os_error()); }
    let mut bytes: Vec<u8> = out.iter().flat_map(|w| w.to_ne_bytes()).collect();
    bytes.truncate((got as usize).min(1024));
    Ok(bytes)
}

fn external(d: &[u8]) -> bool {
    const FIREWIRE: u8 = 4;
    const USB: u8 = 7;
    const SD: u8 = 12;
    matches!(d[28], FIREWIRE | USB | SD)
}

/// Đĩa cắm ngoài (USB, FireWire, thẻ SD). Không đọc được thì coi là cắm ngoài cho an toàn.
pub fn is_external(number: u32) -> bool { descriptor(number).map_or(true, |d| external(&d)) }

/// Một ổ cứng vật lý, kể cả ổ mới chưa chia phân vùng.
#[derive(Debug, Clone)]
pub struct Disk {
    pub number: u32, pub size: u64, pub model: String, pub serial: String,
    pub external: bool,
    /// USB nhỏ, thẻ nhớ.
    pub removable: bool,
    /// Đĩa động hoặc Storage Spaces: một ổ logic có thể trải trên nhiều đĩa.
    pub dynamic: bool,
}

impl Disk {
    /// Để chắc chắn vẫn là ổ người dùng đã chọn: số thứ tự đổi được khi cắm rút ổ.
    pub fn id(&self) -> String { format!("{}|{}|{}|{}", self.number, self.size, self.model, self.serial) }
}

pub fn disks() -> Vec<Disk> {
    (0..64).filter_map(|number| {
        let d = descriptor(number).ok()?;
        // DISK_GEOMETRY_EX: DiskSize nằm ở byte 24. Đầu đọc thẻ trống thì lệnh này lỗi.
        let size = query(&open_device(&format!(r"\\.\PhysicalDrive{number}")).ok()?, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, 1024).ok()?[3];
        let text = |at: usize| {
            let from = u32::from_ne_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]]) as usize;
            if from == 0 { return String::new(); }
            let raw: Vec<u8> = d.iter().skip(from).copied().take_while(|&b| b != 0).collect();
            String::from_utf8_lossy(&raw).split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let model = [text(12), text(16)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
        Some(Disk { number, size, model, serial: text(24), external: external(&d), removable: d[10] != 0, dynamic: is_dynamic(number) })
    }).collect()
}

/// Không đọc được bảng phân vùng thì coi là đĩa động, để không ai xoá nhầm.
fn is_dynamic(number: u32) -> bool {
    const TYPES: [&str; 3] = ["5808c8aa-7e8f-42e0-85d2-e1e90434cfb3", "af9b60a0-1431-4f62-bc68-3311714a69ad", "e75caf8f-f680-4cee-afa3-b001e56efc2d"];
    let read = || -> io::Result<bool> {
        let buf = layout(number)?;
        // An toàn: như read_disk.
        unsafe {
            let l = buf.as_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>();
            let all = std::slice::from_raw_parts((&raw const (*l).PartitionEntry).cast::<PARTITION_INFORMATION_EX>(), (*l).PartitionCount as usize);
            Ok(all.iter().any(|p| match p.PartitionStyle {
                PARTITION_STYLE_GPT => TYPES.contains(&guid(&p.Anonymous.Gpt.PartitionType).as_str()),
                PARTITION_STYLE_MBR => p.Anonymous.Mbr.PartitionType == 0x42,
                _ => false,
            }))
        }
    };
    read().unwrap_or(true)
}

/// Phân vùng mã hoá BitLocker, kể cả đang mở khoá: đọc thẳng từ đĩa nên thấy dữ liệu thô. Cần quyền quản trị.
pub fn is_bitlocker(p: &Partition) -> io::Result<bool> {
    let disk = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).open(format!(r"\\.\PhysicalDrive{}", p.disk_number))?;
    let mut sector = [0u8; 4096];
    let n = std::os::windows::fs::FileExt::seek_read(&disk, &mut sector, p.reference.offset)?;
    Ok(n >= 11 && &sector[3..11] == b"-FVE-FS-")
}
