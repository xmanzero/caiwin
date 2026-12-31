//! Đọc tiến độ từ những gì dism.exe in ra.

/// DISM in `Installing 3 of 31 - ...` cho từng gói driver.
pub fn package_ratio(text: &str) -> Option<f32> {
    let mut words = text[text.rfind("Installing ")?..].split_whitespace().skip(1);
    let (n, _, all) = (words.next()?.parse::<f32>().ok()?, words.next()?, words.next()?.parse::<f32>().ok()?);
    (all > 0.0).then(|| n / all)
}

/// Lấy số phần trăm cuối cùng DISM in ra, ví dụ `[==  42.0%  ]`.
pub fn last_percent(text: &str) -> Option<f32> {
    let head = &text[..text.rfind('%')?];
    head[head.rfind(|c: char| !c.is_ascii_digit() && c != '.').map_or(0, |i| i + 1)..].parse().ok()
}

#[cfg(test)]
mod tests {
    use super::{last_percent, package_ratio};
    #[test] fn doc_tien_do_driver() {
        assert_eq!(package_ratio("Found 4 driver package(s) to install.\r\nInstalling 1 of 4 - D:\\a.inf: ok\r\nInstalling 2 of 4 - D:"), Some(0.5));
        assert_eq!(package_ratio("Installing 2 o"), None);
    }
    #[test] fn doc_phan_tram_dism() {
        assert_eq!(last_percent("[=   2.0%  ]\r[== 42.5%   "), Some(42.5));
        assert_eq!(last_percent("Deployment Image"), None);
        assert_eq!(last_percent("[100.0%]"), Some(100.0));
    }
}
