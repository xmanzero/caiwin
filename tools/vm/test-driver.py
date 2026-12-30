#!/usr/bin/env python3
"""Ổ cứng cần driver riêng (giống máy có VMD): đĩa virtio, WinPE và Windows mới đều không tự nhận.
Dùng: test-driver.py nen          tạo Windows cũ chạy trên đĩa virtio (base-virtio/)
      test-driver.py co-driver    driver được sao lưu: phải cài xong và vào Desktop
      test-driver.py khong-driver đối chứng: WinPE không thấy ổ, phải tự về Windows cũ, không xoá gì"""
import os, shutil, sys
from vmlib import ROOT, STAGE_OFF, STAGE_SIZE, VM

case = sys.argv[1]; checks = {}
def put(vm, src, dst): vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", src, "CaiWin.tmp/" + dst)

def text(name, body):
    path = f"{ROOT}/tmpb/{case}-{name}"; open(path, "w", newline="").write(body); return path

if case == "nen":
    img = f"{ROOT}/tmpb/phu.raw"; open(img, "wb").truncate(64 << 20)
    # Có một ổ virtio cắm sẵn thì Windows mới bật driver ở mức khởi động.
    vm = VM("driver-nen", base=f"{ROOT}/base", extra=["-drive", f"file={img},format=raw,if=none,id=x", "-device", "virtio-blk-pci,drive=x"])
    try:
        for f in ("viostor.inf", "viostor.sys", "viostor.cat"): put(vm, f"{ROOT}/viostor/{f}", f)
        put(vm, text("test.cmd", "\r\n".join(["@echo off", r"cd /d %1\CaiWin.tmp", "pnputil /add-driver viostor.inf /install > nen.log", "pnputil /enum-devices /connected /class SCSIAdapter >> nen.log",
            ">>caiwin.log echo [caiwin] nen-xong", "shutdown /s /f /t 0", ""])), "test.cmd")
        vm.start(pe=False); checks["cai driver"] = vm.wait(240, until="nen-xong"); checks["tat may"] = vm.wait(90); vm.power_cut()
        print(vm.read("CaiWin.tmp/nen.log")); out = f"{ROOT}/base-virtio"; os.makedirs(out, exist_ok=True)
        shutil.move(vm.disk, out + "/win.qcow2"); shutil.copy(vm.d + "/vars.fd", out)
    finally: vm.close()
else:
    vm = VM(case, base=f"{ROOT}/base-virtio", bus="virtio-blk-pci")
    try:
        for src, dst in ((f"{ROOT}/pe/iso-files/sources/boot.wim", "pe.wim"), (f"{ROOT}/pe/iso-files/boot/boot.sdi", "pe.sdi"), (f"{ROOT}/unattend.xml", "unattend.xml"), (f"{ROOT}/test.cmd", "test.cmd"),
                         *((f"{ROOT}/dist/{f}", f) for f in ("caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll"))): put(vm, src, dst)
        if case == "khong-driver": put(vm, text("them.txt", "--drivers none\r\n"), "them.txt")
        vm.start(pe=False, no_reboot=True)
        checks["chuan bi xong"] = vm.wait(300, until="prepare ma=0")
        if not vm.wait(60): vm.say("Windows cũ tắt chậm, bật nguội")
        vm.power_cut(); vm.start(pe=False)
        checks["tu tat o cuoi"] = vm.wait(1500, shots="cuoi"); vm.power_cut()
        log = vm.log().split("] prepare ma=")[-1]
        if case == "co-driver":
            checks["WinPE nap driver"] = "drvload viostor.inf ma=Ok(Some(0))" in log
            checks["nap vao Windows moi"] = "driver-ok" in log
            checks["toi Desktop"] = "desktop user=KyThuat" in log
        else:
            checks["WinPE khong thay o"] = "] start" not in log
            checks["ve Windows cu, khong xoa gi"] = "windows-chay-lai" in log and "commit" not in log
        checks["phan vung moi nguyen ven"] = vm.decoy_ok()
        print("--- prepare.log"); print(vm.read("CaiWin.tmp/prepare.log")); print("--- nhat ky"); print(log)
    finally: vm.close()
ok = all(checks.values()); print("DAT" if ok else "HONG", checks); sys.exit(not ok)
