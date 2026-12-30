#!/usr/bin/env python3
"""Máy chỉ có ổ C: (--stage new): thu nhỏ C: làm vùng tạm, cài, rồi trả lại. Bảng phân vùng cuối phải giống hệt ban đầu.
D: của máy ảo chỉ để điều khiển bài thử, caiwin không dùng tới.
Dùng: test-mot-o.py binh-thuong | truoc-xoa | sau-format | sau-boot | dang-don | huy | giu-lai"""
import json, re, sys
from vmlib import ROOT, STAGE_OFF, STAGE_SIZE, VM

CUT = {"truoc-xoa": "] start", "sau-format": "format-ok", "sau-boot": "boot-ok", "dang-don": "don bat-dau"}
case = sys.argv[1]
HUY = r"""@echo off
cd /d %1\CaiWin.tmp
if exist test.done goto sau
echo x> test.done
set A=--target C --stage new --image install.wim --index 1 --sdi pe.sdi --unattend unattend.xml
rem 1: boot.wim hong -> phai tu tra lai o C:
caiwin-cli.exe prepare %A% --pe hong.wim > prepare.log 2>&1
>>caiwin.log echo [caiwin] hong ma=%errorlevel%
echo list volume> dp.txt
diskpart /s dp.txt > vol1.txt
rem 2: chuan bi xong roi huy
caiwin-cli.exe prepare %A% --pe pe.wim >> prepare.log 2>&1
>>caiwin.log echo [caiwin] chuan-bi ma=%errorlevel%
diskpart /s dp.txt > vol2.txt
for %%d in (E F G H I J K L M N O P Q R S T U V W) do if exist %%d:\CaiWin.tmp\vung-tam.json caiwin-cli.exe cancel --stage %%d >> prepare.log 2>&1
>>caiwin.log echo [caiwin] huy ma=%errorlevel%
:sau
bcdedit /enum all > bcd-sau.txt
>>caiwin.log echo [caiwin] huy-xong
shutdown /s /f /t 3
"""

class OneDisk(VM):
    def log(self):
        """Gộp nhật ký ở D:, ở vùng tạm và ở Windows mới."""
        out = self.read("CaiWin.tmp/caiwin.log").split(NEW)[-1] if NEW else self.read("CaiWin.tmp/caiwin.log")
        now = self.parts()
        for off, size, uid in now:
            if uid not in OLD_IDS: out += self.read("CaiWin.tmp/caiwin.log", off, size)
        c = next(p for p in now if p[2] == C[2])
        return out + self.read("ProgramData/CaiWin/caiwin.log", c[0], c[1])

LABEL = re.compile(r"CAIWIN +NTFS")  # không khớp tên máy CAIWIN-TEST
NEW = ""; OLD_IDS = set()
vm = OneDisk("mot-o-" + case, base=f"{ROOT}/base"); checks = {}
# ổ C: là phân vùng lớn nhất
first = VM.parts(vm); C = max(first, key=lambda p: p[1]); OLD_IDS = {p[2] for p in first}
def put(src, dst): vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", src, "CaiWin.tmp/" + dst)
def text(name, body):
    path = f"{ROOT}/tmpb/{case}-{name}"; open(path, "w", newline="").write(body.replace("\n", "\r\n")); return path
def count(s): return vm.log().count(s)
try:
    for src, dst in ((f"{ROOT}/pe/iso-files/sources/boot.wim", "pe.wim"), (f"{ROOT}/pe/iso-files/boot/boot.sdi", "pe.sdi"), (f"{ROOT}/unattend.xml", "unattend.xml"),
                     (text("test.cmd", HUY) if case == "huy" else f"{ROOT}/test.cmd", "test.cmd"), (text("stage.txt", "new\n"), "stage.txt"), (text("hong.wim", "khong phai wim"), "hong.wim"),
                     *((f"{ROOT}/dist/{f}", f) for f in ("caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll"))): put(src, dst)
    if case == "giu-lai": put(text("them.txt", "--keep-stage yes\n"), "them.txt")
    if case == "huy":
        vm.start(pe=False, no_reboot=True); checks["chay xong"] = vm.wait(400, until="huy-xong"); vm.wait(90); vm.power_cut(); log = vm.log()
        checks["hong thi bao loi"] = "] hong ma=1" in log; checks["chuan bi duoc"] = "] chuan-bi ma=0" in log; checks["huy duoc"] = "] huy ma=0" in log
        checks["co vung tam truoc khi huy"] = bool(LABEL.search(vm.read("CaiWin.tmp/vol2.txt"))); checks["loi thi vung tam da xoa"] = (v := vm.read("CaiWin.tmp/vol1.txt")) != "" and not LABEL.search(v)
    else:
        vm.start(pe=False, no_reboot=True)
        checks["chuan bi xong"] = vm.wait(400, until="prepare ma=0"); NEW = "] prepare ma="
        if not vm.wait(60): vm.say("Windows cũ tắt chậm, bật nguội")
        vm.power_cut(); mid = vm.parts(); checks["C nho lai, them 1 phan vung"] = len(mid) == len(first) + 1 and next(p for p in mid if p[2] == C[2])[1] < C[1]
        vm.start(pe=False)
        if case in CUT:
            checks["toi luc cat"] = vm.wait(1300, until=CUT[case], step=0.3); vm.say("RUT DIEN"); vm.power_cut(); vm.start(pe=False)
        checks["tu tat"] = vm.wait(1800, shots="cuoi"); vm.power_cut(); log = vm.log()
        if case == "truoc-xoa":
            checks["ve Windows cu, khong xoa gi"] = "windows-chay-lai" in log and "commit" not in log
        else:
            vm.start(pe=False); checks["khoi dong lai"] = vm.wait(300); vm.power_cut(); log = vm.log()
            checks["toi Desktop"] = "desktop user=KyThuat" in log; checks["don xong"] = "don xong" in log and "don LOI" not in log
    if case != "truoc-xoa":
        if case == "giu-lai":
            checks["o cai dat con nguyen"] = vm.parts() == mid
            o = next(p for p in mid if p[2] not in OLD_IDS)
            checks["da bo dau vung tam"] = "vung-tam.json" not in vm.on_part(o[0], o[1], "ro", "ntfsls", "-f", "@", "-p", "CaiWin.tmp") and "job.json" in vm.on_part(o[0], o[1], "ro", "ntfsls", "-f", "@", "-p", "CaiWin.tmp")
        else: checks["bang phan vung nhu ban dau"] = vm.parts() == first
        bcd = vm.read("CaiWin.tmp/bcd-sau.txt"); checks["BCD sach"] = bool(bcd) and "CaiWin" not in bcd
    checks["phan vung moi nguyen ven"] = vm.decoy_ok()
finally: vm.close()
ok = all(checks.values()); vm.say("DAT" if ok else "HONG", checks)
print("--- prepare.log"); print(vm.read("CaiWin.tmp/prepare.log")); print("--- nhat ky"); print("\n".join(l for l in vm.log().splitlines() if not re.search(r"(apply|driver) [1-9]0%", l)))
if not ok: print("dau ", first); print("cuoi", vm.parts())
sys.exit(not ok)
