#!/usr/bin/env python3
"""Bấm chuột thật trên giao diện: thẻ "Cài lên ổ khác", chọn ổ, cài, bấm Dừng giữa chừng, cài lại, "Tắt máy để tháo ổ".
Sau đó lắp ổ sang máy B và chờ tới Desktop."""
import os, re, subprocess, sys, time
from PIL import Image
import json, socket
from vmlib import BASE, ROOT, STAGE_OFF, STAGE_SIZE, VM

PS = r"""
Add-Type @'
using System; using System.Runtime.InteropServices;
public class M { public struct R { public int L,T,Ri,B; }
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out R r);
 [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref R r);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int t,bool r);
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(int f,int x,int y,int d,int e); }
'@
[void][M]::SetProcessDPIAware()
$log = 'D:\CaiWin.tmp\caiwin.log'
function Log($t) { Add-Content $log "[caiwin] gd $t" -Encoding ascii }
$iso = (Get-ChildItem E:\w10.esd, F:\w10.esd, G:\w10.esd, H:\w10.esd -EA 0 | Select -First 1).FullName
$p = Start-Process D:\CaiWin.tmp\caiwin.exe $iso -PassThru; Start-Sleep 6; $p.Refresh()
[void][M]::MoveWindow($p.MainWindowHandle, 0, 0, 1280, 752, $true); [void][M]::SetForegroundWindow($p.MainWindowHandle)
$o = New-Object M+R; [void][M]::ClientToScreen($p.MainWindowHandle, [ref]$o); $c = New-Object M+R; [void][M]::GetClientRect($p.MainWindowHandle, [ref]$c)
Log "goc=$($o.L),$($o.T) co=$($c.Ri)x$($c.B) iso=$iso"
"""
CMD = r"""@echo off
cd /d %1\CaiWin.tmp
if exist test.done exit /b
echo x> test.done
ping -n 25 127.0.0.1 >nul
bcdedit /enum all > bcd-truoc.txt
bcdedit /enum firmware > fw-truoc.txt
schtasks /create /f /tn gd /sc once /st 00:00 /ru KyThuat /it /rl highest /tr "powershell -NoProfile -ExecutionPolicy Bypass -File D:\CaiWin.tmp\gd.ps1"
schtasks /run /tn gd
"""
def qmp(vm, *cmds):
    import socket
    s = socket.socket(socket.AF_UNIX); s.settimeout(5); s.connect(vm.d + "/qmp.sock"); f = s.makefile("rw"); f.readline()
    for c in ({"execute": "qmp_capabilities"}, *cmds):
        f.write(json.dumps(c) + "\n"); f.flush()
        while "return" not in (r := json.loads(f.readline())) and "error" not in r: pass
        assert "error" not in r, r
    s.close()

def click(vm, x, y):
    vm.shot("truoc-bam"); w, h = Image.open(f"{vm.d}/truoc-bam.png").size
    ax = lambda v, m: {"type": "abs", "data": {"axis": "xy"[m], "value": int(v * 32767 / (w, h)[m])}}
    qmp(vm, {"execute": "input-send-event", "arguments": {"events": [ax(x, 0), ax(y, 1)]}}); time.sleep(0.4)
    for down in (True, False):
        qmp(vm, {"execute": "input-send-event", "arguments": {"events": [{"type": "btn", "data": {"down": down, "button": "left"}}]}}); time.sleep(0.15)


target = f"{ROOT}/vm/o-khac-gd-dich.qcow2"
if os.path.exists(target): os.unlink(target)
subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", target, "64G"], check=True)
vm = VM("o-khac-gd", base=BASE, extra=["-drive", f"file={ROOT}/tmpb/nguon.raw,format=raw,if=none,id=ng,snapshot=on", "-device", "nvme,serial=NGUON,drive=ng", "-drive", f"file={target},if=none,id=dich,discard=unmap", "-device", "nvme,serial=DICH,drive=dich", "-device", "qemu-xhci", "-device", "usb-tablet"]); checks = {}; b = None
def put(src, dst): vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", src, "CaiWin.tmp/" + dst)
def text(name, body):
    path = f"{ROOT}/tmpb/gd-{name}"; open(path, "w", newline="").write(body.replace("\n", "\r\n")); return path
def pixels(label, test, box=None):
    """Tâm vùng điểm ảnh thoả điều kiện, dùng để tìm nút theo màu."""
    vm.shot(label); im = Image.open(f"{vm.d}/{label}.png").convert("RGB"); x0, y0, x1, y1 = box or (0, 0, *im.size); px = im.load()
    pts = [(x, y) for y in range(y0, min(y1, im.height), 2) for x in range(x0, min(x1, im.width), 2) if test(px[x, y])]
    return (sum(p[0] for p in pts) // len(pts), sum(p[1] for p in pts) // len(pts), len(pts)) if pts else None
BLUE = lambda c: abs(c[0] - 0x0b) < 6 and abs(c[1] - 0x5c) < 6 and abs(c[2] - 0xad) < 6
def until(limit, f):
    end = time.time() + limit
    while time.time() < end:
        if (r := f()): return r
        time.sleep(2)


RED = lambda c: abs(c[0] - 0xb4) < 6 and abs(c[1] - 0x23) < 6 and abs(c[2] - 0x18) < 6
try:
    for src, dst in ((text("k-test.cmd", CMD), "test.cmd"), (text("k-gd.ps1", PS), "gd.ps1"), *((f"{ROOT}/dist/{f}", f) for f in ("caiwin.exe", "caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll"))): put(src, dst)
    vm.start(pe=False)
    checks["mo giao dien"] = vm.wait(240, until="gd goc="); m = re.search(r"goc=(-?\d+),(-?\d+) co=(\d+)x(\d+)", vm.log()); ox, oy, w, h = map(int, m.groups()); vm.say(m.group(0)); time.sleep(10)
    at = lambda x, y: click(vm, ox + x, oy + y)
    def wheel(way): 
        qmp(vm, {"execute": "input-send-event", "arguments": {"events": [{"type": "abs", "data": {"axis": a, "value": 14000}} for a in "xy"]}})
        for _ in range(30): qmp(vm, *[{"execute": "input-send-event", "arguments": {"events": [{"type": "btn", "data": {"down": d, "button": way}}]}} for d in (True, False)])
        time.sleep(1)
    at(w - 160, 65); time.sleep(6)  # đóng menu Start nếu đang che
    # Tab Sau khi cài: bỏ hết phần mềm, máy ảo không có mạng để tải.
    at(495, 27); time.sleep(3); vm.shot("0-tab3"); at(182, 178); time.sleep(3); vm.shot("0b-bo-het"); at(230, 27); time.sleep(3)
    at(w * 3 // 4, 148); time.sleep(8); vm.shot("1-the"); wheel("wheel-down"); vm.shot("2-cuon")
    # Ổ đích là ổ trống, dòng cuối của thẻ số 2 (cửa sổ luôn 1280x752, đã cuộn hết).
    at(300, h - 220); time.sleep(12); vm.shot("3-chon-o")
    btn = (w - 74, h - 32); im = Image.open(f"{vm.d}/3-chon-o.png").convert("RGB"); checks["nut Cai mo khoa"] = BLUE(im.getpixel((ox + btn[0], oy + h - 48)))
    if not checks["nut Cai mo khoa"]: raise SystemExit("chua chon duoc o")
    box = (ox + w // 2 - 280, oy + 40, ox + w // 2 + 280, oy + h - 70)
    def begin(tag):
        at(*btn); time.sleep(3); vm.shot(tag + "-xac-nhan"); im = Image.open(f"{vm.d}/{tag}-xac-nhan.png").convert("RGB")
        g = [(x, y) for y in range(box[1], box[3]) for x in range(box[0] + 200, box[2]) if im.getpixel((x, y)) == (0xc3, 0xce, 0xdb)]
        checks["phai danh dau moi cho cai"] = bool(g)
        if not g: raise SystemExit(f"khong thay hop xac nhan {checks}")
        gx, gy = sum(p[0] for p in g) // len(g), sum(p[1] for p in g) // len(g)
        click(vm, box[0] + 32, gy - 44); time.sleep(1); click(vm, gx, gy); time.sleep(5); vm.shot(tag + "-dang-cai")
    def low():  # hàng nút của hộp thoại: cách đáy trắng 34 điểm ảnh
        vm.shot("cho"); im = Image.open(f"{vm.d}/cho.png").convert("RGB")
        return im, max((y for y in range(box[1], box[3]) if im.getpixel((box[0] + 5, y)) == (255, 255, 255)), default=box[3]) - 38
    def button():  # nút chính tô kín màu xanh, chữ trắng; nút Dừng nền trắng
        im, y = low(); p = [x for x in range(box[0] + 200, box[2] - 24) if BLUE(im.getpixel((x, y - 11)))]
        return (sum(p) // len(p), y) if len(p) > 40 else None
    begin("4"); time.sleep(70); vm.shot("5-truoc-dung")
    click(vm, box[2] - 50, low()[1])  # nút Dừng
    r = until(120, button); vm.shot("6-da-dung"); checks["dung duoc"] = bool(r); click(vm, *r); time.sleep(12); vm.shot("7-sau-dung")
    begin("8"); r = until(2400, button); vm.shot("9-xong"); checks["cai xong"] = bool(r)
    c = vm.read("CaiWin.tmp/caiwin.log"); click(vm, *r)
    checks["nut tat may"] = vm.wait(240); vm.power_cut(); checks["du lieu may A nguyen ven"] = vm.decoy_ok()
    b = VM("o-khac-gd-may-b"); os.unlink(b.disk); b.disk = target; b.start(pe=False); win = max(b.parts(), key=lambda p: p[1])
    done = until(1200, lambda: "sau-cai xong" in b.on_part(win[0], win[1], "ro", "ntfscat", "-f", "@", "ProgramData/CaiWin/caiwin.log"))
    time.sleep(15); b.shot("xong"); print(b.on_part(win[0], win[1], "ro", "ntfscat", "-f", "@", "ProgramData/CaiWin/caiwin.log")); checks["may B toi Desktop, xong"] = bool(done)
finally:
    vm.close()
    if b: b.close()
ok = all(checks.values()); vm.say("DAT" if ok else "HONG", checks); sys.exit(not ok)
