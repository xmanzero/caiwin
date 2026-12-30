//! Sinh Unattend.xml cho kiểu cài bung image: chỉ dùng pha specialize và oobeSystem.
pub struct Unattend<'a> {
    pub computer_name: &'a str,
    pub user: &'a str,
    pub password: &'a str,
    pub time_zone: &'a str,
    /// Lệnh chạy ở lần đăng nhập đầu tiên (khởi chạy post-agent).
    pub first_logon: &'a [&'a str],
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
        format!(r#"<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
<settings pass="specialize">
<component name="Microsoft-Windows-Shell-Setup" {COMPONENT}><ComputerName>{name}</ComputerName><TimeZone>{tz}</TimeZone></component>
<component name="Microsoft-Windows-Deployment" {COMPONENT}><RunSynchronous><RunSynchronousCommand wcm:action="add"><Order>1</Order><Path>reg add HKLM\SYSTEM\CurrentControlSet\Control\BitLocker /v PreventDeviceEncryption /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand></RunSynchronous></component>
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
        let x = Unattend { computer_name: "PC", user: "A&B", password: "<\">", time_zone: "SE Asia Standard Time", first_logon: &["a && b"] }.to_xml();
        assert!(x.contains("<Username>A&amp;B</Username>") && x.contains("<Value>&lt;&quot;&gt;</Value>") && x.contains("a &amp;&amp; b"));
    }
}
