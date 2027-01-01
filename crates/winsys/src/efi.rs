//! Mục khởi động UEFI lưu trong bo mạch chủ.
use caiwin_core::disk::{Partition, PartitionId};
use std::io;
use windows_sys::Win32::{Foundation::ERROR_ENVVAR_NOT_FOUND, System::WindowsProgramming::{GetFirmwareEnvironmentVariableW, SetFirmwareEnvironmentVariableExW}};

const GLOBAL: &str = "{8BE4DF61-93CA-11D2-AA0D-00E098032B8C}";
const LOADER: &str = r"\EFI\Microsoft\Boot\bootmgfw.efi";

/// Không có biến này: Ok(None).
fn read(name: &str) -> io::Result<Option<Vec<u8>>> {
    let mut buf = vec![0u8; 16 * 1024];
    let n = unsafe { GetFirmwareEnvironmentVariableW(crate::wide(name).as_ptr(), crate::wide(GLOBAL).as_ptr(), buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n == 0 {
        let e = io::Error::last_os_error();
        return if e.raw_os_error() == Some(ERROR_ENVVAR_NOT_FOUND as i32) { Ok(None) } else { Err(e) };
    }
    buf.truncate(n as usize);
    Ok(Some(buf))
}

fn write(name: &str, data: &[u8]) -> io::Result<()> {
    // 7: lưu lại khi tắt máy, đọc được cả lúc khởi động và khi Windows chạy.
    if unsafe { SetFirmwareEnvironmentVariableExW(crate::wide(name).as_ptr(), crate::wide(GLOBAL).as_ptr(), data.as_ptr().cast(), data.len() as u32, 7) } == 0 { return Err(io::Error::last_os_error()); }
    Ok(())
}

/// GUID dạng chữ sang 16 byte như trên đĩa: ba nhóm đầu đảo thứ tự byte.
fn guid_bytes(text: &str) -> Option<[u8; 16]> {
    let hex: String = text.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || !hex.is_ascii() { return None; }
    let mut b = [0u8; 16];
    for (i, v) in b.iter_mut().enumerate() { *v = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?; }
    b[..4].reverse(); b[4..6].reverse(); b[6..8].reverse();
    Some(b)
}

fn utf16(s: &str) -> Vec<u8> { crate::wide(s).iter().flat_map(|c| c.to_le_bytes()).collect() }

/// EFI_LOAD_OPTION trỏ tới bootmgfw.efi trên phân vùng EFI. start, size tính bằng sector.
fn load_option(number: u32, start: u64, size: u64, guid: &[u8; 16]) -> Vec<u8> {
    let file = utf16(LOADER);
    let mut path = vec![4, 1, 42, 0];
    path.extend(number.to_le_bytes()); path.extend(start.to_le_bytes()); path.extend(size.to_le_bytes()); path.extend(guid);
    path.extend([2, 2]);
    path.extend([4, 4]); path.extend((file.len() as u16 + 4).to_le_bytes()); path.extend(file);
    path.extend([0x7F, 0xFF, 4, 0]);
    let mut out = 1u32.to_le_bytes().to_vec();
    out.extend((path.len() as u16).to_le_bytes()); out.extend(utf16("Windows Boot Manager")); out.extend(path);
    out
}

/// Mục có sẵn đã trỏ đúng phân vùng và đúng file này chưa.
fn points_to(entry: &[u8], guid: &[u8; 16]) -> bool {
    let name = utf16("bootmgfw.efi");
    let lower = entry.to_ascii_lowercase();
    entry.windows(16).any(|w| w == guid) && lower.windows(name.len()).any(|w| w == name)
}

fn with_first(order: &[u8], id: u16) -> Vec<u8> {
    id.to_le_bytes().into_iter().chain(order.chunks_exact(2).filter(|c| *c != id.to_le_bytes()).flatten().copied()).collect()
}

/// Đặt Windows trên phân vùng EFI này khởi động trước mọi ổ khác. Các mục khác giữ nguyên, chỉ lùi xuống sau.
pub fn boot_first(p: &Partition) -> io::Result<()> {
    let bad = |t: &str| io::Error::new(io::ErrorKind::InvalidData, t.to_owned());
    let PartitionId::Gpt { partition_guid, .. } = &p.reference.id else { return Err(bad("không phải đĩa GPT")) };
    let guid = guid_bytes(partition_guid).ok_or_else(|| bad("mã phân vùng lạ"))?;
    if !crate::file::allow("SeSystemEnvironmentPrivilege") { return Err(bad("không có quyền ghi mục khởi động")); }
    let order = read("BootOrder")?.unwrap_or_default();
    let (mut mine, mut free) = (None, None);
    // Mục đang dùng nằm trong BootOrder; số trống thì lấy số nhỏ nhất chưa có.
    for id in order.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).chain(0..0x100) {
        match read(&format!("Boot{id:04X}"))? {
            Some(e) if points_to(&e, &guid) => { mine = Some(id); break; }
            None if free.is_none() && !order.chunks_exact(2).any(|c| c == id.to_le_bytes()) => free = Some(id),
            _ => {}
        }
    }
    let id = match mine {
        Some(id) => id,
        None => {
            let id = free.ok_or_else(|| bad("hết chỗ lưu mục khởi động"))?;
            let (number, sector) = (crate::disk::slot(p)?, crate::disk::sector(p.disk_number)?);
            write(&format!("Boot{id:04X}"), &load_option(number, p.reference.offset / sector, p.reference.size / sector, &guid))?;
            id
        }
    };
    let new = with_first(&order, id);
    if new != order { write("BootOrder", &new)?; }
    // Có bo mạch nhận lệnh ghi mà không lưu.
    if read("BootOrder")?.is_some_and(|o| o.starts_with(&id.to_le_bytes())) { Ok(()) } else { Err(bad("bo mạch chủ không lưu thứ tự khởi động")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: &str = "00112233-4455-6677-8899-aabbccddeeff";

    #[test]
    fn option_layout() {
        let g = guid_bytes(G).unwrap();
        assert_eq!(g, [0x33, 0x22, 0x11, 0, 0x55, 0x44, 0x77, 0x66, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]);
        let o = load_option(1, 2048, 204800, &g);
        let path = 6 + utf16("Windows Boot Manager").len();
        assert_eq!(o.len(), path + u16::from_le_bytes([o[4], o[5]]) as usize);
        assert_eq!(o[path..path + 8], [4, 1, 42, 0, 1, 0, 0, 0]);
        // Nút thứ hai nằm ngay sau nút 42 byte, rồi tới nút kết thúc.
        let file = path + 42;
        assert_eq!(o[file..file + 2], [4, 4]);
        assert_eq!(file + u16::from_le_bytes([o[file + 2], o[file + 3]]) as usize + 4, o.len());
        assert!(o.ends_with(&[0x7F, 0xFF, 4, 0]) && points_to(&o, &g));
        assert!(!points_to(&o, &guid_bytes("10112233-4455-6677-8899-aabbccddeeff").unwrap()));
    }

    #[test]
    fn order() {
        assert_eq!(with_first(&[0, 0, 3, 0, 1, 0], 3), [3, 0, 0, 0, 1, 0]);
        assert_eq!(with_first(&[], 2), [2, 0]);
        assert!(guid_bytes("abc").is_none());
    }
}
