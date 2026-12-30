//! Điều kiện để một ổ được chứa file cài. Người dùng tự chọn; ở đây chỉ nói được hay không và vì sao.

#[derive(Debug, Clone)]
pub struct Drive {
    pub letter: char,
    /// Ổ sẽ bị xoá để cài Windows.
    pub target: bool,
    /// USB, thẻ nhớ: có thể bị rút ra giữa chừng.
    pub external: bool,
    pub ntfs: bool,
    pub read_only: bool,
    /// Vào WinPE sẽ bị khoá, dù trong Windows đang mở.
    pub bitlocker: bool,
    pub free: u64,
}

impl Drive {
    /// Lý do không dùng được; None là dùng được.
    pub fn problem(&self, need: u64) -> Option<String> {
        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
        if self.target { return Some("sẽ bị xoá khi cài Windows".into()); }
        if self.external { return Some("là USB hoặc thẻ nhớ, có thể bị rút ra giữa chừng".into()); }
        if self.bitlocker { return Some("đang bật BitLocker, sẽ bị khoá trong lúc cài".into()); }
        if !self.ntfs { return Some("không phải định dạng NTFS".into()); }
        if self.read_only { return Some("không ghi được".into()); }
        (self.free < need).then(|| format!("thiếu {:.1} GB (cần {:.1}, trống {:.1})", gb(need - self.free), gb(need), gb(self.free)).replace('.', ","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn ly_do_tung_truong_hop() {
        let ok = Drive { letter: 'D', target: false, external: false, ntfs: true, read_only: false, bitlocker: false, free: 9 << 30 };
        assert_eq!(ok.problem(9 << 30), None);
        assert!(ok.problem(12 << 30).unwrap().contains("thiếu 3,0 GB"));
        for (d, want) in [(Drive { target: true, ..ok.clone() }, "bị xoá"), (Drive { external: true, ..ok.clone() }, "USB"),
            (Drive { bitlocker: true, ntfs: false, ..ok.clone() }, "BitLocker"), (Drive { ntfs: false, ..ok.clone() }, "NTFS"), (Drive { read_only: true, ..ok.clone() }, "ghi")] {
            assert!(d.problem(0).unwrap().contains(want), "{want}");
        }
    }
}
