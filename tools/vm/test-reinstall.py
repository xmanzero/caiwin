#!/usr/bin/env python3
"""Cài lại từ trong Windows cũ, chỉ có một đĩa, rút điện giữa chừng. Cần base/win.qcow2.
Dùng: test-reinstall.py truoc-xoa | sau-format | sau-boot
ESD=1: dùng bộ cài nén kiểu ESD (tmpb/install.esd), như ISO của Media Creation Tool."""
import os, re, subprocess, sys, time
from vmlib import BASE, ROOT, STAGE_OFF, STAGE_SIZE, VM

CUT = {"truoc-xoa": "] start", "sau-format": "format-ok", "sau-boot": "boot-ok"}
case = sys.argv[1]
vm = VM(case + ("-esd" if os.environ.get("ESD") else ""), base=BASE); checks = {}
NEW = "] prepare ma="  # nhật ký của lần cài đầu nằm trước dòng này
try:
    for src, dst in ((f"{ROOT}/pe/iso-files/sources/boot.wim", "pe.wim"), (f"{ROOT}/pe/iso-files/boot/boot.sdi", "pe.sdi"),
                     *((f"{ROOT}/dist/{f}", f) for f in ("caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll")), (f"{ROOT}/unattend.xml", "unattend.xml"), (f"{ROOT}/test.cmd", "test.cmd")):
        vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", src, "CaiWin.tmp/" + dst)
    if os.environ.get("ESD"): vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", f"{ROOT}/tmpb/install.esd", "CaiWin.tmp/install.wim")
    vm.start(pe=False, no_reboot=True)
    checks["chuan bi xong"] = vm.wait(300, until="prepare ma=0")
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
        checks["ky tu o cua khach giu nguyen"] = all(letter[0].get(n) == letter[1].get(n) for n in ("STAGE", "MOI", "KHOIDONG"))
        print("so muc Windows trong BCD:", len(re.findall(r"winload\.efi", bcd)))
    checks["phan vung moi nguyen ven"] = vm.decoy_ok()
finally:
    vm.close()
ok = all(checks.values())
vm.say("DAT" if ok else "HONG", checks)
print("--- prepare.log"); print(vm.read("CaiWin.tmp/prepare.log"))
print("--- nhat ky"); print("\n".join(l for l in vm.log().splitlines() if not re.search(r"apply [1-9]0%", l)))
sys.exit(not ok)
