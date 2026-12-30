#!/usr/bin/env python3
"""Thử cài thật trong máy ảo. Dùng: test-install.py binh-thuong | rut-dien | sai-dich"""
import sys
from vmlib import VM

case = sys.argv[1]
# Bài rút điện bật tắt nhiều lần nên dùng firmware không SMM, tránh lỗi treo của OVMF.
vm = VM(case, secure=case != "rut-dien"); checks = {}
try:
    if case == "sai-dich":
        vm.on_part(0, 0, "rw", "sgdisk", "-u", "3:99999999-9999-4999-8999-999999999999", "@")
        assert "99999999-9999" in vm.on_part(0, 0, "ro", "sgdisk", "-i", "3", "@")
    vm.start(pe=True)
    if case == "rut-dien":
        checks["bung toi 30%"] = vm.wait(400, until="apply 30%"); vm.say("RUT DIEN"); vm.power_cut(); vm.start(pe=True)
    checks["WinPE tu thoat"] = vm.wait(600, shots="winpe"); vm.say("WinPE xong"); vm.power_cut()
    log = vm.log()
    if case == "sai-dich":
        checks["tu choi, chua xoa"] = "LOI da-xoa=false" in log and "commit" not in log
    else:
        checks["cai xong"] = "installed" in log
        if case == "rut-dien": checks["da cai lai lan 2"] = "commit lan=2" in log
        if checks["cai xong"]:
            vm.start(pe=False); checks["Windows tu tat"] = vm.wait(900, shots="windows"); vm.power_cut()
            log = vm.log(); checks["toi Desktop"] = "desktop user=KyThuat pc=CAIWIN-TEST sys=C:" in log
    checks["phan vung moi nguyen ven"] = vm.decoy_ok()
finally:
    vm.close()
ok = all(checks.values())
vm.say("DAT" if ok else "HONG", checks)
print("\n".join("    " + l for l in log.splitlines()))
sys.exit(not ok)
