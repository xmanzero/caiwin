#!/usr/bin/env python3
"""Kiểm tra và thông báo khi người dùng chọn ổ chứa file cài: ổ BitLocker, USB, chương trình nằm trên C:. Không cài gì."""
import subprocess, sys
from vmlib import ROOT, STAGE_OFF, STAGE_SIZE, VM

PS = r"""
# Lấy danh sách trước: khởi tạo một đĩa làm Windows quét lại, đối tượng của đĩa kia hết hiệu lực.
$new = @(Get-Disk | ? PartitionStyle -eq RAW | Select-Object Number, BusType)
$new | Out-String
$new | % {
  Update-HostStorageCache
  $l = if ($_.BusType -eq 'USB') { 'U' } else { 'K' }
  Initialize-Disk $_.Number -PartitionStyle GPT
  New-Partition -DiskNumber $_.Number -UseMaximumSize -DriveLetter $l | Format-Volume -FileSystem NTFS -Confirm:$false | Out-Null
}
manage-bde -on K: -RecoveryPassword -UsedSpaceOnly -SkipHardwareTest
Start-Sleep 5
manage-bde -status K:
"""
CMD = r"""@echo off
cd /d %1\CaiWin.tmp
powershell -NoProfile -ExecutionPolicy Bypass -File o.ps1 > o.txt 2>&1
mkdir C:\kit
copy caiwin-cli.exe C:\kit
copy pe-agent.exe C:\kit
copy libwim-15.dll C:\kit
copy install.wim C:\kit
set A=--target C --index 1 --pe pe.wim --sdi pe.sdi --drivers none
(caiwin-cli.exe drives --target C
echo == K
caiwin-cli.exe plan %A% --image install.wim --stage K
echo == U
for /f "delims=:" %%u in ('caiwin-cli.exe drives --target C ^| findstr USB') do caiwin-cli.exe plan %A% --image install.wim --stage %%u
echo == C
caiwin-cli.exe plan %A% --image install.wim --stage C
echo == chuong trinh o C, vung tam D
C:\kit\caiwin-cli.exe plan %A% --image install.wim --stage D
echo == chuong trinh va bo cai o C, tao o cai dat
C:\kit\caiwin-cli.exe plan %A% --image C:\kit\install.wim --stage new
echo == het) > kq.txt 2>&1
>>caiwin.log echo [caiwin] chon-o-xong
shutdown /s /f /t 3
"""
extra = []
sh = lambda c: subprocess.run(c, shell=True, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
for n, dev in (("k", "nvme,serial=KKK"), ("u", "usb-storage,bus=x.0")):
    f = f"{ROOT}/tmpb/chon-{n}.raw"; sh(f"rm -f {f}; truncate -s 3G {f}")
    # USB có sẵn phân vùng NTFS như ngoài thực tế.
    if n == "u": sh(f"truncate -s 2G {f}.p; /usr/sbin/mkfs.ntfs -F -Q -p 2048 -s 512 -H 255 -S 63 {f}.p; /usr/sbin/sgdisk -n 1:2048:+2G -t 1:0700 {f}; dd if={f}.p of={f} bs=1M seek=1 conv=notrunc,sparse; rm {f}.p")
    extra += ["-drive", f"file={f},format=raw,if=none,id={n}{n}", "-device", f"{dev},drive={n}{n}"]
vm = VM("chon-o", base=f"{ROOT}/base", extra=["-device", "qemu-xhci,id=x", *extra]); checks = {}
def put(src, dst): vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", src, "CaiWin.tmp/" + dst)
def text(name, body):
    path = f"{ROOT}/tmpb/chon-o-{name}"; open(path, "w", newline="").write(body.replace("\n", "\r\n")); return path
try:
    first = vm.parts()
    for src, dst in ((f"{ROOT}/pe/iso-files/sources/boot.wim", "pe.wim"), (f"{ROOT}/pe/iso-files/boot/boot.sdi", "pe.sdi"), (text("o.ps1", PS), "o.ps1"), (text("test.cmd", CMD), "test.cmd"),
                     *((f"{ROOT}/dist/{f}", f) for f in ("caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll"))): put(src, dst)
    vm.start(pe=False); checks["chay xong"] = vm.wait(400, until="chon-o-xong"); vm.wait(90); vm.power_cut()
    out = vm.read("CaiWin.tmp/kq.txt"); print(vm.read("CaiWin.tmp/o.txt")); print(out)
    part = {k.split("\n")[0].strip(): k for k in out.replace("\r", "").split("== ")}; lines = {l[:2]: l for l in out.splitlines() if l[1:3] == ": "}
    checks["K bao BitLocker"] = "BitLocker" in lines.get("K:", "") and "BitLocker" in part["K"]
    checks["U bao USB"] = sum("USB" in l for l in lines.values()) == 1 and "LOI" in part["U"] and "USB" in part["U"]
    checks["C bao se bi xoa"] = "bị xoá" in lines.get("C:", "") and "LOI" in part["C"]
    checks["D dung duoc"] = "dùng được" in lines.get("D:", "")
    checks["chuong trinh tren C bi chan"] = "chương trình đang nằm ở ổ C:" in part["chuong trinh o C, vung tam D"]
    last = part["chuong trinh va bo cai o C, tao o cai dat"]
    checks["tao o cai dat van duoc, co canh bao bo cai"] = "LOI" not in last and "Tạo ổ cài đặt" in last and "sẽ mất sau khi cài" in last
    checks["khong doi phan vung"] = vm.parts() == first
finally: vm.close()
ok = all(checks.values()); print("] DAT" if ok else "] HONG", checks); sys.exit(not ok)
