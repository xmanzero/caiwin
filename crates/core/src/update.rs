//! Tin về bản phát hành, có chữ ký Ed25519.
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;

/// Đi kèm phần được ký, để chữ ký này không dùng được vào việc khác.
const CONTEXT: &str = "caiwin-update-v1\n";

/// File cap-nhat.json. data là chuỗi đúng từng byte đã ký.
#[derive(Deserialize)]
pub struct Bundle { pub data: String, pub sig: String }

#[derive(Deserialize, Clone, Debug)]
pub struct Release { pub version: String, pub zip: String, pub sha256: String, pub bytes: u64, pub notes: String }

fn bytes<const N: usize>(hex: &str) -> Option<[u8; N]> {
    if hex.len() != N * 2 || !hex.is_ascii() { return None; }
    let mut out = [0; N];
    for (n, b) in out.iter_mut().enumerate() { *b = u8::from_str_radix(&hex[n * 2..n * 2 + 2], 16).ok()?; }
    Some(out)
}

fn parts(v: &str) -> Option<[u32; 3]> { v.split('.').map(|p| p.parse().ok()).collect::<Option<Vec<_>>>()?.try_into().ok() }

impl Bundle {
    /// Chỉ trả về khi chữ ký đúng và nội dung hợp lệ.
    pub fn open(&self, key: &str) -> Option<Release> {
        let key = VerifyingKey::from_bytes(&bytes(key)?).ok()?;
        key.verify_strict(format!("{CONTEXT}{}", self.data).as_bytes(), &Signature::from_bytes(&bytes(&self.sig)?)).ok()?;
        let r: Release = serde_json::from_str(&self.data).ok()?;
        let plain = r.zip.ends_with(".zip") && r.zip.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c));
        (plain && parts(&r.version).is_some()).then_some(r)
    }
}

impl Release {
    pub fn newer_than(&self, now: &str) -> bool { parts(&self.version).zip(parts(now)).is_some_and(|(a, b)| a > b) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    const DATA: &str = r#"{"version":"0.10.0","zip":"caiwin-v0.10.0-x64.zip","sha256":"00","bytes":1,"notes":"x"}"#;
    fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }
    fn signed(k: &SigningKey, data: &str) -> Bundle { Bundle { data: data.into(), sig: hex(&k.sign(format!("{CONTEXT}{data}").as_bytes()).to_bytes()) } }
    #[test] fn chi_nhan_dung_chu_ky() {
        let (k, other) = (SigningKey::from_bytes(&[7; 32]), SigningKey::from_bytes(&[8; 32]));
        let key = hex(k.verifying_key().as_bytes());
        assert!(signed(&k, DATA).open(&key).is_some());
        assert!(signed(&other, DATA).open(&key).is_none());
        let mut b = signed(&k, DATA);
        b.data = b.data.replace("0.10.0", "0.11.0");
        assert!(b.open(&key).is_none());
        assert!(signed(&k, &DATA.replace("caiwin-v0.10.0-x64", "../x")).open(&key).is_none());
    }
    /// Chữ ký do tools/release.py (Python) tạo, khoá thử là 32 byte 7.
    #[test] fn khop_voi_cong_cu_phat_hanh() {
        let b = Bundle { data: r#"{"version":"9.9.9","zip":"a.zip","sha256":"00","bytes":1,"notes":"x"}"#.into(), sig: "57ef963cfe67403b30ca30762e46279fa2763d2a1fbb6d89bef4566695595eee478de82a2f8202d5eafd4e55ec31c6c0d432e52ac7dbb61bf4269836d397690f".into() };
        assert!(b.open("ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c").is_some());
    }
    #[test] fn so_phien_ban_theo_so() {
        let r = |v: &str| Release { version: v.into(), zip: String::new(), sha256: String::new(), bytes: 0, notes: String::new() };
        assert!(r("0.10.0").newer_than("0.9.9") && !r("0.4.0").newer_than("0.4.0") && !r("0.3.9").newer_than("0.4.0") && !r("x").newer_than("0.4.0"));
    }
}
