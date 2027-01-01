//! BitLocker: tạm ngưng ở ổ sẽ cài, lưu mã khôi phục hoặc tắt hẳn ở các ổ dữ liệu.
//! Ổ dữ liệu thường tự mở nhờ khoá nằm trong Windows cũ. Xoá Windows cũ mà không có mã khôi phục là mất dữ liệu.
//! Dùng WMI Win32_EncryptableVolume: có ở mọi bản Windows, không phụ thuộc ngôn ngữ như manage-bde.
use caiwin_winsys::{disk, machine};
use serde::Deserialize;
use std::{fs, io::Write, path::{Path, PathBuf}, thread::sleep, time::Duration};

type Step<T = ()> = Result<T, String>;
const MARK: &str = "bitlocker-tam-ngung.txt";
const STOPPED: &str = "đã thôi chờ. Windows vẫn đang giải mã tiếp, dùng máy bình thường được";

#[derive(Debug, Clone, Deserialize)]
pub struct Drive {
    id: String,
    /// "E:", hoặc trống nếu ổ không có ký tự.
    letter: Option<String>,
    /// 0: không có khoá bảo vệ, ai cũng mở được. 1: đang bảo vệ. 2: không rõ, thường là đang khoá.
    protect: u32,
    lock: u32,
    /// 0: không mã hoá. 1: đã mã hoá. 2: đang mã hoá. 3: đang giải mã. 4, 5: dừng giữa chừng.
    conv: u32,
    percent: u32,
    #[serde(default)] keys: Vec<Key>,
}

#[derive(Debug, Clone, Deserialize)]
struct Key { id: String, #[serde(default)] password: String }

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State { Free, Decrypting(u32), Protected, Locked }

impl Drive {
    pub fn name(&self) -> String { self.letter.clone().filter(|l| !l.is_empty()).unwrap_or("không có ký tự".into()) }
    pub fn is(&self, letter: char) -> bool { self.letter.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(&format!("{letter}:"))) }
    pub fn state(&self) -> State {
        if self.lock == 1 { State::Locked } else if self.conv == 3 { State::Decrypting(100 - self.percent.min(100)) } else if self.conv != 0 && self.protect != 0 { State::Protected } else { State::Free }
    }
}

const HEAD: &str = r#"$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'
function Call($v,$m,$a=@{}) { $r = Invoke-CimMethod -InputObject $v -MethodName $m -Arguments $a; if ($r.ReturnValue -ne 0) { throw ('{0} 0x{1:x8}' -f $m, $r.ReturnValue) }; $r }
$all = @(Get-CimInstance -Namespace root\cimv2\Security\MicrosoftVolumeEncryption -ClassName Win32_EncryptableVolume)
"#;

/// id là DeviceID do Windows đưa, đặt trong nháy đơn.
fn one(id: &str, body: &str) -> String { format!("$v = $all | ? DeviceID -eq '{}'; if (!$v) {{ throw 'no volume' }}\n{body}", id.replace('\'', "''")) }

fn script(body: &str) -> Step<String> {
    // Câu lệnh không chứa mã khôi phục; mã chỉ đi qua đầu ra.
    let out = crate::hidden("powershell.exe").args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &format!("try {{ {HEAD}{body} }} catch {{ [Console]::Error.Write($_.Exception.Message); exit 1 }}")])
        .output().map_err(|e| format!("powershell: {e}"))?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(format!("BitLocker: {}", String::from_utf8_lossy(&out.stderr).trim())) }
}

fn read(passwords: bool) -> Step<Vec<Drive>> {
    let text = script(&format!(r#"$out = foreach ($v in $all) {{
  $c = Invoke-CimMethod -InputObject $v -MethodName GetConversionStatus; $ids = @(); $p = Invoke-CimMethod -InputObject $v -MethodName GetKeyProtectors -Arguments @{{KeyProtectorType=[uint32]3}}
  if ($p.ReturnValue -eq 0) {{ $ids = @($p.VolumeKeyProtectorID | ? {{ $_ }}) }}
  $lock = (Invoke-CimMethod -InputObject $v -MethodName GetLockStatus).LockStatus
  @{{ id=$v.DeviceID; letter=$v.DriveLetter; protect=[int](Invoke-CimMethod -InputObject $v -MethodName GetProtectionStatus).ProtectionStatus; lock=[int]$lock; conv=[int]$c.ConversionStatus; percent=[int]$c.EncryptionPercentage
     keys=@($ids | % {{ $k = @{{ id=$_ }}; if ({} -and $lock -eq 0) {{ $k.password = (Call $v GetKeyProtectorNumericalPassword @{{VolumeKeyProtectorID=$_}}).NumericalPassword }}; $k }}) }}
}}
ConvertTo-Json @($out) -Depth 5 -Compress"#, if passwords { "$true" } else { "$false" }))?;
    serde_json::from_str(text.trim()).map_err(|e| format!("đọc trạng thái BitLocker: {e}"))
}

/// Các ổ có BitLocker. Máy không có ổ nào mã hoá thì trả về ngay, không phải hỏi WMI.
pub fn drives() -> Step<Vec<Drive>> {
    if !disk::partitions().iter().any(|p| disk::is_bitlocker(p).unwrap_or(false)) { return Ok(Vec::new()); }
    Ok(read(false)?.into_iter().filter(|d| d.conv != 0 || d.lock == 1).collect())
}

/// Các ổ dữ liệu cần xử lý trước khi xoá Windows ở ổ `target`.
pub fn others(all: &[Drive], target: char) -> Vec<Drive> { all.iter().filter(|d| !d.is(target) && d.state() != State::Free).cloned().collect() }

/// Vì sao chưa được xoá Windows. Ổ đã khoá sẵn thì chỉ báo: cài lại Windows không làm nó tệ hơn.
pub fn problem(all: &[Drive], target: char, keys: Option<&Path>) -> Option<String> {
    let saved = keys.map(|f| fs::read_to_string(f).map(|t| pairs(&t)).map_err(|e| format!("không đọc được file mã khôi phục {}: {e}", f.display()))).transpose();
    let saved = match saved { Ok(s) => s.unwrap_or_default(), Err(e) => return Some(e) };
    for d in others(all, target) {
        match d.state() {
            State::Decrypting(n) => return Some(format!("ổ {} đang giải mã ({n}%), hãy chờ xong", d.name())),
            State::Protected if !d.keys.iter().any(|k| saved.iter().any(|(id, _)| id.eq_ignore_ascii_case(&k.id))) => return Some(format!("ổ {} đang bật BitLocker, cần lưu mã khôi phục hoặc tắt BitLocker trước", d.name())),
            _ => {}
        }
    }
    None
}

/// Ghi mã khôi phục của mọi ổ đang bảo vệ, kể cả ổ sẽ cài: cài dở thì Windows cũ có thể hỏi tới.
/// Ổ dữ liệu chưa có mã thì tạo thêm một mã.
pub fn save(dir: &Path, target: char) -> Step<PathBuf> {
    let place = dir.canonicalize().map_err(|e| format!("không mở được {}: {e}", dir.display()))?;
    let all = read(false)?;
    let on = |l: char| crate::prepare::on_drive(&place, l);
    if on(target) { return Err(format!("nơi lưu đang ở ổ {target}:, ổ này sẽ bị xoá. Hãy chọn USB hoặc ổ khác")); }
    if let Some(d) = all.iter().find(|d| d.state() != State::Free && d.letter.as_ref().and_then(|l| l.chars().next()).is_some_and(on)) { return Err(format!("nơi lưu đang ở ổ {} cũng bật BitLocker, sau khi cài sẽ không mở ra đọc được. Hãy chọn USB hoặc ổ không mã hoá", d.name())); }
    for d in all.iter().filter(|d| !d.is(target) && d.state() == State::Protected && d.keys.is_empty()) {
        script(&one(&d.id, "[void](Call $v ProtectKeyWithNumericalPassword)")).map_err(|e| format!("không tạo được mã khôi phục cho ổ {}: {e}", d.name()))?;
    }
    let all: Vec<_> = read(true)?.into_iter().filter(|d| d.state() == State::Protected).collect();
    let mut text = format!("\u{feff}Mã khôi phục BitLocker của máy {}, {}\r\nAi có file này đều mở được các ổ bên dưới. Giữ kín, dùng xong nên xoá.\r\nCách dùng: trong Windows mới, bấm đúp vào ổ bị khoá, chọn More options, Enter recovery key, rồi nhập 48 số.\r\n", machine::computer_name(), machine::local_time());
    for d in &all { for k in &d.keys { text += &format!("\r\nỔ {}\r\nID: {}\r\nMã: {}\r\n", d.name(), k.id, k.password); } }
    let to = place.join(format!("BitLocker-{}-{}.txt", machine::computer_name(), machine::local_time().chars().filter(char::is_ascii_digit).collect::<String>()));
    let to = PathBuf::from(to.to_string_lossy().trim_start_matches(r"\\?\").to_owned());
    fs::File::create(&to).and_then(|mut f| { f.write_all(text.as_bytes())?; f.sync_all() }).map_err(|e| format!("ghi {}: {e}", to.display()))?;
    match problem(&all, target, Some(&to)) { None => Ok(to), Some(e) => Err(format!("file mã khôi phục vừa lưu chưa đủ: {e}")) }
}

/// Các cặp (ID, mã 48 số) đúng dạng trong file đã lưu.
/// Mã khôi phục gõ tay: bỏ dấu cách, gạch nối; đúng thì trả về dạng 8 nhóm. Mỗi nhóm luôn chia hết cho 11 nên bắt được lỗi gõ.
pub fn tidy(text: &str) -> Step<String> {
    let digits: String = text.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if digits.len() != 48 || !digits.bytes().all(|b| b.is_ascii_digit()) { return Err(format!("mã khôi phục phải đủ 48 số, đang có {}", digits.chars().count())); }
    let groups: Vec<&str> = (0..8).map(|n| &digits[n * 6..n * 6 + 6]).collect();
    if let Some(n) = groups.iter().position(|g| g.parse::<u32>().map_or(true, |v| v % 11 != 0)) { return Err(format!("nhóm số thứ {} ({}) gõ sai", n + 1, groups[n])); }
    Ok(groups.join("-"))
}

fn pairs(text: &str) -> Vec<(String, String)> {
    let mut id = String::new();
    text.lines().filter_map(|l| {
        if let Some(v) = l.trim().strip_prefix("ID:") { id = v.trim().to_owned(); return None; }
        let key = l.trim().strip_prefix("Mã:")?.trim();
        let good = key.split('-').count() == 8 && key.split('-').all(|g| g.len() == 6 && g.bytes().all(|b| b.is_ascii_digit()));
        (good && !id.is_empty()).then(|| (std::mem::take(&mut id), key.to_owned()))
    }).collect()
}

/// Tắt BitLocker và chờ giải mã xong. Thôi chờ thì Windows vẫn tự làm tiếp.
pub fn decrypt(letter: char, report: &dyn Fn(&str, f32) -> bool) -> Step {
    let find = || read(false)?.into_iter().find(|d| d.is(letter)).ok_or(format!("không thấy ổ {letter}:"));
    let label = format!("Đang giải mã ổ {letter}:");
    report(&label, 0.0);
    let d = find()?;
    match d.state() {
        State::Locked => return Err(format!("ổ {letter}: đang bị khoá. Hãy mở khoá ổ này trong Explorer trước")),
        State::Decrypting(_) => {}
        _ if d.conv == 0 => return Ok(()),
        _ => { script(&one(&d.id, "[void](Call $v Decrypt)"))?; }
    }
    loop {
        let d = find()?;
        if d.conv == 0 { return Ok(()); }
        for _ in 0..8 {
            if !report(&label, (1.0 - d.percent.min(100) as f32 / 100.0).clamp(0.001, 0.999)) { return Err(STOPPED.into()); }
            sleep(Duration::from_millis(250));
        }
    }
}

/// Tạm ngưng ở ổ sẽ cài, ngay trước khi sửa phần khởi động. Chỉ ngưng tới hết một lần vào Windows cũ:
/// WinPE dừng trước khi xoá thì Windows cũ mở được bình thường rồi tự bảo vệ lại.
pub fn suspend(target: char, stage: &Path) -> Step {
    let Some(d) = drives()?.into_iter().find(|d| d.is(target) && d.state() == State::Protected) else { return Ok(()) };
    // Ghi dấu trước: ngưng xong mà mất dấu thì không ai bật lại.
    fs::write(stage.join(MARK), &d.id).map_err(|e| format!("ghi {MARK}: {e}"))?;
    script(&one(&d.id, "[void](Call $v DisableKeyProtectors @{DisableCount=[uint32]1})")).map(|_| ()).map_err(|e| format!("không tạm ngưng được BitLocker ổ {target}: {e}"))
}

/// Bật lại nếu caiwin đã tạm ngưng. Gọi khi huỷ hoặc khi chuẩn bị hỏng.
pub fn resume(stage: &Path) -> Step {
    let Ok(id) = fs::read_to_string(stage.join(MARK)) else { return Ok(()) };
    if drives()?.iter().any(|d| d.id == id && d.protect == 0 && d.conv != 3) { script(&one(&id, "[void](Call $v EnableKeyProtectors)")).map_err(|e| format!("chưa bật lại được BitLocker: {e}"))?; }
    crate::prepare::remove(&stage.join(MARK))
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: &str = "111111-222222-333333-444444-555555-666666-777777-888888";
    fn drive(letter: &str, protect: u32, lock: u32, conv: u32) -> Drive { Drive { id: letter.into(), letter: Some(letter.into()), protect, lock, conv, percent: 40, keys: vec![Key { id: "{A}".into(), password: String::new() }] } }
    #[test] fn bat_loi_go_ma_khoi_phuc() {
        let good = "000011-000022 000033000044-000055-000066-000077-000088";
        assert_eq!(tidy(good).unwrap(), "000011-000022-000033-000044-000055-000066-000077-000088");
        assert!(tidy(&good.replace("000044", "000045")).unwrap_err().contains("thứ 4"));
        assert!(tidy("123").is_err());
    }
    #[test] fn chi_nhan_ma_du_48_so() {
        assert_eq!(pairs(&format!("Ổ E:\r\nID: {{A}}\r\nMã: {KEY}\r\n")), [("{A}".to_string(), KEY.to_string())]);
        assert!(pairs("ID: {A}\r\nMã: \r\n").is_empty() && pairs(&format!("ID: {{A}}\r\nMã: {}\r\n", &KEY[1..])).is_empty());
    }
    #[test] fn o_du_lieu_phai_co_ma_truoc_khi_xoa_windows() {
        let file = std::env::temp_dir().join(format!("caiwin-thu-ma-{}.txt", std::process::id()));
        fs::write(&file, format!("ID: {{a}}\nMã: {KEY}\n")).unwrap();
        let e = [drive("C:", 1, 0, 1), drive("E:", 1, 0, 1)];
        assert!(problem(&e, 'C', None).unwrap().contains("ổ E:"));
        assert_eq!(problem(&e, 'C', Some(&file)), None);
        fs::write(&file, format!("ID: {{khac}}\nMã: {KEY}\n")).unwrap();
        assert!(problem(&e, 'C', Some(&file)).is_some());
        fs::remove_file(&file).unwrap();
        assert!(problem(&e, 'C', Some(&file)).is_some()); // rút USB ra
        assert_eq!(problem(&e[..1], 'C', None), None);
        assert_eq!(problem(&[drive("E:", 0, 0, 1)], 'C', None), None); // không có khoá, Windows nào cũng mở được
        assert_eq!(problem(&[drive("E:", 2, 1, 1)], 'C', None), None);
        assert!(problem(&[drive("E:", 0, 0, 3)], 'C', None).unwrap().contains("60%"));
    }
}
