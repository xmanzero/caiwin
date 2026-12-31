#!/usr/bin/env python3
"""Thẻ "Ổ dữ liệu có BitLocker" ở Tab 1, bấm chuột thật: lưu mã khôi phục, rồi tắt BitLocker. Không cài gì."""
import json, re, subprocess, sys, time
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
$log = 'D:\CaiWin.tmp\caiwin.log'
function Log($t) { Add-Content $log "[caiwin] tv $t" -Encoding ascii }
$env:CAIWIN_MA = 'D:\'
$p = Start-Process D:\CaiWin.tmp\caiwin.exe -PassThru; Start-Sleep 8; $p.Refresh()
[void][M]::MoveWindow($p.MainWindowHandle, 0, 0, 1280, 752, $true); [void][M]::SetForegroundWindow($p.MainWindowHandle)
$o = New-Object M+R; [void][M]::ClientToScreen($p.MainWindowHandle, [ref]$o); $c = New-Object M+R; [void][M]::GetClientRect($p.MainWindowHandle, [ref]$c)
Log "goc=$($o.L),$($o.T) co=$($c.Ri)x$($c.B)"
$old = ''
while (!$p.HasExited) { $s = "file=$(@(Get-ChildItem D:\BitLocker-*.txt).Count) K=$((Get-BitLockerVolume K:).VolumeStatus) $(Get-Content K:\khach.txt)"; if ($s -ne $old) { Log $s; $old = $s }; Start-Sleep 1 }
"""
CMD = r"""@echo off
cd /d %1\CaiWin.tmp
powershell -NoProfile -ExecutionPolicy Bypass -File ma.ps1 > ma.txt 2>&1
schtasks /create /f /tn tv /sc once /st 00:00 /ru KyThuat /it /rl highest /tr "powershell -NoProfile -ExecutionPolicy Bypass -File D:\CaiWin.tmp\tv.ps1"
schtasks /run /tn tv
"""
MA = r"""$n = (Get-Disk | ? PartitionStyle -eq RAW).Number; Initialize-Disk $n -PartitionStyle GPT; New-Partition -DiskNumber $n -UseMaximumSize -DriveLetter K | Format-Volume -FileSystem NTFS -Confirm:$false
Set-Content K:\khach.txt 'du-lieu'; Enable-BitLocker K: -PasswordProtector -Password (ConvertTo-SecureString 'MatKhau#123' -AsPlainText -Force) -UsedSpaceOnly
while ((Get-BitLockerVolume K:).VolumeStatus -ne 'FullyEncrypted') { Start-Sleep 1 }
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

raw = f"{ROOT}/tmpb/bl-gd.raw"; subprocess.run(f"rm -f {raw}; truncate -s 2G {raw}", shell=True, check=True)
vm = VM("bl-gd", base=BASE, extra=["-device", "qemu-xhci", "-device", "usb-tablet", "-drive", f"file={raw},format=raw,if=none,id=kk", "-device", "nvme,serial=KKK,drive=kk"]); checks = {}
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

SAVE, OFF = tuple(map(int, sys.argv[1].split(","))) if len(sys.argv) > 1 else None, tuple(map(int, sys.argv[2].split(","))) if len(sys.argv) > 2 else None
try:
    for f, body in (("test.cmd", CMD), ("tv.ps1", PS), ("ma.ps1", MA)):
        path = f"{vm.d}/{f}"; open(path, "w", newline="").write(body.replace("\n", "\r\n")); vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", path, "CaiWin.tmp/" + f)
    for f in ("caiwin.exe", "caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll"): vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", f"{ROOT}/dist/{f}", "CaiWin.tmp/" + f)
    vm.start(pe=False); checks["mo giao dien"] = vm.wait(300, until="tv goc=")
    ox, oy, w, h = map(int, re.search(r"tv goc=(-?\d+),(-?\d+) co=(\d+)x(\d+)", vm.log()).groups()); time.sleep(8)
    click(vm, ox + w - 160, oy + 65); time.sleep(6); vm.shot("1-mo")
    if SAVE:
        click(vm, *SAVE); checks["luu duoc file ma"] = bool(until(40, lambda: "file=1" in vm.log())); time.sleep(4); vm.shot("2-da-luu")
        b = pixels("tim", BLUE, (ox + w // 2, oy + h // 2, ox + w // 2 + 280, oy + h - 80)); click(vm, *b[:2]); time.sleep(3); vm.shot("3-dong")
        click(vm, *OFF); time.sleep(4); vm.shot("4-dang-tat"); checks["tat duoc, du lieu con"] = bool(until(240, lambda: "K=FullyDecrypted du-lieu" in vm.log())); time.sleep(6); vm.shot("5-da-tat")
finally: vm.close()
print(vm.log()[-500:]); ok = all(checks.values()); vm.say("DAT" if ok else "HONG", checks); sys.exit(not ok)
