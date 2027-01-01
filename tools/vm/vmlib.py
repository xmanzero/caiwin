"""Tiện ích máy ảo thử: QEMU + Secure Boot + TPM, đọc file trong đĩa ảo không cần root."""
import fcntl, json, os, shutil, signal, socket, subprocess, tempfile, time

ROOT = "/fast/caiwin"
OV = "/usr/share/OVMF/"
# DIA=-mbr: máy BIOS, có System Reserved riêng. DIA=-mbr1: máy BIOS, file khởi động nằm chung ổ C:. Trống: UEFI.
DIA = os.environ.get("DIA", ""); DISK = f"{ROOT}/disk{DIA}"; BASE = f"{ROOT}/base{DIA}"
STAGE_OFF, STAGE_SIZE, DECOY_OFF, DECOY_SIZE = map(int, open(f"{DISK}/layout.txt").read().split())


class VM:
    # Thiếu các tối ưu hv_* thì Windows có TPM ảo đứng tới 10 phút lúc tắt máy (đo: gốc 2/3 đứng, có hv 0/11).
    cpu = "host,hv_relaxed,hv_vapic,hv_spinlocks=0x1fff,hv_vpindex,hv_runtime,hv_synic,hv_stimer,hv_time,hv_frequencies"
    smp = "6"
    first = ",bootindex=1"  # "": để firmware tự theo thứ tự khởi động đã lưu

    def __init__(self, name, secure=True, base=None, bus="nvme", extra=()):
        """base: thư mục có win.qcow2 + vars.fd của một Windows đã cài sẵn. bus="virtio-blk-pci": ổ mà WinPE không tự nhận."""
        name += DIA; self.d = f"{ROOT}/vm/{name}"; self.name = name; self.bus = "ide-hd" if DIA and bus == "nvme" else bus; self.extra = list(extra); self.t0 = time.time()
        # Không cho hai lượt cùng tên chạy một lúc: chúng sẽ đè đĩa và nhật ký của nhau.
        os.makedirs(f"{ROOT}/vm", exist_ok=True); self.lock = open(f"{ROOT}/vm/{name}.lock", "w")
        fcntl.flock(self.lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        shutil.rmtree(self.d, ignore_errors=True); os.makedirs(self.d)
        self.code = "OVMF_CODE_4M.ms.fd" if secure else "OVMF_CODE_4M.fd"
        shutil.copy(f"{base}/vars.fd" if base and not DIA else OV + self.code.replace("CODE", "VARS"), self.d + "/vars.fd")
        self.disk = self.d + "/disk.qcow2"
        for src, fmt, out in ((f"{base}/win.qcow2", "qcow2", self.disk) if base else (f"{DISK}/base.raw", "raw", self.disk), (f"{ROOT}/pe/boot.img", "raw", self.d + "/boot.qcow2")):
            subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", src, "-F", fmt, out], check=True)
        self.tpmdir = tempfile.mkdtemp(prefix="caiwin-tpm-")  # AppArmor chỉ cho swtpm ghi ở /tmp
        self.p = None

    def say(self, *a): print(f"[{self.name} {time.time()-self.t0:4.0f}s]", *a, flush=True)

    def start(self, pe, no_reboot=False):
        """OVMF Secure Boot thỉnh thoảng treo khi chưa chạy gì của khách: bật lại tối đa 4 lần."""
        before = self.log().count("] start") if pe else 0
        for _ in range(4):
            self._launch(pe, no_reboot); end = time.time() + (60 if pe else 25)
            while time.time() < end:
                time.sleep(3)
                if (self.log().count("] start") > before) if pe else self.has_display(): return
            self.say("firmware ảo treo, bật lại"); self.power_cut()
        raise RuntimeError("OVMF treo 4 lần liên tiếp")

    def has_display(self):
        self.shot("khoi-dong")
        try:
            from PIL import Image
            return Image.open(f"{self.d}/khoi-dong.png").size != (640, 480)
        except OSError: return False

    def _launch(self, pe, no_reboot=False):
        """pe=True: khởi động từ WinPE và thoát khi máy khởi động lại. pe=False: từ đĩa đích."""
        self.tpm = subprocess.Popen(["swtpm", "socket", "--tpm2", "--tpmstate", f"dir={self.tpmdir}", "--ctrl", f"type=unixio,path={self.tpmdir}/sock"], stderr=subprocess.DEVNULL)
        while not os.path.exists(self.tpmdir + "/sock"): time.sleep(0.1)
        a = ["qemu-system-x86_64", "-machine", "q35,smm=on,accel=kvm,kernel-irqchip=split", "-cpu", self.cpu, "-smp", self.smp, "-m", "4096",
             "-global", "ICH9-LPC.disable_s3=1",
             "-global", "driver=cfi.pflash01,property=secure,value=on",
             "-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={OV}{self.code}", "-drive", f"if=pflash,format=raw,unit=1,file={self.d}/vars.fd",
             "-drive", f"file={self.disk},if=none,id=t,discard=unmap", "-device", f"{self.bus},drive=t,serial=DISK{self.first}", *self.extra,
             "-chardev", f"socket,id=tpm,path={self.tpmdir}/sock", "-tpmdev", "emulator,id=tpm0,chardev=tpm", "-device", "tpm-crb,tpmdev=tpm0",
             "-display", "none", "-vga", "std", "-nic", "none", "-qmp", f"unix:{self.d}/qmp.sock,server=on,wait=off"]
        if DIA and not pe:  # máy cũ: SeaBIOS, không TPM, không UEFI
            a = [x for i, x in enumerate(a) if "pflash" not in x and not (x == "-drive" and "pflash" in a[i + 1]) and not (x == "-global" and "pflash" in a[i + 1])]
            i = a.index("-chardev"); del a[i:i + 6]
        if pe or no_reboot: a += ["-no-reboot"]
        if pe: a += ["-drive", f"file={self.d}/boot.qcow2,if=none,id=b", "-device", "nvme,drive=b,serial=BOOT,bootindex=0"]
        self.p = subprocess.Popen(a)

    def running(self): return self.p is not None and self.p.poll() is None

    def power_cut(self):
        """Giết QEMU ngay: tương đương rút điện (bộ nhớ đệm trong máy ảo mất hết)."""
        if self.running(): self.p.send_signal(signal.SIGKILL); self.p.wait()
        self.tpm.terminate(); self.tpm.wait()
        for f in (self.tpmdir + "/sock", self.d + "/qmp.sock"):
            if os.path.exists(f): os.unlink(f)

    def shutdown(self, limit=240):
        """Bấm nút nguồn, chờ Windows tự tắt. Đọc đĩa lúc Windows đang chạy có thể thấy thư mục chưa ghi xong."""
        s = socket.socket(socket.AF_UNIX); s.settimeout(5); s.connect(self.d + "/qmp.sock"); f = s.makefile("rw"); f.readline()
        for c in ("qmp_capabilities", "system_powerdown"):
            f.write(json.dumps({"execute": c}) + "\n"); f.flush()
            while "return" not in (r := json.loads(f.readline())) and "error" not in r: pass
        s.close(); end = time.time() + limit
        while self.running() and time.time() < end: time.sleep(1)
        self.shot("tat-may"); return not self.running()

    def shot(self, label):
        try:
            from PIL import Image
            s = socket.socket(socket.AF_UNIX); s.settimeout(5); s.connect(self.d + "/qmp.sock"); f = s.makefile("rw"); f.readline()
            for c in ({"execute": "qmp_capabilities"}, {"execute": "screendump", "arguments": {"filename": f"{self.d}/s.ppm"}}):
                f.write(json.dumps(c) + "\n"); f.flush()
                while "return" not in (r := json.loads(f.readline())) and "error" not in r: pass
            s.close(); Image.open(f"{self.d}/s.ppm").save(f"{self.d}/{label}.png")
        except (OSError, ValueError): pass

    def wait(self, limit, until=None, shots=None, step=3, after=""):
        """Chờ máy ảo tắt, hoặc nhật ký có chuỗi until. Trả về False nếu quá giờ."""
        end = time.time() + limit; last = 0
        while time.time() < end:
            alive = self.running()  # hỏi trước khi đọc nhật ký: máy có thể tắt ngay sau dòng cần tìm
            if until:
                log = self.log()
                if after in log and until in (log.split(after)[-1] if after else log): return True
            if not alive: return until is None
            if shots: self.shot(shots)
            if time.time() - last > 15: last = time.time(); self.shot(f"t{last - self.t0:04.0f}")  # ảnh theo thời gian để tra lỗi
            time.sleep(step)
        self.shot("qua-gio"); return False

    def on_part(self, offset, size, mode, *cmd):
        """Chạy lệnh trên một vùng của đĩa ảo ('@' = file vùng đó). Đọc được cả khi máy ảo đang chạy."""
        r = subprocess.run(["sudo", "-S", "-p", "", "bash", f"{ROOT}/with-part.sh", self.disk, str(offset), str(size), mode, *cmd],
                           input=os.environ["SUDO_PASS"] + "\n", capture_output=True, text=True, errors="replace")
        if r.returncode == 9: raise RuntimeError(r.stderr)
        return r.stdout

    def read(self, path, offset=STAGE_OFF, size=STAGE_SIZE):
        return self.on_part(offset, size, "ro", "ntfscat", "-f", "@", path)

    def parts(self):
        """Bảng phân vùng hiện tại: [(offset, size, partition_guid)]."""
        t = json.loads(self.on_part(0, 0, "ro", "sfdisk", "-J", "@"))["partitiontable"]
        return sorted((p["start"] * 512, p["size"] * 512, p.get("uuid") or p["node"].rsplit("part", 1)[1]) for p in t["partitions"] if p["type"] not in ("5", "f"))

    def log(self): return self.read("CaiWin.tmp/caiwin.log")
    def decoy_ok(self): return self.read("CaiWin.tmp/moi.txt", DECOY_OFF, DECOY_SIZE) == open(f"{DISK}/moi.txt").read()

    def close(self):
        if self.p: self.power_cut()  # cả khi QEMU đã thoát: còn swtpm phải dọn
        shutil.rmtree(self.tpmdir, ignore_errors=True)

