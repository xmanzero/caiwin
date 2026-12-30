#!/usr/bin/env python3
"""Tab 2 trên Windows đã cài: tạo dữ liệu mẫu, sao lưu sang D:, xoá bản gốc, khôi phục, so từng file. Kèm các tình huống xấu."""
import sys
from vmlib import ROOT, STAGE_OFF, STAGE_SIZE, VM
PS = r"""
$OutputEncoding = [Console]::OutputEncoding = [Text.Encoding]::UTF8
$d = 'D:\CaiWin.tmp'; $cli = "$d\caiwin-cli.exe"; $U = $env:USERPROFILE
function Log($t) { Add-Content $d\caiwin.log "[caiwin] sl $t" -Encoding utf8 }
function Check($n, $ok) { Log "$(if ($ok) { 'DUNG' } else { 'SAI' }) $n" }
Get-Process chrome, Zalo -EA 0 | Stop-Process -Force
$enc = [Text.Encoding]::UTF8
$long = "$U\Documents\" + (('thu muc rat dai ' * 3).Trim() + '\') * 5
[IO.Directory]::CreateDirectory("\\?\$long") | Out-Null
[IO.File]::WriteAllText("\\?\${long}duong dan dai.txt", 'dai')
[IO.File]::WriteAllText("$U\Desktop\Báo cáo tháng 12 – Hải Phòng.txt", 'xin chào', $enc)
$b = New-Object byte[] 30MB; (New-Object Random 7).NextBytes($b); [IO.File]::WriteAllBytes("$U\Downloads\lon.bin", $b)
[IO.File]::WriteAllText("$U\Pictures\rong.txt", '')
$h = "$U\Documents\an.txt"; Set-Content $h 'an'; (Get-Item $h).Attributes = 'Hidden, ReadOnly'
(Get-Item "$U\Desktop\Báo cáo tháng 12 – Hải Phòng.txt").LastWriteTime = '2020-05-06 07:08:09'
$z = "$env:APPDATA\ZaloData"; mkdir "$z\media\abc", "$z\Cache", "$z\Database" -Force | Out-Null
Set-Content "$z\media\abc\anh.jpg" 'anh'; Set-Content "$z\Cache\rac" 'rac'; Set-Content "$z\Database\a.db" 'db'; Set-Content "$z\config.json" '{}'
$c = "$env:LOCALAPPDATA\Google\Chrome\User Data"; mkdir "$c\Default", "$c\Profile 1" -Force | Out-Null
foreach ($p in 'Default', 'Profile 1') { Set-Content "$c\$p\Preferences" '{}'; Set-Content "$c\$p\Login Data" 'bi mat'
  [IO.File]::WriteAllText("$c\$p\Bookmarks", '{"checksum":"","roots":{"bookmark_bar":{"children":[{"id":"5","name":"May tinh Hai Phong ' + $p + '","type":"url","url":"https://maytinhhaiphong.vn/"}],"id":"1","name":"Bookmarks bar","type":"folder"},"other":{"children":[],"id":"2","name":"Other bookmarks","type":"folder"},"synced":{"children":[],"id":"3","name":"Mobile bookmarks","type":"folder"}},"version":1}') }
[IO.File]::WriteAllText("$c\Local State", '{"profile":{"info_cache":{"Default":{"name":"Cửa hàng","user_name":"a@b.c"},"Profile 1":{"name":"Riêng"}}}}')
function Walk($r) { # .NET voi \\?\ doc duoc duong dan dai; khong di theo lien ket
  foreach ($f in [IO.Directory]::GetFiles($r)) { if ($f -notlike '*\desktop.ini') { $f } }
  foreach ($k in [IO.Directory]::GetDirectories($r)) { if (!([IO.File]::GetAttributes($k) -band 1024)) { Walk $k } } }
function Files($r) { foreach ($f in @(Walk "\\?\$r")) { $i = [IO.File]::OpenRead($f); $g = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($i)); $i.Close(); "$($f.Substring(4))|$g|$([IO.File]::GetLastWriteTimeUtc($f).Ticks)" } }
$dirs = 'Desktop', 'Documents', 'Downloads', 'Pictures' | % { "$U\$_" }
$before = $dirs | % { Files $_ }; Log "so file goc: $($before.Count)"
& $cli backup 2>&1 | % { Log "$_" }

# Tinh huong xau
$x = [IO.File]::Open("$U\Documents\dang-mo.txt", 'Create', 'ReadWrite', 'None')
mkdir D:\k1 | Out-Null; $o = & $cli backup --to D:\k1 --pick t-documents 2>&1 | Out-String
Check 'file dang mo duoc bao thieu' ($o -match 'THIEU: .*dang-mo.txt'); $x.Close(); Remove-Item "$U\Documents\dang-mo.txt"
$o = & $cli backup --to "$U\Documents" --pick t-documents 2>&1 | Out-String; Check 'tu choi luu vao chinh no' ($o -match 'LOI:' -and !(Test-Path "$U\Documents\CaiWin-SaoLuu"))
$fake = "$env:TEMP\Zalo.exe"; Copy-Item C:\Windows\System32\timeout.exe $fake; $fp = Start-Process C:\Windows\System32\cmd.exe -ArgumentList '/c', "`"$fake`" /t 60" -PassThru -WindowStyle Minimized; Start-Sleep 3
$o = & $cli backup --to D:\k1 --pick zalo 2>&1 | Out-String; Check 'Zalo dang mo thi dung' ($o -match 'Zalo đang mở'); Get-Process Zalo -EA 0 | Stop-Process -Force

# Sao luu that
$t = Get-Date; $o = & $cli backup --to D:\ --pick t-desktop,t-documents,t-downloads,t-pictures,zalo,chrome 2>&1 | Out-String; Log $o
$s = (Get-ChildItem D:\CaiWin-SaoLuu | Select -Last 1).FullName
Check 'sao luu du' ($o -match 'thiếu 0' -and (Test-Path "$s\manifest.json"))
Check 'khong mang mat khau Chrome, cache Zalo' (!(Get-ChildItem $s -Recurse | ? Name -in 'Login Data', 'Cache') -and !(Select-String -Path "$s\chrome-ho-so.json" -Pattern 'a@b.c' -Quiet))

# Gia lap Windows moi: xoa ban goc
foreach ($r in $dirs) { foreach ($f in @(Walk "\\?\$r")) { [IO.File]::SetAttributes($f, 'Normal'); [IO.File]::Delete($f) } }
Remove-Item $z, $c -Recurse -Force
Check 'da xoa ban goc' ($before.Count -ge 5 -and !($dirs | % { Files $_ }))
[IO.File]::WriteAllText("$U\Downloads\lon.bin", 'file moi cua khach'); Log "lon.bin moi: $((Get-Item "$U\Downloads\lon.bin").Length)"
$o = & $cli restore --from $s 2>&1 | Out-String; Log $o
Check 'khoi phuc khong loi' ($o -match '0 lỗi')
Check 'khong ghi de file moi' ((Get-Content "$U\Downloads\lon.bin") -eq 'file moi cua khach' -and (Test-Path "$U\Downloads\lon (sao lưu).bin"))
Remove-Item "$U\Downloads\lon.bin"; Rename-Item "$U\Downloads\lon (sao lưu).bin" lon.bin
$after = $dirs | % { Files $_ }; $diff = Compare-Object $before $after
Check "tung file giong het, ca gio sua ($($after.Count))" (!$diff -and $after.Count -eq $before.Count); $diff | Select -First 6 | % { Log "$($_.SideIndicator) $($_.InputObject)" }
Check 'Zalo' ((Get-Content "$z\media\abc\anh.jpg") -eq 'anh' -and !(Test-Path "$z\Cache") -and !(Test-Path "$z\caiwin-dang-khoi-phuc.txt"))
Check 'Chrome 2 ho so' ((Test-Path "$c\Profile 1\Bookmarks") -and (Get-Content "$c\Local State" -Encoding utf8 -Raw) -match 'Cửa hàng')
$o = & $cli restore --from $s --pick zalo,chrome 2>&1 | Out-String; Check 'lan 2 khong ghi de Zalo, Chrome' (([regex]::Matches($o, 'không ghi đè')).Count -eq 2)
$o = & $cli restore --from $s 2>&1 | Out-String; Check 'chay lai khong nhan doi file' (!(Compare-Object $before ($dirs | % { Files $_ })))

# Ban sao luu bi hong
$f = Get-ChildItem "$s\t-downloads\lon.bin"; $w = [IO.File]::OpenWrite($f.FullName); $w.Seek(1000, 'Begin') | Out-Null; $w.WriteByte(1); $w.WriteByte(2); $w.WriteByte(3); $w.Close(); Remove-Item "$U\Downloads\lon.bin"
$o = & $cli restore --from $s --pick t-downloads 2>&1 | Out-String; Check 'phat hien file sao luu hong' ($o -match 'LOI' -and !(Test-Path "$U\Downloads\lon.bin"))
Log 'het'
"""
CMD = r"""@echo off
ping -n 15 127.0.0.1 >nul
schtasks /create /f /tn sc /sc once /st 00:00 /ru KyThuat /it /rl highest /tr "powershell -NoProfile -ExecutionPolicy Bypass -File D:\CaiWin.tmp\sl.ps1"
schtasks /run /tn sc
"""
vm = VM("sao-luu", base=f"{ROOT}/base"); ok = False
try:
    for f, body in (("test.cmd", CMD), ("sl.ps1", "\ufeff" + PS)):
        path = f"{vm.d}/{f}"; open(path, "w", newline="", encoding="utf-8").write(body.replace("\n", "\r\n"))
        vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", path, "CaiWin.tmp/" + f)
    vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", f"{ROOT}/dist/caiwin-cli.exe", "CaiWin.tmp/caiwin-cli.exe")
    vm.start(pe=False); done = vm.wait(400, until="sl het")
    log = vm.log(); print(log[log.find("] sl ") - 7:]); ok = done and "sl SAI" not in log and log.count("sl DUNG") == 14
finally: vm.close()
vm.say("DAT" if ok else "HONG"); sys.exit(not ok)
