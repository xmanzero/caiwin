#!/usr/bin/env python3
"""Cài Windows lên ổ thứ hai ngay trong Windows đang chạy (máy A), rồi lắp ổ đó sang máy B và bật lên.
Dùng: test-o-khac.py uefi|bios     NGUON=w11.esd|w10.esd
uefi: ổ đích mới tinh. bios: ổ đích đang có phân vùng và dữ liệu cũ, máy B dùng BIOS cũ."""
import os, re, subprocess, sys, time
import vmlib
from vmlib import BASE, ROOT, STAGE_OFF, STAGE_SIZE, VM

kind = sys.argv[1]; esd = os.environ.get("NGUON", "w11.esd" if kind == "uefi" else "w10.esd"); checks = {}
CMD = r"""@echo off
cd /d %1\CaiWin.tmp
if exist test.done exit /b
echo x> test.done
for %%d in (E F G H I) do if exist %%d:\@ESD@ set NG=%%d:\@ESD@
bcdedit /enum all > bcd-truoc.txt
bcdedit /enum firmware > fw-truoc.txt
>dp.txt echo list disk
>>dp.txt echo list volume
diskpart /s dp.txt > o-truoc.txt
caiwin-cli.exe disks --iso %NG% > disks.txt 2>&1
powershell -NoProfile -ExecutionPolicy Bypass -File thu.ps1 %NG%
bcdedit /enum all > bcd-sau.txt
bcdedit /enum firmware > fw-sau.txt
diskpart /s dp.txt > o-sau.txt
>>caiwin.log echo [caiwin] thu-xong
shutdown /s /t 3
"""
PS = r"""param($ng)
$ids = @(Select-String -Path disks.txt -Pattern '--disk "(.*)"' | % { $_.Matches[0].Groups[1].Value })
function Go($name, $verb, $id, $more) { "== $name" | Add-Content thu.log; $p = Start-Process .\caiwin-cli.exe -ArgumentList "$verb --disk `"$id`" --iso $ng --index 9 $more" -Wait -PassThru -NoNewWindow -RedirectStandardOutput o.txt -RedirectStandardError e.txt; Get-Content o.txt, e.txt | Add-Content thu.log; "ma=$($p.ExitCode)" | Add-Content thu.log }
$dich = $ids | ? { $_ -match 'DICH' }; $win = $ids | ? { $_ -match '\|DISK' }; $src = $ids | ? { $_ -match 'NGUON' }
Go 'o-windows' 'install-disk' $win ''
Go 'o-bo-cai' 'install-disk' $src ''
Go 'o-sai-ma' 'install-disk' ($dich -replace '\|\d+\|', '|1|') ''
$t = Get-Date
Go 'cai' 'install-disk' $dich "--boot @KIEU@ --unattend unattend.xml --pick duoi-file,widgets-app,dotnet35"
"giay=$([int]((Get-Date) - $t).TotalSeconds)" | Add-Content thu.log
"""
name = f"o-khac-{kind}-{esd[:-4]}"
ng = "nguon2" if "h2" in esd else "nguon"; target = f"{ROOT}/vm/{name}-dich.qcow2"
os.makedirs(f"{ROOT}/vm", exist_ok=True)
if os.path.exists(target): os.unlink(target)
if kind == "bios":  # ổ cũ có sẵn phân vùng và dữ liệu
    old = target + ".raw"; subprocess.run(f"truncate -s 64G {old} && sgdisk -n 1:2048:+20G -t 1:0700 -n 2:0:+10G -t 2:0700 {old} >/dev/null && qemu-img convert -O qcow2 {old} {target} && rm {old}", shell=True, check=True)
else: subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", target, "64G"], check=True)
a = VM(name, base=BASE, extra=["-drive", f"file={ROOT}/tmpb/{ng}.raw,format=raw,if=none,id=ng,snapshot=on", "-device", "nvme,serial=NGUON,drive=ng",
                               "-drive", f"file={target},if=none,id=dich,discard=unmap", "-device", "nvme,serial=DICH,drive=dich"])
def put(name, text):
    f = f"{a.d}/{name}"; open(f, "w", newline="\r\n").write(text); a.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", f, "CaiWin.tmp/" + name)
b = None
try:
    for f in ("caiwin.exe", "caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll"): a.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", f"{ROOT}/dist/{f}", "CaiWin.tmp/" + f)
    a.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", f"{ROOT}/unattend-khac.xml", "CaiWin.tmp/unattend.xml")
    put("test.cmd", CMD.replace("@ESD@", esd)); put("thu.ps1", PS.replace("@KIEU@", kind))
    a.start(pe=False)
    checks["may A chay xong"] = a.wait(3600, until="thu-xong")
    a.wait(60); a.power_cut()
    r = lambda f: a.read("CaiWin.tmp/" + f)
    log = r("thu.log"); print("--- disks.txt"); print(r("disks.txt")); print("--- thu.log"); print(log)
    part = {k: v for k, v in re.findall(r"== (\S+)\n(.*?)(?=\n== |\Z)", log.replace("\r", ""), re.S)}
    for k in ("o-windows", "o-bo-cai", "o-sai-ma"): checks[f"tu choi {k}"] = "ma=1" in part.get(k, "")
    checks["cai len o dich"] = "ma=0" in part.get("cai", "") and "XONG" in part.get("cai", "")
    print("--- o-sau"); print(r("o-sau.txt"))
    checks["khong sua khoi dong may A"] = r("bcd-truoc.txt") == r("bcd-sau.txt") != "" and r("fw-truoc.txt") == r("fw-sau.txt") != ""
    checks["du lieu may A nguyen ven"] = a.decoy_ok()
    a.start(pe=False); time.sleep(60); a.shot("may-a-sau"); checks["may A van khoi dong"] = a.running(); a.power_cut()
    if not checks["cai len o dich"]: raise SystemExit(1)

    if kind == "bios": vmlib.DIA = "-mbr"
    b = VM(name + "-may-b"); os.unlink(b.disk); b.disk = target
    b.start(pe=False)
    win = max(b.parts(), key=lambda p: p[1])
    def blog(): return b.on_part(win[0], win[1], "ro", "ntfscat", "-f", "@", "ProgramData/CaiWin/caiwin.log")
    end = time.time() + 1200
    while time.time() < end and "sau-cai xong" not in (t := blog()): time.sleep(5); b.shot("may-b")
    b.shot("may-b-xong"); print("--- may B"); print(t)
    checks["may B toi Desktop"] = "khac desktop user=KyThuat" in t
    checks["may B lam xong phan sau cai"] = "sau-cai xong loi=0" in t
    print("phan vung:", b.parts())
finally:
    a.close()
    if b: b.close()
ok = all(checks.values()); a.say("DAT" if ok else "HONG", checks); sys.exit(not ok)
