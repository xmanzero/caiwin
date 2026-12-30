# Thêm mục khởi động WinPE dùng MỘT LẦN. Không đổi mục mặc định, không ghi vào phân vùng.
$ErrorActionPreference = 'Stop'
$dir = 'D:\CaiWin.tmp'
function Invoke-Bcd { $o = & bcdedit.exe @args; if ($LASTEXITCODE) { throw "bcdedit $args : $o" }; "$o" }
function New-Entry($o) { if ($o -match '\{[0-9a-f-]{36}\}') { $Matches[0] } else { throw "Khong doc duoc GUID: $o" } }

foreach ($f in 'boot.wim','boot.sdi') { if (!(Test-Path "$dir\$f")) { throw "Thieu $dir\$f" } }
if (!(Test-Path "$dir\bcd-goc.bak")) { Invoke-Bcd /export "$dir\bcd-goc.bak" }

$ram = New-Entry (Invoke-Bcd /create /d 'CaiWin ramdisk' /device)
Invoke-Bcd /set $ram ramdisksdidevice 'partition=D:' | Out-Null
Invoke-Bcd /set $ram ramdisksdipath '\CaiWin.tmp\boot.sdi' | Out-Null
$os = New-Entry (Invoke-Bcd /create /d 'CaiWin WinPE' /application osloader)
"$ram $os" | Set-Content "$dir\bcd-ids.txt" -Encoding ascii
$dev = "ramdisk=[D:]\CaiWin.tmp\boot.wim,$ram"
Invoke-Bcd /set $os device $dev | Out-Null
Invoke-Bcd /set $os osdevice $dev | Out-Null
Invoke-Bcd /set $os path '\windows\system32\boot\winload.efi' | Out-Null
Invoke-Bcd /set $os systemroot '\windows' | Out-Null
Invoke-Bcd /set $os winpe yes | Out-Null
Invoke-Bcd /set $os detecthal yes | Out-Null
Invoke-Bcd /bootsequence $os | Out-Null
'caiwin' | Set-Content 'D:\caiwin-stage.id' -Encoding ascii
Remove-Item 'D:\caiwin.log' -ErrorAction SilentlyContinue
Invoke-Bcd /enum $os
"SAN SANG $os"
