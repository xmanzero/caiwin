//! Sinh unattend cho máy ảo thử: vào Desktop thì ghi nhật ký ra vùng tạm rồi tắt máy.
use caiwin_core::unattend::Unattend;
fn main() {
    print!("{}", Unattend {
        computer_name: "CAIWIN-TEST", user: "KyThuat", password: "", time_zone: "SE Asia Standard Time",
        prevent_encryption: true,
        first_logon: &[
            r"cmd /c for %d in (C D E F G H) do @if exist %d:\CaiWin.tmp\job.json echo [caiwin] desktop user=%USERNAME% pc=%COMPUTERNAME% sys=%SystemDrive%>> %d:\CaiWin.tmp\caiwin.log",
            // Cho phép bài thử chạy lệnh trong "Windows cũ" ở lần khởi động sau.
            r#"schtasks /create /f /tn caiwin-test /sc onstart /ru SYSTEM /rl highest /tr "cmd /c for %d in (C D E F G H) do @if exist %d:\CaiWin.tmp\test.cmd call %d:\CaiWin.tmp\test.cmd %d:""#,
            r"cmd /c if exist %ProgramData%\CaiWin\caiwin-cli.exe %ProgramData%\CaiWin\caiwin-cli.exe finish",
            "cmd /c shutdown /s /t 3",
        ],
    }.to_xml());
}
