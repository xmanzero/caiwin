//! Sinh unattend cho máy ảo thử: vào Desktop thì ghi nhật ký ra vùng tạm rồi tắt máy.
use caiwin_core::unattend::Unattend;
fn main() {
    print!("{}", Unattend {
        computer_name: "CAIWIN-TEST", user: "KyThuat", password: "", time_zone: "SE Asia Standard Time",
        first_logon: &[
            r"cmd /c for %d in (C D E F G H) do @if exist %d:\CaiWin.tmp\job.json echo [caiwin] desktop user=%USERNAME% pc=%COMPUTERNAME% sys=%SystemDrive%>> %d:\CaiWin.tmp\caiwin.log",
            "cmd /c shutdown /s /t 3",
        ],
    }.to_xml());
}
