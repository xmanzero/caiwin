//! Sinh Unattend.xml cho kiểu cài bung image: chỉ dùng pha specialize và oobeSystem.
pub struct Unattend<'a> {
    pub computer_name: &'a str,
    pub user: &'a str,
    pub password: &'a str,
    pub time_zone: &'a str,
    /// Chặn Windows tự mã hoá ổ (Device Encryption).
    pub prevent_encryption: bool,
    /// Lệnh chạy ở lần đăng nhập đầu tiên (khởi chạy post-agent).
    pub first_logon: &'a [&'a str],
}

/// Lệnh dọn dẹp bắt buộc: gỡ mục khởi động còn sót, xoá ổ cài đặt tạm.
pub const FINISH: &str = r"cmd /c if exist %ProgramData%\CaiWin\caiwin-cli.exe %ProgramData%\CaiWin\caiwin-cli.exe finish";

/// Mở cửa sổ cài phần mềm, tuỳ chỉnh. `start`: không giữ màn hình đăng nhập lại chờ.
pub const AFTER: &str = r#"cmd /c if exist %ProgramData%\CaiWin\sau-cai.json start "" %ProgramData%\CaiWin\caiwin.exe sau-cai"#;

/// Windows Setup dừng giữa chừng nếu tên không hợp lệ, nên phải chặn trước khi cài.
pub fn check_names(computer: &str, user: &str) -> Result<(), String> {
    if computer.is_empty() || computer.len() > 15 || !computer.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || computer.starts_with('-') || computer.ends_with('-') || computer.chars().all(|c| c.is_ascii_digit()) {
        return Err("Tên máy: tối đa 15 ký tự, chỉ gồm chữ không dấu, số và dấu gạch ngang".into());
    }
    const RESERVED: [&str; 6] = ["administrator", "guest", "defaultaccount", "system", "none", "wdagutilityaccount"];
    if user.trim().is_empty() || user != user.trim() || user.chars().count() > 20 || user.contains(|c: char| c.is_control() || "\\/\"[]:;|=,+*?<>@%".contains(c)) || user.ends_with('.') || RESERVED.contains(&user.to_ascii_lowercase().as_str()) || user.eq_ignore_ascii_case(computer) {
        return Err("Tài khoản: tối đa 20 ký tự, không có ký tự đặc biệt, khác tên máy và khác tên có sẵn của Windows".into());
    }
    Ok(())
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

const COMPONENT: &str = r#"processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS""#;

impl Unattend<'_> {
    pub fn to_xml(&self) -> String {
        let commands: String = self.first_logon.iter().enumerate().map(|(i, c)| format!(
            r#"<SynchronousCommand wcm:action="add"><Order>{}</Order><CommandLine>{}</CommandLine></SynchronousCommand>"#, i + 1, esc(c))).collect();
        let (name, user, pass, tz) = (esc(self.computer_name), esc(self.user), esc(self.password), esc(self.time_zone));
        let encryption = if self.prevent_encryption { format!(r#"<component name="Microsoft-Windows-Deployment" {COMPONENT}><RunSynchronous><RunSynchronousCommand wcm:action="add"><Order>1</Order><Path>reg add HKLM\SYSTEM\CurrentControlSet\Control\BitLocker /v PreventDeviceEncryption /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand></RunSynchronous></component>"#) } else { String::new() };
        format!(r#"<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
<settings pass="specialize">
<component name="Microsoft-Windows-Shell-Setup" {COMPONENT}><ComputerName>{name}</ComputerName><TimeZone>{tz}</TimeZone></component>
{encryption}
</settings>
<settings pass="oobeSystem">
<component name="Microsoft-Windows-International-Core" {COMPONENT}><InputLocale>0409:00000409</InputLocale><SystemLocale>en-US</SystemLocale><UILanguage>en-US</UILanguage><UserLocale>en-US</UserLocale></component>
<component name="Microsoft-Windows-Shell-Setup" {COMPONENT}>
<OOBE><HideEULAPage>true</HideEULAPage><HideOnlineAccountScreens>true</HideOnlineAccountScreens><HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE><ProtectYourPC>3</ProtectYourPC></OOBE>
<UserAccounts><LocalAccounts><LocalAccount wcm:action="add"><Name>{user}</Name><Group>Administrators</Group><Password><Value>{pass}</Value><PlainText>true</PlainText></Password></LocalAccount></LocalAccounts></UserAccounts>
<AutoLogon><Enabled>true</Enabled><LogonCount>1</LogonCount><Username>{user}</Username><Password><Value>{pass}</Value><PlainText>true</PlainText></Password></AutoLogon>
<FirstLogonCommands>{commands}</FirstLogonCommands>
</component>
</settings>
</unattend>
"#)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn ky_tu_dac_biet_duoc_ma_hoa() {
        let x = Unattend { computer_name: "PC", user: "A&B", password: "<\">", time_zone: "SE Asia Standard Time", prevent_encryption: true, first_logon: &["a && b"] }.to_xml();
        assert!(x.contains("<Username>A&amp;B</Username>") && x.contains("<Value>&lt;&quot;&gt;</Value>") && x.contains("a &amp;&amp; b"));
    }
}

#[cfg(test)]
mod kiem_ten {
    use super::*;
    #[test] fn ten_hop_le() {
        for (pc, user) in [("CAIWIN-GEN12", "Admin"), ("PC1", "Kỹ Thuật")] { assert!(check_names(pc, user).is_ok(), "{pc} {user}"); }
        for (pc, user) in [("", "a"), ("MAY TINH", "a"), ("MÁY", "a"), ("12345", "a"), ("ABCDEFGHIJKLMNOP", "a"), ("PC", ""), ("PC", "a/b"), ("PC", "pc"), ("PC", "Administrator"), ("PC", "a ")] {
            assert!(check_names(pc, user).is_err(), "{pc:?} {user:?}");
        }
    }
    #[test] fn mat_khau_co_ky_tu_xml() {
        let x = Unattend { computer_name: "PC", user: "A", password: "a<b&\"", time_zone: "T", prevent_encryption: false, first_logon: &[FINISH] }.to_xml();
        assert!(x.contains("a&lt;b&amp;&quot;") && !x.contains("PreventDeviceEncryption") && x.contains("caiwin-cli.exe finish"));
    }
}
