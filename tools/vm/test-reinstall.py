#!/usr/bin/env python3
"""Cài lại từ trong Windows cũ, chỉ có một đĩa, rút điện giữa chừng. Cần base/win.qcow2.
Dùng: test-reinstall.py truoc-xoa | sau-format | sau-boot
ESD=1: dùng bộ cài nén kiểu ESD (tmpb/install.esd), như ISO của Media Creation Tool.
NGUON=w11.esd | w10.esd | w11-25h2.esd | w11-24h2.esd | w11-23h2.esd: bộ cài tải từ Microsoft, để nguyên một file trên ổ thứ hai (tmpb/nguon.raw, nguon2.raw), chạy bằng --iso."""
import os, re, subprocess, sys, time
from vmlib import BASE, ROOT, STAGE_OFF, STAGE_SIZE, VM

CUT = {"truoc-xoa": "] start", "sau-format": "format-ok", "sau-boot": "boot-ok"}
case = sys.argv[1]; src_esd = os.environ.get("NGUON", ""); NG = "nguon2" if "h2" in src_esd else "nguon"
extra = ["-drive", f"file={ROOT}/tmpb/{NG}.raw,format=raw,if=none,id=ng,snapshot=on", "-device", "nvme,serial=NGUON,drive=ng", "-device", "ide-cd,bus=ide.2"]  # thêm ổ CD trống: nó cũng giành ký tự if src_esd else []
vm = VM(case + ("-esd" if os.environ.get("ESD") else "") + ("-" + src_esd[:-4] if src_esd else ""), base=BASE, extra=extra); checks = {}
NEW = "] prepare ma="  # nhật ký của lần cài đầu nằm trước dòng này
try:
    for src, dst in ((f"{ROOT}/pe/iso-files/sources/boot.wim", "pe.wim"), (f"{ROOT}/pe/iso-files/boot/boot.sdi", "pe.sdi"),
                     *((f"{ROOT}/dist/{f}", f) for f in ("caiwin.exe", "caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll")), (f"{ROOT}/unattend.xml", "unattend.xml"), (f"{ROOT}/test.cmd", "test.cmd")):
        vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", src, "CaiWin.tmp/" + dst)
    if os.environ.get("ESD"): vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", f"{ROOT}/tmpb/install.esd", "CaiWin.tmp/install.wim")
    if src_esd:
        t = open(f"{ROOT}/test.cmd", ).read(); old = "--image install.wim --index 1 --pe pe.wim --sdi pe.sdi"; assert old in t
        t = t.replace(old, "--iso %NG% --index 9 --pick dotnet35").replace("caiwin-cli.exe prepare", f"del install.wim pe.wim pe.sdi\nfor %%d in (E F G H I) do if exist %%d:\\{src_esd} set NG=%%d:\\{src_esd}\ncaiwin-cli.exe info --iso %NG% > ban.txt 2>&1\ncaiwin-cli.exe prepare", 1)
        t = t.replace("shutdown /r /f /t 0", "dir /s /b phan-mem > goi.txt\ndir > tam.txt\nshutdown /r /f /t 0", 1)
        t = t.replace("\n:sau\n", "\n:sau\nver > ban-moi.txt\n", 1)
        f = f"{vm.d}/test.cmd"; open(f, "w", newline="\r\n").write(t); vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", f, "CaiWin.tmp/test.cmd")
    vm.start(pe=False, no_reboot=True)
    checks["chuan bi xong"] = vm.wait(300, until="prepare ma=0")
    if not checks["chuan bi xong"]: raise SystemExit(vm.read("CaiWin.tmp/prepare.log"))
    # Windows trong máy ảo đôi khi đứng rất lâu ở cuối bước tắt máy; quá 60 giây thì bật nguội.
    if not vm.wait(60): vm.say("Windows cũ tắt chậm, bật nguội")
    vm.power_cut(); vm.start(pe=False)
    checks["WinPE tu o cung"] = checks["chuan bi xong"] and vm.wait(1100, until=CUT[case], step=0.3, after=NEW)
    vm.say("RUT DIEN"); vm.power_cut()
    at_cut = vm.log().split(NEW)[-1]; vm.start(pe=False)
    checks["tu tat sau khi bat lai"] = vm.wait(2000, shots="sau-cat"); vm.power_cut()
    log = vm.log().split(NEW)[-1]
    if case == "truoc-xoa":
        checks["cat truoc khi xoa"] = "commit" not in at_cut
        checks["ve Windows cu, khong xoa gi"] = "windows-chay-lai" in log and "commit" not in log
    else:
        checks["toi Desktop moi"] = "desktop user=KyThuat" in log
        vm.start(pe=False); checks["khoi dong lai binh thuong"] = vm.wait(200); vm.power_cut()
        bcd = vm.read("CaiWin.tmp/bcd-sau.txt")
        checks["het muc WinPE"] = bool(bcd) and "CaiWin" not in bcd
        letters = [re.findall(r"Volume \d+ +([A-Z]?) +(\S*) +NTFS", vm.read(f"CaiWin.tmp/o-{w}.txt")) for w in ("truoc", "sau")]
        print("ky tu o truoc/sau:", letters); letter = [{n: l for l, n in x} for x in letters]
        checks["ky tu o cua khach giu nguyen"] = all(letter[0].get(n) == letter[1].get(n) for n in ("STAGE", "MOI", "KHOIDONG", "NGUON"))
        print("so muc Windows trong BCD:", len(re.findall(r"winload\.efi", bcd)))
    if src_esd:
        for f in ("ban.txt", "goi.txt", "tam.txt", "ban-moi.txt"): print("---", f); print(vm.read("CaiWin.tmp/" + f))
        checks["goi .NET lay tu esd"] = "netfx3" in vm.read("CaiWin.tmp/goi.txt").lower()
        checks["dung ban Windows"] = {"w11": "10.0.26300", "w10": "10.0.19045", "w11-25h2": "10.0.26200", "w11-24h2": "10.0.26100", "w11-23h2": "10.0.22631"}[src_esd[:-4]] in vm.read("CaiWin.tmp/ban-moi.txt")
    checks["phan vung moi nguyen ven"] = vm.decoy_ok()
finally:
    vm.close()
ok = all(checks.values())
vm.say("DAT" if ok else "HONG", checks)
print("--- prepare.log"); print(vm.read("CaiWin.tmp/prepare.log"))
print("--- nhat ky"); print("\n".join(l for l in vm.log().splitlines() if not re.search(r"apply [1-9]0%", l)))
sys.exit(not ok)
