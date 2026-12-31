#!/usr/bin/env python3
"""C: và ổ dữ liệu K: (tự mở khoá) đều bật BitLocker, máy có TPM và Secure Boot.
Dùng: test-bitlocker.py sau-format | truoc-xoa | huy | mot-o
sau-format: chặn khi chưa lưu mã, lưu mã, cài, rút điện sau format, Windows mới mở K: bằng mã đã lưu.
truoc-xoa: rút điện trong WinPE khi chưa xoá: Windows cũ phải vào thẳng, không hỏi mã, và tự bảo vệ lại.
huy: huỷ thì C: được bảo vệ lại; tắt hẳn BitLocker ở K: thì không cần mã nữa.
mot-o: tạo ổ cài đặt từ C: đang mã hoá."""
import re, subprocess, sys
from vmlib import BASE, ROOT, STAGE_OFF, STAGE_SIZE, VM

case = sys.argv[1]
PS = r"""
$d = 'D:\CaiWin.tmp'; $cli = "$d\caiwin-cli.exe"; [Console]::OutputEncoding = $OutputEncoding = [Text.Encoding]::UTF8; Set-Location $d
function Log($t) { Add-Content $d\caiwin.log "[caiwin] bl $t" -Encoding utf8 }
function Run($name) { $o = (& $cli @args 2>&1 | % { "$_" }) -join ' / '; Log "$name ma=$LASTEXITCODE $o" }
function Prot($l) { $v = Get-BitLockerVolume $l; Log "tt $l $($v.ProtectionStatus) $($v.VolumeStatus) $($v.LockStatus)" }
$A = '--target','C','--stage','STAGE','--image','install.wim','--index','1','--pe','pe.wim','--sdi','pe.sdi','--unattend','unattend.xml','--drivers','none'
if (Test-Path C:\cu.txt) {
  Log 'windows-cu-lan-2'; Prot C:; Prot K:; Start-Sleep 20; Prot C:; Add-Content $d\lan.txt x
  if (@(Get-Content $d\lan.txt).Count -lt 2) { Log 'khoi-dong-lan-nua' } else { Log 'cu-xong' }
} elseif (Test-Path $d\test.done) {
  Log "windows-moi $(@(Get-BitLockerVolume C:).VolumeStatus)"; $k = (Get-BitLockerVolume | ? LockStatus -eq Locked).MountPoint; Log "khoa: $k"
  $f = Get-ChildItem $d\ma\*.txt | Select -First 1; $t = [IO.File]::ReadAllText($f.FullName)
  if ($t -match '(?s).*ID: (\{[^}]+\})\r\nM.: ([\d-]{55})') { manage-bde -unlock $k -RecoveryPassword $Matches[2] | Out-Null }
  $all = [regex]::Matches($t, 'M\S+: ([\d-]{55})') | % { $_.Groups[1].Value }; foreach ($m in $all) { manage-bde -unlock K: -RecoveryPassword $m | Out-Null }
  Log "mo K: $(Get-Content K:\khach.txt)"; Log 'moi-xong'
} else {
  Set-Content $d\test.done x; Set-Content C:\cu.txt x; mkdir $d\ma | Out-Null
  $n = (Get-Disk | ? PartitionStyle -eq RAW).Number; Initialize-Disk $n -PartitionStyle GPT; New-Partition -DiskNumber $n -UseMaximumSize -DriveLetter K | Format-Volume -FileSystem NTFS -Confirm:$false | Out-Null
  Set-Content K:\khach.txt 'du lieu cua khach'
  Enable-BitLocker C: -TpmProtector -UsedSpaceOnly -SkipHardwareTest | Out-Null; Add-BitLockerKeyProtector C: -RecoveryPasswordProtector -WarningAction SilentlyContinue | Out-Null
  Enable-BitLocker K: -PasswordProtector -Password (ConvertTo-SecureString 'MatKhau#123' -AsPlainText -Force) -UsedSpaceOnly | Out-Null
  while ((Get-BitLockerVolume C:).VolumeStatus -ne 'FullyEncrypted' -or (Get-BitLockerVolume K:).VolumeStatus -ne 'FullyEncrypted') { Start-Sleep 3 }
  Enable-BitLockerAutoUnlock K:; Prot C:; Prot K:
  Run 'xem' bitlocker; Run 'chua-luu' plan @A; Run 'luu-vao-K' bitlocker --save K:\; Run 'luu-vao-C' bitlocker --save C:\
  if ('CASE' -eq 'huy') {
    $s = Get-Date; Run 'tat' bitlocker --decrypt K; Log "tat-giay $([int]((Get-Date)-$s).TotalSeconds)"; Prot K:; Log "K: $(Get-Content K:\khach.txt)"
    Run 'chuan-bi' prepare @A; Prot C:; Run 'huy' cancel --stage D; Prot C:
  } else {
    Run 'luu' bitlocker --save $d\ma; $f = (Get-ChildItem $d\ma\*.txt | Select -First 1).FullName
    Run 'chuan-bi' prepare @A --bitlocker-keys $f; Prot C:
  }
  Log 'chuan-bi-xong'
}
Start-Sleep 2; Stop-Computer -Force
"""
CMD = "@echo off\npowershell -NoProfile -ExecutionPolicy Bypass -File %1\\CaiWin.tmp\\bl.ps1 > %1\\CaiWin.tmp\\bl-loi.txt 2>&1\n"
f = f"{ROOT}/tmpb/bl-{case}.raw"; subprocess.run(f"rm -f {f}; truncate -s 2G {f}", shell=True, check=True)
vm = VM("bl-" + case, base=BASE, extra=["-drive", f"file={f},format=raw,if=none,id=kk", "-device", "nvme,serial=KKK,drive=kk"]); checks = {}
def put(src, dst): vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", src, "CaiWin.tmp/" + dst)
def line(name): return (re.findall(rf"bl {name}( .*)", vm.log()) or [""])[-1]
try:
    first = vm.parts()
    for name, body in (("test.cmd", CMD), ("bl.ps1", "\ufeff" + PS.replace("CASE", case).replace("'STAGE'", "'new'" if case == "mot-o" else "'D'"))):
        p = f"{vm.d}/{name}"; open(p, "w", newline="", encoding="utf-8").write(body.replace("\n", "\r\n")); put(p, name)
    for src, dst in ((f"{ROOT}/pe/iso-files/sources/boot.wim", "pe.wim"), (f"{ROOT}/pe/iso-files/boot/boot.sdi", "pe.sdi"), (f"{ROOT}/unattend.xml", "unattend.xml"), *((f"{ROOT}/dist/{x}", x) for x in ("caiwin.exe", "caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll"))): put(src, dst)
    vm.start(pe=False, no_reboot=True); checks["chuan bi xong"] = vm.wait(1200, until="bl chuan-bi-xong"); vm.wait(90); vm.power_cut()
    checks["C va K dang bao ve"] = "tt C: On FullyEncrypted" in vm.log() and "tt K: On FullyEncrypted" in vm.log()
    checks["chua luu ma thi khong cho cai"] = "ma=1" in line("chua-luu") and "cần lưu mã" in line("chua-luu")
    checks["khong luu ma vao C, K"] = all("ma=1" in line(x) for x in ("luu-vao-K", "luu-vao-C"))
    checks["prepare duoc"] = "ma=0" in line("chuan-bi")
    if case == "huy":
        checks["tat duoc K, du lieu con"] = "ma=0" in line("tat") and "tt K: Off FullyDecrypted" in vm.log() and "bl K: du lieu cua khach" in vm.log()
        checks["C: ngung roi bat lai"] = re.search(r"tt C: Off FullyEncrypted.*?bl huy ma=0.*?tt C: On FullyEncrypted", vm.log(), re.S) is not None
    else: checks["C: da tam ngung"] = "tt C: Off FullyEncrypted" in vm.log()
    if checks["prepare duoc"] and case in ("huy", "truoc-xoa"):
        if case == "truoc-xoa":
            n = vm.log().count("] start"); vm.start(pe=False); checks["vao WinPE"] = vm.wait(400, until="winpe=true", step=0.3, after="bl chuan-bi-xong"); vm.say("RUT DIEN"); vm.power_cut()
            checks["chua xoa gi"] = "commit" not in vm.log().split("bl chuan-bi-xong")[-1]
        for n in (1, 2):  # lần hai: lúc này BitLocker đã tự bảo vệ lại
            vm.start(pe=False); checks[f"Windows cu vao thang, lan {n}"] = vm.wait(400, shots=f"cu-{n}") and vm.log().count("windows-cu-lan-2") == n; vm.power_cut()
        checks["C: duoc bao ve lai"] = "On FullyEncrypted" in line("tt C:")
    elif checks["prepare duoc"]:
        vm.start(pe=False)
        if case == "sau-format": checks["toi luc cat"] = vm.wait(1300, until="format-ok", step=0.3, after="bl chuan-bi-xong"); vm.say("RUT DIEN"); vm.power_cut(); vm.start(pe=False)
        checks["cai xong"] = vm.wait(1800, shots="cai"); vm.power_cut(); vm.start(pe=False)
        checks["Windows moi chay"] = vm.wait(400, shots="moi", until="moi-xong"); vm.wait(60); vm.power_cut(); log = vm.log()
        checks["C: moi khong ma hoa"] = "windows-moi FullyDecrypted" in log
        checks["K: bi khoa, giu ky tu"] = "bl khoa: K:" in log; checks["mo K: bang ma da luu"] = "mo K: du lieu cua khach" in log
        if case == "mot-o": checks["bang phan vung nhu ban dau"] = vm.parts() == first
    checks["phan vung moi nguyen ven"] = vm.decoy_ok()
finally: vm.close()
ok = all(checks.values()); vm.say("DAT" if ok else "HONG", checks)
print(vm.read("CaiWin.tmp/bl-loi.txt")); print("\n".join(l for l in vm.log().split("prepare ma=")[-1].splitlines() if not re.search(r"apply [1-9]0%", l))); sys.exit(not ok)
