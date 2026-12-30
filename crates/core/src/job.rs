//! Hợp đồng giữa ứng dụng chính, pe-agent và post-agent: job.json và state.json trong vùng tạm.
use crate::disk::PartitionRef;
use serde::{Deserialize, Serialize};

pub const JOB_VERSION: u32 = 1;
/// Thư mục ở gốc phân vùng tạm. Có job.json bên trong thì đó là vùng tạm.
pub const STAGE_DIR: &str = "CaiWin.tmp";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub version: u32,
    /// Mã riêng của lần cài này; state.json của lần khác sẽ không được dùng.
    pub id: String,
    /// Phân vùng sẽ bị XOÁ SẠCH để cài Windows.
    pub target: PartitionRef,
    /// Phân vùng khởi động: EFI, hoặc phân vùng active của máy BIOS cũ. Trên MBR có thể chính là phân vùng cài.
    #[serde(alias = "efi")]
    pub boot: PartitionRef,
    pub image: Image,
    /// Tên file unattend trong vùng tạm.
    pub unattend: Option<String>,
    /// Thư mục driver trong vùng tạm, nạp vào Windows mới sau khi bung image.
    #[serde(default)]
    pub drivers: Vec<String>,
    /// File và thư mục trong vùng tạm chép sang AFTER_DIR của Windows mới: phần mềm, phần đã chọn ở Tab 3.
    #[serde(default)]
    pub carry: Vec<String>,
    /// Vùng tạm là phân vùng riêng do thu nhỏ ổ Windows: Windows mới phải xoá nó đi.
    #[serde(default)]
    pub temp_stage: Option<TempStage>,
    /// Ký tự của các ổ khác trong Windows cũ, để Windows mới trả lại đúng như trước.
    #[serde(default)]
    pub letters: Vec<DriveLetter>,
    /// GUID mục khởi động WinPE trong BCD, để đặt làm mặc định trước khi format.
    pub pe_boot_entry: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveLetter { pub letter: char, pub partition: PartitionRef }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Image { pub file: String, pub index: u32, pub sha256: String }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TempStage {
    pub partition: PartitionRef,
    /// Số MB đã lấy của ổ Windows, để trả lại đúng bằng đó.
    pub shrunk_mb: u64,
}

/// Thư mục trong Windows mới chứa chương trình dọn dẹp và nhật ký.
pub const AFTER_DIR: &str = "ProgramData\\CaiWin";

/// Tên file trong vùng tạm không được trỏ ra ngoài.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['\\', '/', ':'])
}

impl Job {
    pub fn parse(text: &str) -> Result<Self, String> {
        #[derive(Deserialize)] struct Head { version: u32 }
        let head: Head = serde_json::from_str(text).map_err(|e| format!("job.json hỏng: {e}"))?;
        if head.version != JOB_VERSION { return Err(format!("job.json phiên bản {} không hỗ trợ", head.version)); }
        let job: Job = serde_json::from_str(text).map_err(|e| format!("job.json hỏng: {e}"))?;
        if job.id.is_empty() { return Err("job.json thiếu mã lần cài".into()); }
        if job.target == job.boot && !job.target.id.is_mbr() { return Err("phân vùng cài trùng phân vùng EFI".into()); }
        if job.target.id.is_mbr() != job.boot.id.is_mbr() { return Err("phân vùng cài và phân vùng khởi động khác kiểu".into()); }
        if job.temp_stage.as_ref().is_some_and(|t| t.partition == job.target || t.partition == job.boot || t.shrunk_mb == 0) { return Err("vùng tạm không hợp lệ".into()); }
        if job.image.index == 0 || job.image.sha256.len() != 64 { return Err("thông tin image không hợp lệ".into()); }
        if !plain_name(&job.image.file) || !job.unattend.as_deref().is_none_or(plain_name) || !job.drivers.iter().chain(&job.carry).all(|d| plain_name(d)) { return Err("tên file trong job.json không hợp lệ".into()); }
        Ok(job)
    }
}

/// Tiến độ bền vững. `Installing` nghĩa là đã qua điểm không thể quay lại.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase { #[default] Pending, Installing, Installed }

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State { pub job_id: String, pub phase: Phase, pub attempts: u32 }

impl State {
    /// Trạng thái còn sót của lần cài trước coi như chưa có gì.
    pub fn for_job(self, job: &Job) -> Self {
        if self.job_id == job.id { self } else { Self { job_id: job.id.clone(), ..Self::default() } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn json(version: u32, efi_part: &str, file: &str) -> String {
        format!(r#"{{"version":{version},"id":"lan-2",
          "target":{{"style":"gpt","disk_guid":"D","partition_guid":"W","offset":1,"size":2}},
          "efi":{{"style":"gpt","disk_guid":"D","partition_guid":"{efi_part}","offset":1,"size":2}},
          "image":{{"file":"{file}","index":6,"sha256":"{}"}},"unattend":null,"pe_boot_entry":null}}"#, "a".repeat(64))
    }
    #[test] fn doc_job_hop_le() { assert_eq!(Job::parse(&json(1, "E", "install.wim")).unwrap().image.index, 6); }
    #[test] fn vung_tam_khong_duoc_trung_o_cai() {
        let with = |p: &str| Job::parse(&json(1, "E", "install.wim").replace(r#""unattend""#, &format!(
            r#""temp_stage":{{"partition":{{"style":"gpt","disk_guid":"D","partition_guid":"{p}","offset":1,"size":2}},"shrunk_mb":9}},"unattend""#)));
        assert_eq!(with("T").unwrap().temp_stage.unwrap().shrunk_mb, 9);
        assert!(with("W").is_err() && with("E").is_err());
    }
    #[test] fn driver_khong_duoc_tro_ra_ngoai() {
        let with = |d: &str| Job::parse(&json(1, "E", "install.wim").replace(r#""unattend""#, &format!(r#""drivers":["{d}"],"unattend""#)));
        assert_eq!(with("driver-may").unwrap().drivers, ["driver-may"]);
        assert!(with("..").is_err());
    }
    #[test] fn trang_thai_lan_cai_truoc_bi_bo_qua() {
        let job = Job::parse(&json(1, "E", "install.wim")).unwrap();
        let done = |id: &str| State { job_id: id.into(), phase: Phase::Installed, attempts: 1 }.for_job(&job);
        assert_eq!(done("lan-1").phase, Phase::Pending);
        assert_eq!(done("lan-1").job_id, "lan-2");
        assert_eq!(done("lan-2").phase, Phase::Installed);
    }
    #[test] fn tu_choi_phien_ban_la() { assert!(Job::parse(&json(2, "E", "install.wim")).unwrap_err().contains("phiên bản 2")); }
    #[test] fn tu_choi_target_trung_efi() { assert!(Job::parse(&json(1, "W", "install.wim")).is_err()); }
    #[test] fn mbr_duoc_khoi_dong_tu_chinh_o_cai() {
        let mbr = |t: String| t.replace(r#""style":"gpt","disk_guid":"D","partition_guid":"W""#, r#""style":"mbr","disk_signature":7"#);
        assert!(Job::parse(&mbr(json(1, "W", "install.wim"))).is_ok());
        assert!(Job::parse(&mbr(json(1, "E", "install.wim"))).is_err()); // ổ cài MBR, khởi động GPT
    }
    #[test] fn tu_choi_duong_dan_ra_ngoai() {
        for f in ["..\\\\x.wim", "C:x.wim", "a/b.wim", ".."] { assert!(Job::parse(&json(1, "E", f)).is_err(), "{f}"); }
    }
}
