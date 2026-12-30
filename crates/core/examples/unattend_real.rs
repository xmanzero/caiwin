//! Unattend cho máy thử thật: vào Desktop thì dọn khởi động rồi bật lại SSH để kiểm tra từ xa.
use caiwin_core::unattend::Unattend;
fn main() {
    print!("{}", Unattend {
        computer_name: "CAIWIN-GEN12", user: "Admin", password: "", time_zone: "SE Asia Standard Time",
        prevent_encryption: true,
        first_logon: &[
            r"cmd /c for %d in (C D E F G H) do @if exist %d:\CaiWin.tmp\job.json echo [caiwin] desktop user=%USERNAME% pc=%COMPUTERNAME% sys=%SystemDrive%>> %d:\CaiWin.tmp\caiwin.log",
            r"cmd /c if exist %ProgramData%\CaiWin\caiwin-cli.exe %ProgramData%\CaiWin\caiwin-cli.exe finish",
            r"cmd /c for %d in (C D E F G H) do @if exist %d:\CaiWin.tmp\sau-cai.ps1 powershell -NoProfile -ExecutionPolicy Bypass -File %d:\CaiWin.tmp\sau-cai.ps1",
        ],
    }.to_xml());
}
