#!/usr/bin/env python3
"""Khởi động boot.img trong máy ảo, chờ nó tự tắt, đọc log agent ghi vào vùng tạm.
Đạt khi giao diện chạy được và agent thoát bình thường.
Dùng: run-vm.py <tên> <on|off = Secure Boot> [giây tối đa]"""
import json, os, re, shutil, socket, subprocess, sys, tempfile, time
from PIL import Image

name, secure, limit = sys.argv[1], sys.argv[2] == "on", int(sys.argv[3]) if len(sys.argv) > 3 else 90
d = f"/fast/caiwin/vm/{name}"
shutil.rmtree(d, ignore_errors=True); os.makedirs(d)
tp = tempfile.mkdtemp(prefix="caiwin-tpm-")  # AppArmor chỉ cho swtpm ghi ở /tmp, không cho /fast
ov = "/usr/share/OVMF/"
code, vars_ = ("OVMF_CODE_4M.ms.fd", "OVMF_VARS_4M.ms.fd") if secure else ("OVMF_CODE_4M.fd", "OVMF_VARS_4M.fd")
shutil.copy(ov + vars_, d + "/vars.fd")
subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", "/fast/caiwin/pe/boot.img", "-F", "raw", d + "/boot.qcow2"], check=True)
subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", d + "/disk.qcow2", "64G"], check=True)
shutil.copy("/fast/caiwin/pe/stage.img", d + "/stage.img")
tpm = subprocess.Popen(["swtpm", "socket", "--tpm2", "--tpmstate", f"dir={tp}", "--ctrl", f"type=unixio,path={tp}/sock"])
time.sleep(0.5)
vm = subprocess.Popen(["qemu-system-x86_64", "-name", name, "-machine", "q35,smm=on,accel=kvm", "-cpu", "host", "-smp", "4", "-m", "4096",
    "-global", "ICH9-LPC.disable_s3=1",  # OVMF Secure Boot (SMM) treo nếu để S3
    "-global", "driver=cfi.pflash01,property=secure,value=on",
    "-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={ov}{code}", "-drive", f"if=pflash,format=raw,unit=1,file={d}/vars.fd",
    "-drive", f"file={d}/boot.qcow2,if=none,id=b", "-device", "nvme,drive=b,serial=BOOT,bootindex=0",
    "-drive", f"file={d}/disk.qcow2,if=none,id=t", "-device", "nvme,drive=t,serial=TARGET",
    "-chardev", f"socket,id=tpm,path={tp}/sock", "-tpmdev", "emulator,id=tpm0,chardev=tpm", "-device", "tpm-crb,tpmdev=tpm0",
    "-drive", f"file={d}/stage.img,format=raw,if=none,id=s", "-device", "nvme,drive=s,serial=STAGE",
    "-display", "none", "-vga", "std", "-nic", "none", "-no-reboot",
    "-qmp", f"unix:{d}/qmp.sock,server=on,wait=off"])

def shot(label):
    s = socket.socket(socket.AF_UNIX); s.connect(d + "/qmp.sock"); f = s.makefile("rw")
    f.readline()
    for cmd in ({"execute": "qmp_capabilities"}, {"execute": "screendump", "arguments": {"filename": f"{d}/{label}.ppm"}}):
        f.write(json.dumps(cmd) + "\n"); f.flush()
        while "return" not in (r := json.loads(f.readline())) and "error" not in r: pass
    s.close(); Image.open(f"{d}/{label}.ppm").save(f"{d}/{label}.png")

t = time.time()
try:
    while time.time() - t < limit and vm.poll() is None:
        try: shot("man-hinh"); n = int(time.time() - t) // 4; shutil.copy(d + "/man-hinh.png", f"{d}/t{n*4:03d}.png")
        except (OSError, ValueError): pass  # máy ảo vừa tắt giữa lúc chụp
        time.sleep(1)
    timed_out = vm.poll() is None
finally:
    vm.kill(); vm.wait(); tpm.terminate(); tpm.wait(); shutil.rmtree(tp, ignore_errors=True)
# Log nằm liền khối trong ảnh đĩa FAT32 thô nên đọc thẳng được, không cần mount
log = [m.decode("utf-8", "replace") for m in re.findall(rb"\[caiwin\] ([^\r\n]*)", open(d + "/stage.img", "rb").read())]
want = "secureboot=on" if secure else "secureboot="
ok = not timed_out and "ui-running" in log and "end" in log and any(l.startswith(want) for l in log)
print(f"{name}: {'DAT' if ok else 'HONG'} sau {time.time()-t:.0f} giay\n  " + "\n  ".join(log))
sys.exit(not ok)
