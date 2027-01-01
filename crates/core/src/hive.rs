//! Đọc file Registry của một Windows không chạy. Chỉ đọc: nạp bằng reg.exe thì Windows sẽ ghi vào file của khách.
//! Không áp dụng nhật ký .LOG: vài thay đổi cuối cùng trước khi tắt máy có thể chưa thấy.

pub struct Hive(Vec<u8>);
/// Một khoá: vị trí ô nk.
#[derive(Clone, Copy)]
pub struct Key<'a> { hive: &'a Hive, at: usize }

impl Hive {
    pub fn new(data: Vec<u8>) -> Option<Self> { data.starts_with(b"regf").then_some(Self(data)) }
    fn bytes(&self, at: usize, n: usize) -> Option<&[u8]> { self.0.get(at..at.checked_add(n)?) }
    fn u16(&self, at: usize) -> Option<usize> { Some(u16::from_le_bytes(self.bytes(at, 2)?.try_into().ok()?) as usize) }
    fn u32(&self, at: usize) -> Option<u32> { Some(u32::from_le_bytes(self.bytes(at, 4)?.try_into().ok()?)) }
    /// Địa chỉ trong file của dữ liệu một ô: bỏ 4 KB đầu file và 4 byte dung lượng ô.
    fn cell(&self, offset: u32) -> Option<usize> { (offset != u32::MAX).then_some(offset as usize + 0x1004) }
    fn key(&self, offset: u32) -> Option<Key<'_>> { let at = self.cell(offset)?; (self.bytes(at, 2)? == b"nk").then_some(Key { hive: self, at }) }
    /// path: các tên cách nhau bằng \, tính từ gốc file.
    pub fn open(&self, path: &str) -> Option<Key<'_>> { path.split('\\').try_fold(self.key(self.u32(0x24)?)?, |k, name| k.child(name)) }

    fn children(&self, list: u32, depth: u32, out: &mut Vec<u32>) -> Option<()> {
        let at = self.cell(list)?;
        let count = self.u16(at + 2)?;
        let (step, nested) = match self.bytes(at, 2)? { b"lf" | b"lh" => (8, false), b"li" => (4, false), b"ri" => (4, true), _ => return None };
        for n in 0..count {
            let v = self.u32(at + 4 + n * step)?;
            if !nested { out.push(v); } else if depth < 4 { self.children(v, depth + 1, out)?; }
        }
        Some(())
    }
}

fn text(raw: &[u8], ascii: bool) -> String {
    if ascii { return raw.iter().map(|&b| b as char).collect(); }
    let wide: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&wide[..wide.iter().position(|&c| c == 0).unwrap_or(wide.len())])
}

impl<'a> Key<'a> {
    fn name(&self) -> Option<String> { let h = self.hive; Some(text(h.bytes(self.at + 0x4C, h.u16(self.at + 0x48)?)?, h.u16(self.at + 2)? & 0x20 != 0)) }
    pub fn child(&self, name: &str) -> Option<Key<'a>> {
        let mut all = Vec::new();
        self.hive.children(self.hive.u32(self.at + 0x1C)?, 0, &mut all)?;
        all.into_iter().filter_map(|o| self.hive.key(o)).find(|k| k.name().is_some_and(|n| n.eq_ignore_ascii_case(name)))
    }
    /// Mọi giá trị: tên và dữ liệu thô. Giá trị dài hơn 16 KB thì bỏ qua.
    pub fn values(&self) -> Vec<(String, &'a [u8])> {
        let h = self.hive;
        let one = |offset: u32| -> Option<(String, &'a [u8])> {
            let at = h.cell(offset).filter(|&at| h.bytes(at, 2) == Some(b"vk"))?;
            let name = text(h.bytes(at + 0x14, h.u16(at + 2)?)?, h.u16(at + 0x10)? & 1 != 0);
            let size = h.u32(at + 4)?;
            // Bit cao nhất: dữ liệu (tối đa 4 byte) nằm ngay trong ô địa chỉ.
            let data = if size >> 31 == 1 { h.bytes(at + 8, (size & 7).min(4) as usize)? } else if size > 16344 { return None } else { h.bytes(h.cell(h.u32(at + 8)?)?, size as usize)? };
            Some((name, data))
        };
        let list = || Some((h.u32(self.at + 0x24)?, h.cell(h.u32(self.at + 0x28)?)?));
        let Some((count, at)) = list() else { return Vec::new() };
        (0..count.min(100_000) as usize).map_while(|n| h.u32(at + n * 4)).filter_map(one).collect()
    }
    pub fn text(&self, name: &str) -> Option<String> { self.values().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, d)| text(d, false)) }
    pub fn number(&self, name: &str) -> Option<u32> { self.values().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).and_then(|(_, d)| d.try_into().ok()).map(u32::from_le_bytes) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn khong_phai_registry_hoac_bi_cut_thi_khong_hong() {
        assert!(Hive::new(b"MZ".to_vec()).is_none());
        let mut data = vec![0u8; 0x1010];
        data[..4].copy_from_slice(b"regf");
        assert!(Hive::new(data.clone()).unwrap().open("A").is_none());
        data[0x24..0x28].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        assert!(Hive::new(data).unwrap().open("A").is_none());
    }
    /// File mẫu có sẵn trên mọi máy Windows.
    #[test] fn doc_duoc_registry_that() {
        let Ok(data) = std::fs::read(r"C:\Users\Default\NTUSER.DAT") else { return };
        for cut in [0x1000, 0x1100, data.len() / 3] { if let Some(h) = Hive::new(data[..cut].to_vec()) { h.open(r"Software\Microsoft\Windows").map(|k| k.values()); } }
        let h = Hive::new(data).unwrap();
        let k = h.open(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders").unwrap();
        assert_eq!(k.text("desktop").as_deref(), Some(r"%USERPROFILE%\Desktop"));
        assert!(h.open(r"Software\Khong Co").is_none());
    }
}
