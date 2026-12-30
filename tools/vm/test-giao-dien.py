#!/usr/bin/env python3
"""Cài Windows bằng chuột thật trên giao diện caiwin: chọn "Tạo ổ cài đặt", bấm Cài, xác nhận, khởi động lại, tới Desktop.
ISO nằm trên một ổ thứ hai (tmpb/iso-disk.raw).
Phần mềm khuyên dùng (và .NET 3.5) được tải trong Windows cũ; sau đó rút mạng, Windows mới phải tự cài đủ.
Trước khi cài, dữ liệu mẫu (Desktop, Zalo, Chrome) được sao lưu sang E:, Windows mới phải tự khôi phục."""
import json, os, re, subprocess, sys, time
from PIL import Image
from vmlib import ROOT, STAGE_OFF, STAGE_SIZE, VM

ISO = f"{ROOT}/tmpb/iso-disk.raw"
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
$iso = (Get-ChildItem E:\win11.iso, F:\win11.iso, G:\win11.iso, H:\win11.iso -EA 0 | Select -First 1).FullName
$U = $env:USERPROFILE; [IO.File]::WriteAllText("$U\Desktop\bao-cao.txt", 'du lieu cu cua khach')
$c = "$env:LOCALAPPDATA\Google\Chrome\User Data"; mkdir "$c\Default", "$env:APPDATA\ZaloData\media" -Force | Out-Null
Set-Content "$env:APPDATA\ZaloData\media\anh.txt" 'anh zalo'
[IO.File]::WriteAllText("$c\Default\Preferences", '{}'); [IO.File]::WriteAllText("$c\Local State", '{"profile":{"info_cache":{"Default":{"name":"Cua hang"}}}}')
[IO.File]::WriteAllText("$c\Default\Bookmarks", '{"checksum":"","roots":{"bookmark_bar":{"children":[{"id":"5","name":"DAU TRANG CU","type":"url","url":"https://maytinhhaiphong.vn/"}],"id":"1","name":"Bookmarks bar","type":"folder"},"other":{"children":[],"id":"2","name":"Other bookmarks","type":"folder"},"synced":{"children":[],"id":"3","name":"Mobile bookmarks","type":"folder"}},"version":1}')
$env:CAIWIN_SAOLUU = 'E:\'
$p = Start-Process D:\CaiWin.tmp\caiwin.exe $iso -PassThru; Start-Sleep 4; $p.Refresh()
[void][M]::MoveWindow($p.MainWindowHandle, 0, 0, 1280, 752, $true); [void][M]::SetForegroundWindow($p.MainWindowHandle)
$o = New-Object M+R; [void][M]::ClientToScreen($p.MainWindowHandle, [ref]$o); $c = New-Object M+R; [void][M]::GetClientRect($p.MainWindowHandle, [ref]$c)
Log "goc=$($o.L),$($o.T) co=$($c.Ri)x$($c.B) iso=$iso"
# May ngoai dat toa do can bam vao bam.txt: "x y"; bam xong thi xoa file.
while (!$p.HasExited) {
  if (Test-Path D:\CaiWin.tmp\bam.txt) { }
  Start-Sleep 1
}
Log "dong ma=$($p.ExitCode)"
"""
CMD = r"""@echo off
cd /d %1\CaiWin.tmp
if exist test.done goto sau
echo x> test.done
ping -n 25 127.0.0.1 >nul
schtasks /create /f /tn gd /sc once /st 00:00 /ru KyThuat /it /rl highest /tr "powershell -NoProfile -ExecutionPolicy Bypass -File D:\CaiWin.tmp\gd.ps1"
schtasks /run /tn gd
exit /b
:sau
ping -n 30 127.0.0.1 >nul
bcdedit /enum all > bcd-sau.txt
>>caiwin.log echo [caiwin] windows-chay-lai
shutdown /s /t 3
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

vm = VM("giao-dien", base=f"{ROOT}/base", extra=["-drive", f"file={ISO},format=raw,if=none,id=iso,snapshot=on", "-device", "nvme,serial=ISO,drive=iso", "-device", "qemu-xhci", "-device", "usb-tablet", "-netdev", "user,id=n0", "-device", "e1000e,netdev=n0,id=nic0"]); checks = {}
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

try:
    first = vm.parts(); C = max(first, key=lambda p: p[1]); old = {p[2] for p in first}
    for src, dst in ((text("test.cmd", CMD), "test.cmd"), (text("gd.ps1", PS), "gd.ps1"), (f"{ROOT}/dist/danh-muc-thu.json", "danh-muc.json"), *((f"{ROOT}/dist/{f}", f) for f in ("caiwin.exe", "caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll"))): put(src, dst)
    vm.start(pe=False)
    checks["mo giao dien"] = vm.wait(240, until="gd goc="); m = re.search(r"goc=(-?\d+),(-?\d+) co=(\d+)x(\d+)", vm.log()); ox, oy, w, h = map(int, m.groups()); vm.say(m.group(0)); time.sleep(10)
    at = lambda x, y: click(vm, ox + x, oy + y)
    at(w - 160, 65); time.sleep(6)  # đóng menu Start nếu đang che
    vm.shot("1-mo"); qmp(vm, *[{"execute": "input-send-event", "arguments": {"events": [{"type": "abs", "data": {"axis": a, "value": 14000}} for a in "xy"]}}])
    for _ in range(30):  # cuộn xuống cuối
        qmp(vm, *[{"execute": "input-send-event", "arguments": {"events": [{"type": "btn", "data": {"down": d, "button": "wheel-down"}}]}} for d in (True, False)])
    time.sleep(1); vm.shot("1b-cuon")
    # Đã cuộn hết thì "Tạo ổ cài đặt" luôn cách đáy cửa sổ 120 điểm ảnh.
    at(44, h - 120); time.sleep(12); vm.shot("2-chon")
    btn = (w - 74, h - 32); im = Image.open(f"{vm.d}/2-chon.png").convert("RGB"); checks["nut Cai mo khoa"] = BLUE(im.getpixel((ox + btn[0], oy + h - 48)))
    at(*btn); time.sleep(2); vm.shot("3-xac-nhan")
    # Hộp thoại giữa cửa sổ: nút Cài chưa bấm được khi chưa đánh dấu.
    box = (ox + w // 2 - 280, oy + 40, ox + w // 2 + 280, oy + h - 70)
    im = Image.open(f"{vm.d}/3-xac-nhan.png").convert("RGB"); g = [(x, y) for y in range(box[1], box[3]) for x in range(box[0] + 200, box[2]) if im.getpixel((x, y)) == (0xc3, 0xce, 0xdb)]
    checks["phai danh dau moi cho cai"] = bool(g)
    if not g: raise SystemExit(f"khong thay hop xac nhan {checks}")
    gx, gy = sum(p[0] for p in g) // len(g), sum(p[1] for p in g) // len(g)
    click(vm, box[0] + 32, gy - 44); time.sleep(1); vm.shot("4-danh-dau"); click(vm, gx, gy); time.sleep(5); vm.shot("5-dang-chep")
    def ready():
        vm.shot("6-cho"); im = Image.open(f"{vm.d}/6-cho.png").convert("RGB")
        p = [(x, y) for y in range(box[1] + 60, box[3], 2) for x in range(box[0] + 330, box[2], 2) if BLUE(im.getpixel((x, y)))]
        return (sum(q[0] for q in p) // len(p), sum(q[1] for q in p) // len(p)) if len(p) > 900 else None
    r = until(700, ready); checks["chuan bi xong"] = bool(r); mid = vm.parts(); checks["them o cai dat"] = len(mid) == len(first) + 1
    if r:
        vm.shot("7-san-sang"); qmp(vm, {"execute": "set_link", "arguments": {"name": "nic0", "up": False}}); click(vm, *r)
        def log():
            c = next(p for p in vm.parts() if p[2] == C[2]); return vm.read("ProgramData/CaiWin/caiwin.log", c[0], c[1])
        checks["Windows moi don xong"] = bool(until(1500, lambda: "don xong" in log())); time.sleep(20); vm.shot("8-dang-hoan-thien")
        checks["sau khi cai"] = bool(until(1200, lambda: "sau-cai xong loi=0" in log())); time.sleep(15); vm.shot("9-xong")
        key = lambda *k: (qmp(vm, {"execute": "send-key", "arguments": {"keys": [{"type": "qcode", "data": x} for x in k]}}), time.sleep(0.4))
        key("esc"); key("meta_l", "r"); time.sleep(3); [key(x) for x in "chrome"]; key("ret"); time.sleep(25); vm.shot("10-chrome")
        click(vm, 712, 599); time.sleep(15); vm.shot("11-dau-trang"); checks["tat Windows binh thuong"] = vm.shutdown()
        c = next(p for p in vm.parts() if p[2] == C[2]); get = lambda f: vm.read("Users/Admin/" + f, c[0], c[1])
        checks["khoi phuc va phan mem tach rieng"] = all(f"sau-cai {i}: Done" in log() for i in ("khoi-phuc-zalo", "khoi-phuc-chrome", "zalo", "chrome"))
        for name, f, want in (("Desktop", "Desktop/bao-cao.txt", "du lieu cu"), ("Zalo", "AppData/Roaming/ZaloData/media/anh.txt", "anh zalo"), ("Chrome", "AppData/Local/Google/Chrome/User Data/Default/Bookmarks", "DAU TRANG CU")):
            checks["tu khoi phuc " + name] = want in get(f)
        print(log()); checks["phan vung nhu ban dau"] = vm.parts() == first
    checks["phan vung moi nguyen ven"] = vm.decoy_ok()
finally: vm.close()
ok = all(checks.values()); vm.say("DAT" if ok else "HONG", checks); sys.exit(not ok)
