#!/usr/bin/env python3
"""Khởi động vào WinPE bằng USB, chạy caiwin từ ổ USB và cài thẳng, không dùng vùng tạm.
Dùng: test-winpe.py part|part-hen|part-bl|disk|trang     DIA=|-mbr|-mbr1  BO=w10.esd|w11.esd|iso  KIT=thư mục chứa file chạy
part: chỉ xoá phân vùng Windows cũ (có driver virtio để kiểm tra lấy lại driver).
part-hen: như part, nhưng Windows cũ đã hẹn một lần cài lại chưa chạy.   part-bl: ổ C: cũ đang khoá BitLocker.   disk: xoá cả ổ.
trang: cài vào ổ trắng thứ hai, Windows cũ còn nguyên ở ổ kia; máy phải tự vào Windows mới (chỉ UEFI)."""
import os, re, subprocess, sys, time
import vmlib
from vmlib import BASE, DIA, ROOT, STAGE_OFF, STAGE_SIZE, VM

kind = sys.argv[1]; src = os.environ.get("BO", "w10.esd" if DIA else "w11.esd"); dist = os.environ.get("KIT", f"{ROOT}/dist"); checks = {}
vmlib_decoy = (vmlib.DECOY_OFF, vmlib.DECOY_SIZE)
KIT_OFF, KIT_SIZE = 1 << 20, (8 << 30) - (2 << 20)
KIT = r"""@echo off
cd /d %1\
if exist xong.txt wpeutil shutdown & exit
echo start>> nhat-ky.txt
for %%d in (C D E F G H I J K L) do if exist %%d:\@SRC@ set NG=%%d:\@SRC@
echo nguon=%NG%>> nhat-ky.txt
caiwin-cli.exe parts --iso %NG% > parts.txt 2>&1
caiwin-cli.exe disks --iso %NG% > disks.txt 2>&1
set "DISK=@DISK@"
set "TARGET=@DISK@|@OFF@|@SIZE@"
set "EFI=@DISK@|@EFI@"
if not "%EFI%"=="%TARGET%" call :go tu-choi-efi --part "%EFI%"
for %%n in (2 3 4) do call :go tu-choi-usb%%n --part "%%n|8589934592|QEMU QEMU HARDDISK|KIT|1048576|8587837440"
call :go tu-choi-sai-ma --part "%TARGET%9"
echo %time%>> nhat-ky.txt
call :go cai @WHERE@ --drivers all --unattend unattend.xml
echo %time%>> nhat-ky.txt
for %%d in (C D E F G H I J K L M N O P Q R S T U V W) do for %%b in (EFI\Microsoft\Boot\BCD Boot\BCD) do if exist %%d:\%%b bcdedit /store %%d:\%%b /enum all >> bcd.txt 2>&1
dir /b > dir.txt
echo xong> xong.txt
echo het>> nhat-ky.txt
wpeutil shutdown
exit
:go
echo == %1>> thu.txt
caiwin-cli.exe install-disk %2 %3 %4 %5 %6 %7 %8 %9 --iso %NG% --index @IDX@ @BOOT@ --pick duoi-file,widgets-app >> thu.txt 2>&1
>> thu.txt echo ma=%errorlevel%
exit /b
"""
name = f"winpe-{kind}-{src.split('.')[0]}"; os.makedirs(f"{ROOT}/vm", exist_ok=True)
tag = name + DIA; kit = f"{ROOT}/vm/{tag}-kit.qcow2"
if os.path.exists(kit): os.unlink(kit)
subprocess.run(f"truncate -s 8G {kit}.raw && sgdisk -n 1:2048:{(KIT_OFF + KIT_SIZE) // 512 - 1} -t 1:0700 {kit}.raw >/dev/null && qemu-img convert -O qcow2 {kit}.raw {kit} && rm {kit}.raw", shell=True, check=True)
srcdisk = f"{ROOT}/tmpb/{'iso-disk' if src == 'iso' else 'nguon2' if 'h2' in src else 'nguon'}.raw"
usb = lambda n, f, fmt, opt="": ["-drive", f"file={f},format={fmt},if=none,id={n}{opt}", "-device", f"usb-storage,drive={n},serial={n.upper()}"]
base = BASE if kind in ("part-hen", "part-bl") or DIA else f"{ROOT}/base-virtio"
blank = []
if kind == "trang":
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", f"{ROOT}/vm/{tag}-trang.qcow2", "64G"], check=True)
    blank = ["-drive", f"file={ROOT}/vm/{tag}-trang.qcow2,if=none,id=trang,discard=unmap", "-device", "nvme,drive=trang,serial=TRANG"]
vm = VM(name, base=base, extra=[*blank, "-device", "qemu-xhci", *usb("kit", kit, "qcow2"), *usb("nguon", srcdisk, "raw", ",snapshot=on")])
subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", f"{ROOT}/pe/boot-trong.img", "-F", "raw", vm.d + "/boot.qcow2"], check=True)
def on_disk(path, do):
    keep, vm.disk = vm.disk, path
    try: return do()
    finally: vm.disk = keep
new_disk = f"{ROOT}/vm/{tag}-trang.qcow2" if blank else vm.disk
on_kit = lambda mode, *cmd: on_disk(kit, lambda: vm.on_part(KIT_OFF, KIT_SIZE, mode, *cmd))
put = lambda f, to: on_kit("rw", "ntfscp", "-f", "@", f, to)
cat = lambda f: on_kit("ro", "ntfscat", "-f", "@", f).replace("\r", "")
try:
    on_kit("rw", "mkfs.ntfs", "-Q", "-F", "-L", "KIT", "@")
    old = vm.parts(); win = max((p for p in old if p[0] < STAGE_OFF), key=lambda p: p[1])
    iso = "win11.iso" if src == "iso" else src; idx = "6" if src == "iso" else "9"
    body = KIT.replace("@SRC@", iso).replace("@OFF@", str(win[0])).replace("@SIZE@", str(win[1])).replace("@EFI@", f"{old[0][0]}|{old[0][1]}").replace("@DISK@", "0|107374182400|" + ("QEMU HARDDISK|DISK" if DIA else "QEMU NVMe Ctrl|DISK _00000001.")).replace("@IDX@", idx).replace("@WHERE@", '--disk "%DISK%"' if kind == "disk" else '--part "trang:1|68719476736|QEMU NVMe Ctrl|TRANG _00000001."' if kind == "trang" else '--part "%TARGET%"').replace("@BOOT@", f"--boot {'bios' if DIA else 'uefi'}" if kind == "disk" else "")
    open(vm.d + "/kit.cmd", "w", newline="\r\n").write(body); put(vm.d + "/kit.cmd", "kit.cmd"); put(f"{ROOT}/unattend-khac.xml", "unattend.xml")
    for f in ("caiwin.exe", "caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll"): put(f"{dist}/{f}", f)
    if kind == "part-hen":
        # Windows cũ chuẩn bị cài lại rồi tắt máy, chưa khởi động vào bước cài.
        cmd = "@echo off\ncd /d %1\\CaiWin.tmp\nif exist test.done exit /b\necho x> test.done\nfor %%d in (E F G H I) do if exist %%d:\\w10.esd set NG=%%d:\\w10.esd\nfor %%d in (E F G H I) do if exist %%d:\\kit.cmd set K=%%d:\n%K%\\caiwin-cli.exe prepare --target C --stage E --iso %NG% --index 9 --drivers none > hen.txt 2>&1\necho [caiwin] hen-xong>> caiwin.log\nshutdown /s /t 3\n"
        open(vm.d + "/test.cmd", "w", newline="\r\n").write(cmd); vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", vm.d + "/test.cmd", "CaiWin.tmp/test.cmd")
        vm.start(pe=False); vm.wait(1500, until="hen-xong"); vm.wait(60); vm.power_cut(); print(vm.read("CaiWin.tmp/hen.txt")); checks["da hen cai lai"] = "SAN SANG" in vm.read("CaiWin.tmp/hen.txt")
    if kind == "part-bl":
        ps = "Enable-BitLocker C: -TpmProtector -UsedSpaceOnly -SkipHardwareTest; while ((Get-BitLockerVolume C:).VolumeStatus -ne 'FullyEncrypted') { Start-Sleep 3 }; 'C ' + (Get-BitLockerVolume C:).ProtectionStatus"
        cmd = f'@echo off\ncd /d %1\\CaiWin.tmp\nif exist test.done exit /b\necho x> test.done\npowershell -NoProfile -Command "{ps}" > hen.txt 2>&1\necho [caiwin] hen-xong>> caiwin.log\nshutdown /s /t 3\n'
        open(vm.d + "/test.cmd", "w", newline="\r\n").write(cmd); vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", vm.d + "/test.cmd", "CaiWin.tmp/test.cmd")
        vm.start(pe=False); vm.wait(900, until="hen-xong"); vm.wait(60); vm.power_cut(); checks["C: da khoa BitLocker"] = "C On" in vm.read("CaiWin.tmp/hen.txt")
    for _ in range(4):
        vm._launch(pe=True); end = time.time() + 90
        while time.time() < end and "start" not in cat("nhat-ky.txt"): time.sleep(4)
        if "start" in cat("nhat-ky.txt"): break
        vm.shot("khong-vao-pe"); vm.power_cut()
    checks["WinPE chay xong"] = vm.wait(2400, shots="pe"); vm.power_cut()
    log = cat("thu.txt"); print(cat("nhat-ky.txt"), "--- parts", cat("parts.txt"), "--- disks", cat("disks.txt"), "--- thu", log, "--- bcd", cat("bcd.txt"), "--- dir", cat("dir.txt"), sep="\n")
    part = {k: v for k, v in re.findall(r"== (\S+)\n(.*?)(?=\n== |\Z)", log, re.S)}
    for k in ("tu-choi-sai-ma", "tu-choi-efi")[:1 if DIA == "-mbr1" else 2]: checks[k] = "ma=1" in part.get(k, "")
    checks["tu-choi-usb"] = any("qua USB" in part.get(f"tu-choi-usb{n}", "") for n in "234")
    checks["cai"] = "ma=0" in part.get("cai", "") and "XONG" in part.get("cai", ""); checks["don thu muc tam"] = "caiwin-tam" not in cat("dir.txt")
    if kind != "disk":
        checks["bang phan vung y nguyen"] = old == vm.parts(); checks["o khac nguyen ven"] = vm.decoy_ok()
    if kind == "part-hen": checks["khong con muc cai cu"] = "caiwin" not in cat("bcd.txt").lower() and "bootsequence" not in cat("bcd.txt").lower() and vm.read("CaiWin.tmp/job.json", *vmlib_decoy) == "" != vm.read("CaiWin.tmp/job-cu.json", *vmlib_decoy)
    if kind == "part-bl": checks["bao mat du lieu ma hoa"] = "BitLocker" in part.get("cai", "")
    if not checks["cai"]: raise SystemExit(1)
    vm.extra = vm.extra[:len(blank) + 2]
    if blank: vm.first = ""
    vm.start(pe=False)
    new = win if kind not in ("disk", "trang") else max(on_disk(new_disk, vm.parts), key=lambda p: p[1])
    wlog = lambda: on_disk(new_disk, lambda: vm.on_part(new[0], new[1], "ro", "ntfscat", "-f", "@", "ProgramData/CaiWin/caiwin.log"))
    end = time.time() + 1200
    while time.time() < end and "sau-cai xong" not in (t := wlog()): time.sleep(5); vm.shot("windows")
    print(t); checks["toi Desktop"] = "khac desktop user=KyThuat" in t; checks["lam xong phan sau cai"] = "sau-cai xong loi=0" in t
    if kind == "part" and not DIA: checks["co lai driver cu"] = "viostor" in vm.on_part(new[0], new[1], "ro", "ntfsls", "-f", "-p", "Windows/System32/DriverStore/FileRepository", "@")
finally: vm.close()
ok = all(checks.values()); vm.say("DAT" if ok else "HONG", checks); sys.exit(not ok)
