#!/usr/bin/env python3
"""Rút điện giữa lúc cài phần mềm trong Windows mới: lần đăng nhập sau phải tự làm tiếp, không làm lại mục đã xong."""
import json, sys, time
from vmlib import ROOT, STAGE_OFF, STAGE_SIZE, VM

IDS = ["duoi-file", "solitaire", "7zip", "winrar", "everything", "vlc", "notepadpp", "teamviewer"]
c = json.load(open(f"{ROOT}/dist/danh-muc-thu.json", encoding="utf-8"))
for k in ("apps", "office", "tweaks", "bloat"): c[k] = [i for i in c[k] if i["id"] in IDS]
CMD = r"""@echo off
cd /d %1\CaiWin.tmp
if exist test.done exit /b
echo x> test.done
ping -n 20 127.0.0.1 >nul
schtasks /create /f /tn sc /sc once /st 00:00 /ru KyThuat /it /rl highest /tr "cmd /c D:\CaiWin.tmp\sc.cmd"
schtasks /run /tn sc
"""
RUN = r"""set P=C:\ProgramData\CaiWin
mkdir %P%
copy D:\CaiWin.tmp\caiwin*.exe %P%
copy D:\CaiWin.tmp\sau-cai.json %P%
cd /d %P%
:lai
caiwin-cli.exe download --pick 7zip,winrar,everything,vlc,notepadpp,teamviewer || (ping -n 5 127.0.0.1 >nul & goto lai)
ren kho phan-mem
start "" caiwin.exe sau-cai
"""
vm = VM("sc-dien", base=f"{ROOT}/base", extra=["-nic", "user,model=e1000e"]); checks = {}
C = max(vm.parts(), key=lambda p: p[1]); log = lambda: vm.read("ProgramData/CaiWin/caiwin.log", C[0], C[1])
def until(limit, f):
    end = time.time() + limit
    while time.time() < end:
        if f(): return True
        time.sleep(1)
    return False
try:
    for f, body in (("test.cmd", CMD), ("sc.cmd", RUN), ("sau-cai.json", json.dumps(c, ensure_ascii=False))):
        path = f"{vm.d}/{f}"; open(path, "w", newline="", encoding="utf-8").write(body.replace("\n", "\r\n"))
        vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", path, "CaiWin.tmp/" + f)
    for f in ("caiwin-cli.exe", "caiwin.exe"): vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", f"{ROOT}/dist/{f}", "CaiWin.tmp/" + f)
    vm.start(pe=False)
    checks["dang cai do dang"] = until(400, lambda: "sau-cai winrar" in log()) and "sau-cai xong" not in log()
    vm.shot("dang-lam"); vm.say("RUT DIEN"); vm.power_cut(); vm.start(pe=False)
    checks["tu lam tiep"] = until(400, lambda: "sau-cai xong loi=0" in log()); time.sleep(8); vm.shot("xong")
    text = log(); print(text)
    checks["khong lam lai muc da xong"] = all(text.count(f"sau-cai {i}:") == 1 for i in ("duoi-file", "solitaire", "teamviewer")) and text.count("bat-dau") == 2
    checks["xoa bo cai"] = until(90, lambda: not vm.read("ProgramData/CaiWin/phan-mem/vlc.msi", C[0], C[1])) and "chua xoa" not in text
finally: vm.close()
ok = all(checks.values()); vm.say("DAT" if ok else "HONG", checks); sys.exit(not ok)
