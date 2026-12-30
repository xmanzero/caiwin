//! Danh mục phần mềm, Office, tuỳ chỉnh, ứng dụng rác (danh-muc.json) và phần đã chọn (sau-cai.json).
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const VERSION: u32 = 1;
/// Tên file cạnh chương trình; không có thì dùng bản đi kèm bên trong.
pub const CATALOG_FILE: &str = "danh-muc.json";
/// Phần đã chọn, đi cùng lần cài sang Windows mới.
pub const CHOSEN_FILE: &str = "sau-cai.json";
/// Thư mục bộ cài phần mềm trong vùng tạm và trong Windows mới.
pub const PAYLOAD_DIR: &str = "phan-mem";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub version: u32,
    /// Office Deployment Tool.
    pub office_tool: Option<Tool>,
    /// Bộ cài Windows tải về được.
    #[serde(default)] pub windows: Vec<Windows>,
    #[serde(default)] pub apps: Vec<App>,
    #[serde(default)] pub office: Vec<Office>,
    #[serde(default)] pub tweaks: Vec<Tweak>,
    #[serde(default)] pub bloat: Vec<Bloat>,
    /// Bản sao lưu cần khôi phục vào Windows mới. Chỉ có trong sau-cai.json.
    #[serde(default)] pub restore: Option<Restore>,
}

/// file: .iso, hoặc .esd của Microsoft. Bắt buộc có sha256, nên link http cũng được (máy chủ của Microsoft, máy chủ của tiệm).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Windows { pub id: String, pub name: String, #[serde(default)] pub note: String, pub file: String, pub url: String, pub sha256: String, pub mb: u32 }

/// path: đường dẫn trong ổ, không có ký tự ổ vì Windows mới có thể đặt ký tự khác.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Restore { pub path: String, pub id: String, pub items: Vec<RestoreItem> }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreItem { pub id: String, pub name: String }

/// File tải về phải khớp sha256 hoặc đúng chữ ký số của signer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool { pub file: String, pub url: String, pub mb: u32, #[serde(default)] pub signer: Option<String>, #[serde(default)] pub sha256: Option<String> }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    pub id: String, pub name: String,
    #[serde(default)] pub note: String,
    /// Tên file trong thư mục kho.
    pub file: String,
    #[serde(default)] pub url: Option<String>,
    pub mb: u32,
    #[serde(default)] pub signer: Option<String>,
    #[serde(default)] pub sha256: Option<String>,
    pub install: Install,
    /// Tên hiện trong "Ứng dụng đã cài" (phần đầu); nhiều tên cách nhau bằng |.
    #[serde(default)] pub installed: Option<String>,
    #[serde(default)] pub recommend: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Install {
    /// Chạy file .exe với tham số này.
    Exe(String),
    /// msiexec /i ... /qn, kèm tham số thêm nếu có.
    Msi(String),
    /// Giải nén vào Program Files, tạo lối tắt.
    Zip { exe: String, #[serde(default)] startup: bool },
    /// .NET 3.5 từ sources\sxs của bộ cài.
    Netfx3,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Office {
    pub id: String, pub name: String, pub product: String, pub channel: String,
    /// Thư mục của kênh này trên máy chủ Microsoft, để tự tải file lớn bằng nhiều kết nối. Không có thì công cụ Office tự tải hết.
    #[serde(default)] pub cdn: Option<String>,
    #[serde(default)] pub note: String, pub mb: u32,
    /// Các ứng dụng có trong bản này, theo tên của Office Deployment Tool.
    pub parts: Vec<String>,
    /// Ứng dụng sẽ cài. Trống trong danh-muc.json, chỉ có trong sau-cai.json.
    #[serde(default)] pub chosen: Vec<String>,
}

/// Ứng dụng Office chọn sẵn.
pub const OFFICE_DEFAULT: [&str; 3] = ["Word", "Excel", "PowerPoint"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tweak {
    pub id: String, pub name: String,
    #[serde(default)] pub note: String,
    #[serde(rename = "do")] pub steps: Vec<Op>,
    #[serde(default)] pub recommend: bool,
    /// Giảm bảo mật: giao diện tô khác màu.
    #[serde(default)] pub risk: bool,
    #[serde(default)] pub reboot: bool,
    /// Bản Windows thấp nhất dùng được.
    #[serde(default)] pub min_build: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Op { Reg(Reg), Run(String) }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reg { pub key: String, pub name: String, #[serde(default)] pub dword: Option<u32>, #[serde(default)] pub text: Option<String>, #[serde(default)] pub delete: bool }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bloat {
    pub id: String, pub name: String,
    #[serde(default)] pub note: String,
    pub packages: Vec<String>,
    #[serde(default, rename = "do")] pub steps: Vec<Op>,
    #[serde(default)] pub recommend: bool,
}

fn plain(name: &str) -> bool { !name.is_empty() && !name.contains("..") && !name.contains(['/', '\\', ':', '"', '%']) }

impl Catalog {
    pub fn parse(text: &str) -> Result<Self, String> {
        let c: Self = serde_json::from_str(text).map_err(|e| format!("{CATALOG_FILE} hỏng: {e}"))?;
        c.check()?;
        Ok(c)
    }

    fn check(&self) -> Result<(), String> {
        if self.version != VERSION { return Err(format!("{CATALOG_FILE} phiên bản {} không hỗ trợ", self.version)); }
        let mut seen = HashSet::new();
        for id in self.apps.iter().map(|a| &a.id).chain(self.office.iter().map(|o| &o.id)).chain(self.tweaks.iter().map(|t| &t.id)).chain(self.bloat.iter().map(|b| &b.id)) {
            if !plain(id) || id.contains(',') || !seen.insert(id) { return Err(format!("{CATALOG_FILE}: mã \"{id}\" trùng hoặc không hợp lệ")); }
        }
        let tool = self.office_tool.iter().map(|t| (&t.file, Some(&t.url), &t.signer, &t.sha256));
        for (file, url, signer, sha) in self.apps.iter().map(|a| (&a.file, a.url.as_ref(), &a.signer, &a.sha256)).chain(tool) {
            if !plain(file) { return Err(format!("{CATALOG_FILE}: tên file \"{file}\" không hợp lệ")); }
            if url.is_some_and(|u| !u.starts_with("https://")) { return Err(format!("{CATALOG_FILE}: link của {file} phải là https")); }
            if url.is_some() && signer.is_none() && sha.is_none() { return Err(format!("{CATALOG_FILE}: {file} có link tải thì phải có signer hoặc sha256")); }
        }
        for w in &self.windows {
            let kind = w.file.to_ascii_lowercase();
            if !plain(&w.id) || !seen.insert(&w.id) || !plain(&w.file) || !(kind.ends_with(".iso") || kind.ends_with(".esd")) || !(w.url.starts_with("https://") || w.url.starts_with("http://")) || w.sha256.len() != 64 {
                return Err(format!("{CATALOG_FILE}: bộ cài Windows \"{}\" không hợp lệ (cần file .iso hoặc .esd, link và sha256)", w.id));
            }
        }
        for o in &self.office {
            if o.parts.is_empty() || !o.parts.iter().chain(&o.chosen).all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric())) { return Err(format!("{CATALOG_FILE}: danh sách ứng dụng của {} không hợp lệ", o.name)); }
        }
        if self.office.iter().filter_map(|o| o.cdn.as_ref()).any(|u| !u.starts_with("https://") || !u.ends_with('/')) { return Err(format!("{CATALOG_FILE}: cdn của Office phải là https và kết thúc bằng /")); }
        for r in self.tweaks.iter().flat_map(|t| &t.steps).chain(self.bloat.iter().flat_map(|b| &b.steps)) {
            if let Op::Reg(r) = r { if usize::from(r.dword.is_some()) + usize::from(r.text.is_some()) + usize::from(r.delete) != 1 { return Err(format!("{CATALOG_FILE}: {} {} cần đúng một trong dword, text, delete", r.key, r.name)); } }
        }
        Ok(())
    }

    /// Chỉ giữ các mục có mã trong danh sách. Mã lạ là lỗi, để không âm thầm bỏ sót.
    /// Office: `ltsc2024` cài Word, Excel, PowerPoint; `ltsc2024:Word+Outlook` cài đúng các ứng dụng đó.
    pub fn pick(&self, ids: &[&str]) -> Result<Self, String> {
        let split: Vec<_> = ids.iter().map(|i| i.split_once(':').map_or((*i, None), |(id, p)| (id, Some(p)))).collect();
        if let Some((id, _)) = split.iter().find(|(id, p)| p.is_some() && !self.office.iter().any(|o| o.id == *id)) { return Err(format!("\"{id}\" không có ứng dụng con để chọn")); }
        let ids: Vec<_> = split.iter().map(|s| s.0).collect();
        let has = |id: &str| ids.contains(&id);
        let mut c = Self {
            version: self.version, restore: None, windows: Vec::new(), office_tool: self.office_tool.clone(),
            apps: self.apps.iter().filter(|a| has(&a.id)).cloned().collect(), office: self.office.iter().filter(|o| has(&o.id)).cloned().collect(),
            tweaks: self.tweaks.iter().filter(|t| has(&t.id)).cloned().collect(), bloat: self.bloat.iter().filter(|b| has(&b.id)).cloned().collect(),
        };
        let known = |id: &&&str| c.apps.iter().any(|a| a.id == **id) || c.office.iter().any(|a| a.id == **id) || c.tweaks.iter().any(|a| a.id == **id) || c.bloat.iter().any(|a| a.id == **id);
        if let Some(id) = ids.iter().find(|id| !known(id)) { return Err(format!("danh mục không có mục \"{id}\"")); }
        if c.office.len() > 1 { return Err("chỉ chọn được một bản Office".into()); }
        for o in &mut c.office {
            let want: Vec<&str> = split.iter().find(|s| s.0 == o.id).and_then(|s| s.1).map_or(OFFICE_DEFAULT.to_vec(), |p| p.split('+').collect());
            if let Some(x) = want.iter().find(|w| !o.parts.iter().any(|p| p == *w)) { return Err(format!("{} không có ứng dụng \"{x}\"", o.name)); }
            o.chosen = want.into_iter().map(String::from).collect();
        }
        Ok(c)
    }

    pub fn is_empty(&self) -> bool { self.apps.is_empty() && self.office.is_empty() && self.tweaks.is_empty() && self.bloat.is_empty() && self.restore.is_none() }
}

impl Office {
    /// Cấu hình cho Office Deployment Tool. source: thư mục chứa (hoặc sẽ chứa) bộ cài.
    /// Chưa chọn ứng dụng nào: cả bộ. Dùng khi tải về kho, để lần sau chọn khác đi không phải tải lại.
    pub fn config(&self, source: &str) -> String {
        let source = source.replace('&', "&amp;").replace('"', "&quot;");
        // Bỏ OneDrive cũ, Skype for Business và Teams: máy bán lẻ không dùng.
        let skip: String = ["Groove", "Lync", "Teams", "Bing"].into_iter().chain(self.parts.iter().map(String::as_str).filter(|p| !self.chosen.is_empty() && !self.chosen.iter().any(|c| c == p))).map(|a| format!("<ExcludeApp ID=\"{a}\"/>")).collect();
        format!("<Configuration><Add SourcePath=\"{source}\" OfficeClientEdition=\"64\" Channel=\"{}\"><Product ID=\"{}\"><Language ID=\"en-us\"/>{skip}</Product></Add><Display Level=\"None\" AcceptEULA=\"TRUE\"/><Property Name=\"AUTOACTIVATE\" Value=\"0\"/></Configuration>", self.channel, self.product)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const REAL: &str = include_str!("../../../configs/danh-muc.json");
    #[test] fn danh_muc_di_kem_hop_le() {
        let c = Catalog::parse(REAL).unwrap();
        assert!(c.apps.len() >= 24 && c.tweaks.len() >= 20 && c.bloat.len() >= 30);
        // Mục giảm bảo mật không bao giờ được chọn sẵn.
        assert!(c.tweaks.iter().all(|t| !(t.risk && t.recommend)));
    }
    #[test] fn chon_theo_ma() {
        let c = Catalog::parse(REAL).unwrap();
        let p = c.pick(&["chrome", "duoi-file", "solitaire"]).unwrap();
        assert_eq!((p.apps.len(), p.tweaks.len(), p.bloat.len(), p.office.len()), (1, 1, 1, 0));
        assert!(c.pick(&["khong-co"]).is_err() && c.pick(&["o365", "ltsc2024"]).is_err());
        assert!(c.pick(&[]).unwrap().is_empty());
        // sau-cai.json đọc lại được y như lúc ghi.
        assert_eq!(Catalog::parse(&serde_json::to_string(&p).unwrap()).unwrap().apps[0].file, "chrome.msi");
    }
    #[test] fn chon_ung_dung_office() {
        let c = Catalog::parse(REAL).unwrap();
        let skipped = |id: &str| { let o = c.pick(&[id]).unwrap().office.remove(0); let x = o.config("D:\\kho"); o.parts.iter().filter(|p| x.contains(&format!("ExcludeApp ID=\"{p}\""))).cloned().collect::<Vec<_>>().join(" ") };
        assert_eq!(skipped("ltsc2024"), "Outlook OneNote Access OneDrive");
        assert_eq!(skipped("ltsc2024:Word+Outlook"), "Excel PowerPoint OneNote Access OneDrive");
        assert!(!c.office[0].config("x").contains("\"Word\"")); // tải về thì lấy cả bộ
        assert!(c.pick(&["home2024:Outlook"]).is_err() && c.pick(&["ltsc2024:"]).is_err() && c.pick(&["chrome:Word"]).is_err());
        // Mọi bản đều có đủ ứng dụng chọn sẵn.
        assert!(c.office.iter().all(|o| c.pick(&[&o.id]).is_ok()));
    }
    #[test] fn tu_choi_link_khong_kiem_duoc() {
        let bad = |from: &str, to: &str| Catalog::parse(&REAL.replacen(from, to, 1)).is_err();
        assert!(bad("\"signer\": \"Google LLC\", ", "") && bad("https://dl.google", "http://dl.google") && bad("\"chrome.msi\"", "\"..\\\\chrome.msi\"") && bad("\"id\": \"coccoc\"", "\"id\": \"chrome\""));
    }
}
