//! Nhận diện phân vùng. Ký tự ổ, số thứ tự đĩa và nhãn KHÔNG được dùng để nhận diện:
//! cả ba đều có thể khác đi khi vào WinPE.
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "style", rename_all = "lowercase")]
pub enum PartitionId {
    Gpt { disk_guid: String, partition_guid: String },
    Mbr { disk_signature: u32 },
}

impl PartitionId { pub fn is_mbr(&self) -> bool { matches!(self, Self::Mbr { .. }) } }

/// Tham chiếu lưu trong job.json: phải khớp TẤT CẢ các trường.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartitionRef {
    #[serde(flatten)]
    pub id: PartitionId,
    pub offset: u64,
    pub size: u64,
}

/// Phân vùng đọc được trên máy lúc này.
#[derive(Debug, Clone)]
pub struct Partition {
    pub disk_number: u32,
    /// Máy khởi động từ phân vùng này: EFI System (GPT) hoặc phân vùng active (MBR).
    pub boots: bool,
    pub reference: PartitionRef,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LocateError { NotFound, Moved { offset: u64, size: u64 }, Ambiguous(usize) }

impl fmt::Display for LocateError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "không tìm thấy phân vùng đã chọn"),
            Self::Moved { offset, size } => write!(f, "phân vùng đã đổi vị trí hoặc dung lượng (offset {offset}, {size} byte)"),
            Self::Ambiguous(n) => write!(f, "có {n} phân vùng trùng định danh (đĩa nhân bản?), hãy rút bớt đĩa"),
        }
    }
}

fn same_id(a: &PartitionId, b: &PartitionId) -> bool {
    match (a, b) {
        (PartitionId::Gpt { disk_guid: d1, partition_guid: p1 }, PartitionId::Gpt { disk_guid: d2, partition_guid: p2 }) =>
            d1.eq_ignore_ascii_case(d2) && p1.eq_ignore_ascii_case(p2),
        (PartitionId::Mbr { disk_signature: a }, PartitionId::Mbr { disk_signature: b }) => a == b,
        _ => false,
    }
}

/// Tìm đúng một phân vùng khớp hoàn toàn; mọi trường hợp mập mờ đều là lỗi.
pub fn locate<'a>(all: &'a [Partition], want: &PartitionRef) -> Result<&'a Partition, LocateError> {
    let same: Vec<_> = all.iter().filter(|p| same_id(&p.reference.id, &want.id)).collect();
    let exact: Vec<_> = same.iter().filter(|p| p.reference.offset == want.offset && p.reference.size == want.size).collect();
    match (exact.len(), same.first(), &want.id) {
        (1, ..) => Ok(exact[0]),
        (0, Some(p), PartitionId::Gpt { .. }) => Err(LocateError::Moved { offset: p.reference.offset, size: p.reference.size }),
        (0, ..) => Err(LocateError::NotFound),
        (n, ..) => Err(LocateError::Ambiguous(n)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn gpt(n: u32, d: &str, p: &str, offset: u64, size: u64) -> Partition {
        Partition { disk_number: n, boots: false, reference: PartitionRef { id: PartitionId::Gpt { disk_guid: d.into(), partition_guid: p.into() }, offset, size } }
    }
    fn mbr(n: u32, sig: u32, offset: u64, size: u64) -> Partition {
        Partition { disk_number: n, boots: false, reference: PartitionRef { id: PartitionId::Mbr { disk_signature: sig }, offset, size } }
    }

    #[test] fn tim_dung_du_so_dia_va_chu_hoa_thuong_thay_doi() {
        let now = [gpt(1, "AA", "P1", 10, 100), gpt(1, "AA", "P2", 110, 100)];
        assert_eq!(locate(&now, &gpt(0, "aa", "p2", 110, 100).reference).unwrap().reference.offset, 110);
    }
    #[test] fn doi_vi_tri_hoac_dung_luong_thi_dung() {
        let now = [gpt(0, "AA", "P1", 10, 90)];
        assert_eq!(locate(&now, &gpt(0, "AA", "P1", 10, 100).reference).unwrap_err(), LocateError::Moved { offset: 10, size: 90 });
    }
    #[test] fn dia_nhan_ban_thi_dung() {
        let now = [gpt(0, "AA", "P1", 10, 100), gpt(1, "AA", "P1", 10, 100)];
        assert_eq!(locate(&now, &now[0].reference).unwrap_err(), LocateError::Ambiguous(2));
    }
    #[test] fn dia_khac_cung_vi_tri_khong_bi_nham() {
        let now = [gpt(0, "BB", "P1", 10, 100)];
        assert_eq!(locate(&now, &gpt(0, "AA", "P1", 10, 100).reference).unwrap_err(), LocateError::NotFound);
    }
    #[test] fn mbr_phan_biet_bang_vi_tri() {
        let now = [mbr(0, 7, 10, 100), mbr(0, 7, 110, 100), mbr(1, 8, 10, 100)];
        assert_eq!(locate(&now, &mbr(9, 7, 110, 100).reference).unwrap().reference.offset, 110);
        assert_eq!(locate(&now, &mbr(9, 7, 500, 100).reference).unwrap_err(), LocateError::NotFound);
        assert_eq!(locate(&now, &gpt(0, "AA", "P1", 10, 100).reference).unwrap_err(), LocateError::NotFound);
    }
}
