#!/usr/bin/env python3
"""Tab 3 trên Windows đã cài sẵn, có mạng: tải từ link chính hãng rồi áp dụng bằng tài khoản người dùng.
Dùng: test-sau-cai.py <tên bài> <mã,mã,...> [phút]"""
import re, sys
from vmlib import BASE, ROOT, STAGE_OFF, STAGE_SIZE, VM

name, pick, minutes = sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 25
PS = r"""
$d = 'D:\CaiWin.tmp'; $k = 'C:\kit'; mkdir $k -Force | Out-Null
Copy-Item $d\caiwin-cli.exe $k
function Log($t) { Add-Content $d\caiwin.log "[caiwin] sc $t" -Encoding utf8 }
for ($i = 0; $i -lt 40 -and !(Test-NetConnection 1.1.1.1 -Port 443 -InformationLevel Quiet); $i++) { Start-Sleep 3 }
$start = Get-Date
$OutputEncoding = [Console]::OutputEncoding = [Text.Encoding]::UTF8
& $k\caiwin-cli.exe apply --pick 'PICK' 2>&1 | % { Log "$_" }
Log "giay=$([int]((Get-Date) - $start).TotalSeconds)"
$u = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*'
Log ('da-cai: ' + ((Get-ItemProperty $u -EA 0 | % DisplayName | Sort -Unique) -join ' | '))
Log ('office: ' + ((Get-ChildItem 'C:\Program Files\Microsoft Office\root\Office16\*' -Include WINWORD.EXE, EXCEL.EXE, POWERPNT.EXE, OUTLOOK.EXE, ONENOTE.EXE, MSACCESS.EXE, MSPUB.EXE -EA 0 | % Name | Sort) -join ' ') + " onedrive=$(Test-Path 'C:\Program Files\Microsoft OneDrive\OneDrive.exe')")
Log ('appx: ' + ((Get-AppxPackage | ? { !$_.IsFramework -and $_.SignatureKind -eq 'Store' } | % Name | Sort) -join ' '))
Log ('chay: ' + ((Get-Process | ? MainWindowTitle | % { "$($_.Name)=$($_.MainWindowTitle)" }) -join ' | '))
Log ('desktop: ' + ((Get-ChildItem C:\Users\Public\Desktop, ([Environment]::GetFolderPath('Desktop')) | % Name) -join ' | '))
Start-Sleep 5
# Quyen cua Explorer: mandatory label S-1-16-8192 = quyen thuong.
Add-Type 'using System; using System.Runtime.InteropServices; public class T { [DllImport("user32.dll")] public static extern IntPtr FindWindow(string c, string t); }'
Log "thanh-tac-vu=$([T]::FindWindow('Shell_TrayWnd', $null) -ne 0) explorer=$(@(Get-Process explorer -EA 0).Count)"
Log 'het'
"""
CMD = r"""@echo off
cd /d %1\CaiWin.tmp
ping -n 20 127.0.0.1 >nul
schtasks /create /f /tn sc /sc once /st 00:00 /ru KyThuat /it /rl highest /tr "powershell -NoProfile -ExecutionPolicy Bypass -File D:\CaiWin.tmp\sc.ps1"
schtasks /run /tn sc
"""
vm = VM(name, base=BASE, extra=["-nic", "user,model=e1000e"]); ok = False
try:
    for f, body in (("test.cmd", CMD), ("sc.ps1", "\ufeff" + PS.replace("PICK", pick))):
        path = f"{vm.d}/{f}"; open(path, "w", newline="", encoding="utf-8").write(body.replace("\n", "\r\n"))
        vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", path, "CaiWin.tmp/" + f)
    vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", f"{ROOT}/dist/caiwin-cli.exe", "CaiWin.tmp/caiwin-cli.exe")
    vm.start(pe=False)
    done = vm.wait(minutes * 60, until="sc het", step=5); __import__('time').sleep(20); vm.shot("cuoi")
    log = vm.log(); print(log[log.find("] sc ") - 7:])
    ok = done and "Lỗi: 0." in log and "Failed(" not in log and "thanh-tac-vu=True" in log
finally: vm.close()
vm.say("DAT" if ok else "HONG"); sys.exit(not ok)
