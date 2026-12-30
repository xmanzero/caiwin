#!/usr/bin/env python3
"""Nút "Tải về" ở thẻ Bộ cài Windows: bấm chuột thật, dừng giữa chừng, tải lại từ Microsoft, xem đúng bản Pro được chọn. Không cài gì.
Vị trí bấm tính theo cửa sổ rộng 1280; đổi bố cục thẻ 1 thì sửa DL."""
import json, re, sys, time
from PIL import Image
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
[void][M]::SetProcessDPIAware()
$log = 'D:\CaiWin.tmp\caiwin.log'
function Log($t) { Add-Content $log "[caiwin] tv $t" -Encoding ascii }
for ($i = 0; $i -lt 40 -and !(Test-NetConnection 1.1.1.1 -Port 443 -InformationLevel Quiet); $i++) { Start-Sleep 3 }
$p = Start-Process D:\CaiWin.tmp\caiwin.exe -PassThru; Start-Sleep 4; $p.Refresh()
[void][M]::MoveWindow($p.MainWindowHandle, 0, 0, 1280, 752, $true); [void][M]::SetForegroundWindow($p.MainWindowHandle)
$o = New-Object M+R; [void][M]::ClientToScreen($p.MainWindowHandle, [ref]$o); $c = New-Object M+R; [void][M]::GetClientRect($p.MainWindowHandle, [ref]$c)
Log "goc=$($o.L),$($o.T) co=$($c.Ri)x$($c.B)"
$w = 'D:\CaiWin.tmp\kho\windows'; $old = ''
while (!$p.HasExited) {
  $s = ((Get-ChildItem $w -EA 0 | % Name) -join ',') + " curl=$(@(Get-Process curl -EA 0).Count -gt 0)"
  if ($s -ne $old) { Log "kho: $s"; $old = $s }
  Start-Sleep 1
}
"""
CMD = r"""@echo off
cd /d %1\CaiWin.tmp
del install.wim
ping -n 25 127.0.0.1 >nul
schtasks /create /f /tn tv /sc once /st 00:00 /ru KyThuat /it /rl highest /tr "powershell -NoProfile -ExecutionPolicy Bypass -File D:\CaiWin.tmp\tv.ps1"
schtasks /run /tn tv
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

vm = VM("tai-ve", base=BASE, extra=["-device", "qemu-xhci", "-device", "usb-tablet", "-nic", "user,model=e1000e"]); checks = {}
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

DL = (703, 179)
last = lambda: (re.findall(r"tv kho: (.*)", vm.log()) or [""])[-1]
try:
    for f, body in (("test.cmd", CMD), ("tv.ps1", PS)):
        path = f"{vm.d}/{f}"; open(path, "w", newline="").write(body.replace("\n", "\r\n")); vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", path, "CaiWin.tmp/" + f)
    for f in ("caiwin.exe", "caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll"): vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", f"{ROOT}/dist/{f}", "CaiWin.tmp/" + f)
    vm.start(pe=False); checks["mo giao dien"] = vm.wait(240, until="tv goc=")
    ox, oy, w, h = map(int, re.search(r"tv goc=(-?\d+),(-?\d+) co=(\d+)x(\d+)", vm.log()).groups()); time.sleep(8); vm.say(ox, oy, w, h)
    at = lambda x, y: click(vm, ox + x, oy + y)
    at(w - 160, 65); time.sleep(5); vm.shot("1-mo")
    menu = lambda row: (at(*DL), time.sleep(2), vm.shot("2-menu"), at(DL[0] - 100, 227 + 50 * row), time.sleep(1))
    menu(1); checks["dang tai"] = bool(until(60, lambda: "curl=True" in last())); time.sleep(6); vm.shot("3-dang-tai")
    im = Image.open(f"{vm.d}/3-dang-tai.png").convert("RGB")
    pts = [(x, y) for y in range(oy + h // 2 - 20, oy + h // 2 + 160) for x in range(ox + w // 2 + 100, ox + w // 2 + 280) if BLUE(im.getpixel((x, y)))]
    vm.say("nut dung", len(pts), last())
    lo = max(p[1] for p in pts); near = [p for p in pts if p[1] > lo - 14]; click(vm, sum(p[0] for p in near) // len(near), sum(p[1] for p in near) // len(near))
    checks["dung duoc, xoa file do"] = bool(until(30, lambda: last() == " curl=False")); time.sleep(2); vm.shot("4-da-dung")
    lo = pixels("tim", BLUE, (ox + w // 2, oy + h // 2, ox + w // 2 + 280, oy + h - 80)); vm.say("nut dong", lo); click(vm, *lo[:2]); time.sleep(3); vm.shot("5-dong")
    menu(1); t0 = time.time(); checks["tai xong"] = bool(until(420, lambda: last().startswith("windows-10-22h2.esd"))); vm.say("tai het", int(time.time() - t0)); time.sleep(12); vm.shot("6-tai-xong")
    at(*DL); time.sleep(2); vm.shot("7-menu-co-san"); at(300, 660); time.sleep(1)
    # Thẻ 1 cao thêm dòng chọn bản: tìm nút tròn của ổ E: theo ảnh 6.
    at(44, 478 + 44); time.sleep(8); vm.shot("8-chon-o"); at(w - 74, h - 32); time.sleep(4); vm.shot("9-xac-nhan")
finally: vm.close()
print(vm.log()[-600:]); ok = all(checks.values()); vm.say("DAT" if ok else "HONG", checks); sys.exit(not ok)
