//! Đọc nhóm thiết bị (ClassGuid) của gói driver từ file .inf.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Class {
    /// Bộ điều khiển ổ cứng (VMD, RAID, NVMe): thiếu thì WinPE không thấy ổ.
    Storage,
    Printer,
    Net,
    Display,
    Media,
    Other,
}

/// File .inf là UTF-16 LE có BOM hoặc ANSI; phần cần đọc chỉ gồm ký tự ASCII.
fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => String::from_utf16_lossy(&rest.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>()),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

pub fn class(bytes: &[u8]) -> Class {
    let text = decode(bytes).to_ascii_lowercase();
    let mut in_version = false;
    for line in text.lines().map(|l| l.split(';').next().unwrap_or("").trim()) {
        if line.starts_with('[') { in_version = line == "[version]"; continue; }
        let Some((k, v)) = line.split_once('=') else { continue };
        if in_version && k.trim() == "classguid" {
            return match v.trim().trim_matches('"') {
                "{4d36e97b-e325-11ce-bfc1-08002be10318}" | "{4d36e96a-e325-11ce-bfc1-08002be10318}" => Class::Storage,
                "{4d36e979-e325-11ce-bfc1-08002be10318}" => Class::Printer,
                "{4d36e972-e325-11ce-bfc1-08002be10318}" => Class::Net,
                "{4d36e968-e325-11ce-bfc1-08002be10318}" => Class::Display,
                "{4d36e96c-e325-11ce-bfc1-08002be10318}" => Class::Media,
                _ => Class::Other,
            };
        }
    }
    Class::Other
}

#[cfg(test)]
mod tests {
    use super::*;
    const VMD: &str = "; ClassGuid={x}\r\n[Version]\r\nClass = SCSIAdapter\r\nClassGUID   = {4D36E97B-E325-11CE-BFC1-08002BE10318} ; ghi chú\r\n[Khac]\r\nClassGuid={4d36e979-e325-11ce-bfc1-08002be10318}\r\n";
    #[test] fn nhan_driver_o_cung() {
        assert_eq!(class(VMD.as_bytes()), Class::Storage);
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain(VMD.encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(class(&utf16), Class::Storage);
    }
    #[test] fn nhom_khac() {
        assert_eq!(class(b"[Version]\nClassGuid={4d36e979-e325-11ce-bfc1-08002be10318}"), Class::Printer);
        assert_eq!(class(b"[Version]\nClassGuid={4d36e968-e325-11ce-bfc1-08002be10318}"), Class::Display);
        assert_eq!(class(b"[Khac]\nClassGuid={4d36e97b-e325-11ce-bfc1-08002be10318}"), Class::Other);
        assert_eq!(class(b""), Class::Other);
    }
}
