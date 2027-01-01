#!/usr/bin/env python3
"""Sao lưu từ Windows cũ ngay trong WinPE rồi so từng file. Dùng: test-sao-luu-pe.py chep|cai|cai-bl|rut|hong|hong-reg   KIT=thư mục chứa file chạy
Windows cũ có: OneDrive (file đã tải và chưa tải), Desktop nằm trong OneDrive, Documents chuyển sang ổ khác, hai tài khoản,
thư mục lạ ở gốc ổ, file chỉ chủ của nó đọc được, đường dẫn dài. cai: cài luôn Windows mới rồi xem dữ liệu đã về đúng chỗ chưa.
cai-bl: như cai, nhưng ổ C: cũ đang khoá BitLocker, phải mở bằng mã khôi phục.
rut: rút ổ lưu khi đang chép, cắm lại rồi thử cài với bản dở dang. hong: như cai, nhưng Windows cũ mất file khởi động.
hong-reg: như chep, nhưng SYSTEM và NTUSER.DAT của Windows cũ hỏng, phải báo thiếu Documents ở ổ khác."""
import json, os, re, socket, subprocess, sys, time
from vmlib import BASE, DECOY_OFF, ROOT, STAGE_OFF, STAGE_SIZE, VM

kind = sys.argv[1]; dist = os.environ.get("KIT", f"{ROOT}/dist"); checks = {}; G = 1 << 30
KIT_OFF, KIT_SIZE, FAT_OFF, FAT_SIZE = 1 << 20, 8 * G, 8 * G + (1 << 20), 6 * G
PS = r"""
$ErrorActionPreference = 'Stop'; $d = 'D:\CaiWin.tmp'; $U = $env:USERPROFILE; $utf = New-Object Text.UTF8Encoding $false
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class M {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] public struct Reg { public uint size; public string name; public string version; public IntPtr id; public uint idLen; public IntPtr file; public uint fileLen; public Guid guid; }
  [StructLayout(LayoutKind.Sequential)] public struct Pol { public uint size; public ushort hyd, hydMod, pop, popMod; public uint insync, hard, manage; }
  [DllImport("cldapi.dll", CharSet = CharSet.Unicode, PreserveSig = false)] static extern void CfRegisterSyncRoot(string path, ref Reg r, ref Pol p, uint flags);
  [DllImport("cldapi.dll", CharSet = CharSet.Unicode, PreserveSig = false)] static extern void CfOpenFileWithOplock(string path, uint flags, out IntPtr h);
  [DllImport("cldapi.dll", PreserveSig = false)] static extern void CfConvertToPlaceholder(IntPtr h, byte[] id, uint len, uint flags, IntPtr usn, IntPtr ov);
  [DllImport("cldapi.dll")] static extern void CfCloseHandle(IntPtr h);
  [DllImport("userenv.dll", CharSet = CharSet.Unicode, PreserveSig = false)] public static extern void CreateProfile(string sid, string name, StringBuilder path, uint len);
  public static void Root(string path) {
    var r = new Reg { name = "Thu", version = "1", guid = Guid.NewGuid() }; r.size = (uint)Marshal.SizeOf(r);
    var p = new Pol { hyd = 2, pop = 3 }; p.size = (uint)Marshal.SizeOf(p); CfRegisterSyncRoot(path, ref r, ref p, 0); }
  public static void Cloud(string path, bool empty) { IntPtr h; CfOpenFileWithOplock(path, 3, out h); try { CfConvertToPlaceholder(h, new byte[] { 1, 2, 3, 4 }, 4, empty ? 3u : 1u, IntPtr.Zero, IntPtr.Zero); } finally { CfCloseHandle(h); } }
}
'@
$list = New-Object Collections.ArrayList
function Put($path, $rel, $bytes) {
  [IO.Directory]::CreateDirectory('\\?\' + [IO.Path]::GetDirectoryName($path)) | Out-Null; [IO.File]::WriteAllBytes("\\?\$path", $bytes)
  if ($rel) { $h = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($bytes)).Replace('-', '').ToLower(); [void]$list.Add("$h`t$rel") } }
function T($s) { ,$utf.GetBytes($s) }
$o = "$U\OneDrive"; $rnd = New-Object byte[] 30MB; (New-Object Random 7).NextBytes($rnd); $mid = $rnd[0..299999]
Put "$o\Desktop\Báo cáo tháng 12 – Hải Phòng.txt" 't-desktop\Báo cáo tháng 12 – Hải Phòng.txt' (T 'xin chào')
Put "$o\Desktop\con\sâu\bảng giá.xlsx" 't-desktop\con\sâu\bảng giá.xlsx' $mid
Put "$o\Desktop\tren-may.bin" $null $mid
Put "$o\riêng.docx" 't-khac\OneDrive\riêng.docx' $mid
Put "$o\Ảnh\chua-tai.jpg" $null $mid
Put 'E:\TaiLieu\hợp đồng.txt' 't-documents\hợp đồng.txt' (T 'hop dong')
$long = (('thu muc rat dai ' * 3).Trim() + '\') * 5
Put "E:\TaiLieu\${long}duong dan dai.txt" "t-documents\${long}duong dan dai.txt" (T 'dai')
Put "$U\Documents\sót lại.txt" 't-khac\Documents\sót lại.txt' (T 'sot')
Put "$U\Downloads\lon.bin" 't-downloads\lon.bin' $rnd
Put "$U\Pictures\rỗng.txt" 't-pictures\rỗng.txt' (New-Object byte[] 0)
Put "$U\Pictures\riêng tư.txt" 't-pictures\riêng tư.txt' (T 'chi chu file doc duoc')
icacls "$U\Pictures\riêng tư.txt" /inheritance:r /grant "${env:USERNAME}:F" | Out-Null
Put "$U\Saved Games\save.dat" 't-khac\Saved Games\save.dat' (T 'man 9')
Put "$env:APPDATA\ZaloData\media\abc\anh.jpg" 'zalo\media\abc\anh.jpg' (T 'anh'); Put "$env:APPDATA\ZaloData\Cache\rac" $null (T 'rac')
$c = "$env:LOCALAPPDATA\Google\Chrome\User Data\Default"; Put "$c\Preferences" $null (T '{}'); Put "$c\Login Data" $null (T 'bi mat'); Put "$c\Bookmarks" 'chrome\Default\Bookmarks' (T '{"dau":"trang"}')
Put 'C:\KeToan\2026\dữ liệu.mdb' 'o-KeToan\2026\dữ liệu.mdb' $mid
Put 'C:\ghi chú gốc.txt' 'o-file-le\ghi chú gốc.txt' (T 'goc')
Put 'C:\Users\Public\Documents\chung.txt' 'o-Public\Documents\chung.txt' (T 'chung')
New-LocalUser 'Chị Lan' -NoPassword | Out-Null; $sid = (Get-LocalUser 'Chị Lan').SID.Value; $sb = New-Object Text.StringBuilder 260; [M]::CreateProfile($sid, 'Chị Lan', $sb, 260); $L = "$sb"
Put "$L\Desktop\của Lan.txt" 'tk-Chị Lan\Desktop\của Lan.txt' (T 'lan'); Put "$L\AppData\Roaming\ZaloData\a.db" 'tk-Chị Lan\Zalo\a.db' (T 'db'); Put "$L\Dự án\x.txt" 'tk-Chị Lan\Khac\Dự án\x.txt' (T 'x')
mkdir C:\To | Out-Null; fsutil file createnew C:\To\to.bin 4400000000 | Out-Null
$k = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders'
Set-ItemProperty $k Desktop '%USERPROFILE%\OneDrive\Desktop' -Type ExpandString; Set-ItemProperty $k Personal 'E:\TaiLieu' -Type ExpandString
[M]::Root($o)
foreach ($x in Get-ChildItem $o -Recurse -Directory) { [M]::Cloud($x.FullName, $false) }
foreach ($x in Get-ChildItem $o -Recurse -File) { [M]::Cloud($x.FullName, ($x.Name -in 'tren-may.bin', 'chua-tai.jpg')) }
[IO.File]::WriteAllLines("$d\goc.txt", $list, $utf)
if ('@KIND@' -eq 'cai-bl') {
  Enable-BitLocker C: -TpmProtector -UsedSpaceOnly -SkipHardwareTest | Out-Null; $v = Add-BitLockerKeyProtector C: -RecoveryPasswordProtector -WarningAction SilentlyContinue
  while ((Get-BitLockerVolume C:).VolumeStatus -ne 'FullyEncrypted') { Start-Sleep 2 }
  [IO.File]::WriteAllText("$d\ma.txt", ((Get-BitLockerVolume C:).KeyProtector | ? RecoveryPassword).RecoveryPassword); Write-Output "bl $((Get-BitLockerVolume C:).ProtectionStatus)" }
(Get-ChildItem $o -Recurse | % { "$($_.Attributes.value__) $($_.Length) $($_.FullName)" }) + (fsutil reparsepoint query "$o\riêng.docx" | Select -First 3) | Out-File "$d\onedrive.txt" -Encoding utf8
"""
CMD = r"""@echo off
if exist %1\CaiWin.tmp\test.done exit /b
echo x> %1\CaiWin.tmp\test.done
ping -n 15 127.0.0.1 >nul
>%1\CaiWin.tmp\chay.cmd echo powershell -NoProfile -ExecutionPolicy Bypass -File D:\CaiWin.tmp\sl.ps1 ^> D:\CaiWin.tmp\sl.txt 2^>^&1
>>%1\CaiWin.tmp\chay.cmd echo echo [caiwin] tao-xong^>^> D:\CaiWin.tmp\caiwin.log
>>%1\CaiWin.tmp\chay.cmd echo shutdown /s /t 5
schtasks /create /f /tn sc /sc once /st 00:00 /ru KyThuat /it /rl highest /tr "D:\CaiWin.tmp\chay.cmd"
schtasks /run /tn sc
"""
KIT = r"""@echo off
chcp 65001 >nul
cd /d %1\
if exist xong.txt wpeutil shutdown & exit
echo start> nhat-ky.txt
for %%d in (C D E F G H I J K L) do if exist %%d:\w10.esd set NG=%%d:\w10.esd
for %%d in (C D E F G H I J K L) do if exist %%d:\fat.txt set FAT=%%d:\
@BL@
for %%d in (C D E F G H I J K L) do if exist %%d:\KeToan set CU=%%d:\
echo nguon=%NG% fat=%FAT% cu=%CU%>> nhat-ky.txt
(echo list volume)> dp.txt
diskpart /s dp.txt > o.txt
caiwin-cli.exe backup > xem.txt 2>&1
call :go vao-o-cu --to %CU% --pick t-desktop
call :go fat32 --to %FAT% --pick o-To
call :go sai-ten --to %1\ --user KhongCo --pick t-desktop
call :go lan --to %FAT% --user "Chị Lan" --pick t-desktop
call :go tat-ca --to %1\ --pick @PICK@
@CAI@
echo xong> xong.txt
wpeutil shutdown
exit
:go
echo == %1>> thu.txt
echo %time%>> thu.txt
caiwin-cli.exe backup %2 %3 %4 %5 %6 %7 %8 %9 >> thu.txt 2>&1
>> thu.txt echo ma=%errorlevel%
exit /b
"""
CAI = r"""for /d %%b in (CaiWin-SaoLuu\*) do set BAN=%1\%%b
echo == cai>> thu.txt
caiwin-cli.exe install-disk --part "0|107374182400|QEMU NVMe Ctrl|DISK _00000001.|@OFF@|@SIZE@" --drivers all --unattend unattend.xml --iso %NG% --index 9 --pick duoi-file --restore %BAN% >> thu.txt 2>&1
>> thu.txt echo ma=%errorlevel%"""
BL = r"""for %%d in (C D E F G H I J K L) do if exist %%d:\CaiWin.tmp\ma.txt set /p MA=<%%d:\CaiWin.tmp\ma.txt
call :go con-khoa --to %1\ --pick t-desktop
echo == mo-sai>> thu.txt
caiwin-cli.exe unlock --drive C --key 000011-000022-000033-000044-000055-000066-000077-000088 >> thu.txt 2>&1
>> thu.txt echo ma=%errorlevel%
echo == mo-dung>> thu.txt
caiwin-cli.exe unlock --drive C --key %MA% >> thu.txt 2>&1
>> thu.txt echo ma=%errorlevel%"""
RUT = r"""for %%d in (C D E F G H I J K L) do if exist %%d:\luu.txt set LUU=%%d:\
call :go rut --to %LUU% --pick @PICK@
ping -n 25 127.0.0.1 >nul
set LUU=
for %%d in (C D E F G H I J K L) do if exist %%d:\luu.txt set LUU=%%d:\
echo cam-lai=%LUU%>> nhat-ky.txt
dir /s /b %LUU%CaiWin-SaoLuu >> nhat-ky.txt 2>&1
set BAN=%LUU%CaiWin-SaoLuu\khong-co
for /d %%b in (%LUU%CaiWin-SaoLuu\*) do set BAN=%%b
echo == cai>> thu.txt
caiwin-cli.exe install-disk --part "0|107374182400|QEMU NVMe Ctrl|DISK _00000001.|@OFF@|@SIZE@" --drivers all --unattend unattend.xml --iso %NG% --index 9 --pick duoi-file --restore %BAN% >> thu.txt 2>&1
>> thu.txt echo ma=%errorlevel%"""
name = f"sao-luu-pe-{kind}"; kit = f"{ROOT}/vm/{name}-kit.qcow2"
os.makedirs(f"{ROOT}/vm", exist_ok=True)
if os.path.exists(kit): os.unlink(kit)
subprocess.run(f"truncate -s 15G {kit}.raw && sgdisk -n 1:{KIT_OFF // 512}:{(KIT_OFF + KIT_SIZE) // 512 - 1} -t 1:0700 -n 2:{FAT_OFF // 512}:{(FAT_OFF + FAT_SIZE) // 512 - 1} -t 2:0700 {kit}.raw >/dev/null && qemu-img convert -O qcow2 {kit}.raw {kit} && rm {kit}.raw", shell=True, check=True)
usb = lambda n, f, fmt, opt="": ["-drive", f"file={f},format={fmt},if=none,id={n}{opt}", "-device", f"usb-storage,drive={n},id=ud{n},serial={n.upper()}"]
vm = VM(name, base=BASE, extra=["-device", "qemu-xhci", *usb("kit", kit, "qcow2"), *usb("nguon", f"{ROOT}/tmpb/nguon.raw", "raw", ",snapshot=on"), *(usb("luu", f"{ROOT}/vm/{name}-luu.raw", "raw", ",throttling.bps-write=2000000") if kind == "rut" else [])])
subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", f"{ROOT}/pe/boot-trong.img", "-F", "raw", vm.d + "/boot.qcow2"], check=True)
def qmp(cmd, **arg):
    s = socket.socket(socket.AF_UNIX); s.settimeout(8); s.connect(vm.d + "/qmp.sock"); f = s.makefile("rw"); f.readline()
    for c in ({"execute": "qmp_capabilities"}, {"execute": cmd, "arguments": arg}):
        f.write(json.dumps(c) + "\n"); f.flush()
        while "return" not in (r := json.loads(f.readline())) and "error" not in r: pass
    s.close(); return r.get("return", r)
def pull():
    """Rút ổ lưu sau khi đã ghi ~12 MB, 15 giây sau cắm lại."""
    wrote = lambda: next((b["stats"]["wr_bytes"] for b in qmp("query-blockstats") if b.get("device") == "luu"), 0)
    first, end = wrote(), time.time() + 300
    while time.time() < end and wrote() - first < 12 << 20: time.sleep(.3)
    n = wrote() - first; vm.say("rut o luu sau", n >> 20, "MB", qmp("device_del", id="udluu")); time.sleep(15)
    vm.say("cam lai", qmp("blockdev-add", **{"driver": "raw", "node-name": "luu2", "file": {"driver": "file", "filename": f"{ROOT}/vm/{name}-luu.raw"}}), qmp("device_add", driver="usb-storage", drive="luu2", id="udluu2", serial="LUU"))
    return n >= 12 << 20
def on_kit(off, size, mode, *cmd):
    keep, vm.disk = vm.disk, kit
    try: return vm.on_part(off, size, mode, *cmd)
    finally: vm.disk = keep
put = lambda f, to: on_kit(KIT_OFF, KIT_SIZE, "rw", "ntfscp", "-f", "@", f, to)
cat = lambda f: on_kit(KIT_OFF, KIT_SIZE, "ro", "ntfscat", "-f", "@", f).replace("\r", "")
# SHA-256 mọi file dưới một thư mục của phân vùng NTFS, dạng {đường dẫn: mã}.
SUM = 'm=$(mktemp -d); ntfs-3g -o ro "$0" "$m" && (cd "$m/$1" && find . -type f -print0 | xargs -0 -r sha256sum -z | tr "\\0" "\\n"); umount "$m"; rmdir "$m"'
def sums(text): return {l[66:].removeprefix("./").replace("/", "\\"): l[:64] for l in text.splitlines() if len(l) > 66}
def put_stage(name, body):
    p = f"{vm.d}/{name}"; open(p, "w", newline="", encoding="utf-8").write(body.replace("\n", "\r\n")); vm.on_part(STAGE_OFF, STAGE_SIZE, "rw", "ntfscp", "-f", "@", p, "CaiWin.tmp/" + name)
if kind == "rut":
    luu = f"{ROOT}/vm/{name}-luu.raw"; open(vm.d + "/luu.txt", "w").write("luu")
    subprocess.run(f'rm -f {luu}; truncate -s 3G {luu} && sgdisk -n 1:2048:0 -t 1:0700 {luu} >/dev/null && truncate -s 3000M {luu}.p && mkfs.ntfs -Q -F -L LUU {luu}.p >/dev/null && ntfscp -f {luu}.p {vm.d}/luu.txt luu.txt && dd if={luu}.p of={luu} bs=1M seek=1 conv=notrunc,sparse status=none && rm {luu}.p', shell=True, check=True)
try:
    on_kit(KIT_OFF, KIT_SIZE, "rw", "mkfs.ntfs", "-Q", "-F", "-L", "KIT", "@"); on_kit(FAT_OFF, FAT_SIZE, "rw", "mkfs.vfat", "-F", "32", "@")
    open(vm.d + "/fat.txt", "w").write("fat"); on_kit(FAT_OFF, FAT_SIZE, "rw", "bash", "-c", 'm=$(mktemp -d); mount -o loop "$0" $m && cp "$1" $m/; umount $m; rmdir $m', "@", vm.d + "/fat.txt")
    old = vm.parts(); win = max((p for p in old if p[0] < STAGE_OFF), key=lambda p: p[1])
    pick = "t-desktop,t-documents,t-downloads,t-pictures,t-khac,zalo,chrome,tk-Chị Lan,o-KeToan,o-file-le,o-Public"
    body = KIT.replace("@CAI@", {"chep": "", "hong-reg": "", "rut": RUT}.get(kind, CAI)).replace("@OFF@", str(win[0])).replace("@SIZE@", str(win[1])).replace("@PICK@", f'"{pick}"')
    body = body.replace("@BL@", BL if kind == "cai-bl" else "")
    open(vm.d + "/kit.cmd", "w", newline="\r\n", encoding="utf-8").write(body); put(vm.d + "/kit.cmd", "kit.cmd"); put(f"{ROOT}/unattend-khac.xml", "unattend.xml")
    for f in ("caiwin.exe", "caiwin-cli.exe", "pe-agent.exe", "libwim-15.dll"): put(f"{dist}/{f}", f)
    put_stage("test.cmd", CMD); put_stage("sl.ps1", "\ufeff" + PS.replace("@KIND@", kind))
    vm.start(pe=False); checks["tao du lieu"] = vm.wait(600, until="tao-xong"); vm.wait(120); vm.power_cut()
    print(vm.read("CaiWin.tmp/sl.txt"), vm.read("CaiWin.tmp/onedrive.txt"))
    want = {l.split("\t")[1]: l.split("\t")[0] for l in vm.read("CaiWin.tmp/goc.txt").replace("\r", "").splitlines()}; checks["du file mau"] = len(want) == 18
    if os.environ.get("CHI_TAO"): raise SystemExit(0)  # chỉ tạo đĩa mẫu để thử tay
    if kind == "hong":
        esp = min(old); print(vm.on_part(esp[0], esp[1], "rw", "mkfs.vfat", "-F", "32", "@"))
        print(vm.on_part(win[0], win[1], "rw", "bash", "-c", 'm=$(mktemp -d); ntfs-3g "$0" $m && for f in ntoskrnl.exe winload.efi config/SOFTWARE; do head -c 65536 /dev/zero > $m/Windows/System32/$f; done; ls -l $m/Windows/System32/ntoskrnl.exe; umount $m; rmdir $m', "@"))
        vm.start(pe=False); time.sleep(40); vm.shot("windows-cu-hong"); vm.power_cut(); checks["Windows cu khong len"] = "tao-xong" in vm.log() and vm.log().count("tao-xong") == 1
    if kind == "hong-reg":
        print(vm.on_part(win[0], win[1], "rw", "bash", "-c", 'm=$(mktemp -d); ntfs-3g "$0" $m && for f in Windows/System32/config/SYSTEM Users/KyThuat/NTUSER.DAT; do head -c 65536 /dev/zero | dd of=$m/$f conv=notrunc status=none; done; ls -l $m/Users/KyThuat/NTUSER.DAT; umount $m; rmdir $m', "@"))
    for _ in range(4):
        vm._launch(pe=True); end = time.time() + 90
        while time.time() < end and "start" not in cat("nhat-ky.txt"): time.sleep(4)
        if "start" in cat("nhat-ky.txt"): break
        vm.shot("khong-vao-pe"); vm.power_cut()
    if kind == "rut": checks["rut giua chung"] = pull()
    checks["WinPE chay xong"] = vm.wait(2400, shots="pe"); vm.power_cut()
    log = cat("thu.txt"); print(cat("nhat-ky.txt"), cat("o.txt"), "--- xem", cat("xem.txt"), "--- thu", log, sep="\n")
    part = {k: v for k, v in re.findall(r"== (\S+)\n(.*?)(?=\n== |\Z)", log, re.S)}
    checks["khong luu vao o cu"] = "ma=1" in part.get("vao-o-cu", "") and "ổ chứa Windows cũ" in part.get("vao-o-cu", "")
    checks["FAT32 bao truoc"] = "ma=1" in part.get("fat32", "") and "FAT32" in part.get("fat32", "")
    checks["sai tai khoan"] = "ma=1" in part.get("sai-ten", ""); checks["chon tai khoan khac"] = "ma=0" in part.get("lan", "")
    if kind == "cai-bl":
        checks["C: da khoa"] = "bl On" in vm.read("CaiWin.tmp/sl.txt"); checks["con khoa thi bao"] = "ma=1" in part.get("con-khoa", "") and "BitLocker" in part.get("con-khoa", "")
        checks["ma sai khong mo"] = "ma=1" in part.get("mo-sai", ""); checks["ma dung mo duoc"] = "ma=0" in part.get("mo-dung", "")
    if kind == "rut":
        checks["rut o thi bao loi"] = "ma=1" in part.get("rut", "") and "bị rút hoặc mất kết nối" in part.get("rut", "")
        checks["ban do dang khong dung de cai duoc"] = "ma=1" in part.get("cai", "") and "XONG" not in part.get("cai", "") and re.search(r"cam-lai=\w:", cat("nhat-ky.txt")) is not None
    checks["sao luu"] = "SAO LUU XONG" in part.get("tat-ca", "") and ("thiếu 0," in part.get("tat-ca", "")) == (kind != "hong-reg") and "trên đám mây 2" in part.get("tat-ca", "")
    if kind == "hong-reg":  # không biết Desktop, Documents đã chuyển đi: lấy theo chỗ mặc định và phải báo
        checks["bao registry hong"] = "NTUSER.DAT) bị hỏng" in part.get("tat-ca", "")
        move = lambda k: k.replace("t-desktop\\", "t-khac\\OneDrive\\Desktop\\").replace("t-khac\\Documents\\", "t-documents\\")
        want = {move(k): h for k, h in want.items() if not k.startswith("t-documents")}
    folder = re.search(r"SAO LUU XONG: .*?(CaiWin-SaoLuu\\\S+)", part.get("tat-ca", "")); folder = folder[1].replace("\\", "/") if folder else "khong-co"
    got = sums(on_kit(KIT_OFF, KIT_SIZE, "ro", "bash", "-c", SUM, "@", folder))
    bad = [k for k, h in want.items() if got.get(k) != h]; extra = [k for k in got if k not in want and k not in ("manifest.json", "danh-sach.txt", "chrome-ho-so.json")]
    print("thieu hoac sai:", bad, "\nthua:", extra); checks["tung file giong goc"] = not bad and len(want) > 0; checks["khong co file thua"] = not extra
    checks["Windows cu khong bi sua"] = old == vm.parts() and vm.decoy_ok()
    if kind in ("cai", "cai-bl", "hong"):
        checks["cai"] = "ma=0" in part.get("cai", "") and "XONG" in part.get("cai", "")
        if not checks["cai"]: raise SystemExit(1)
        vm.start(pe=False); wlog = lambda: vm.on_part(win[0], win[1], "ro", "ntfscat", "-f", "@", "ProgramData/CaiWin/caiwin.log"); end = time.time() + 1200
        while time.time() < end and "sau-cai xong" not in (t := wlog()): time.sleep(5); vm.shot("windows")
        print(t); checks["sau cai khong loi"] = "sau-cai xong loi=0" in t; time.sleep(5); vm.shutdown()
        new = sums(vm.on_part(win[0], win[1], "ro", "bash", "-c", SUM, "@", "Users/KyThuat"))
        to = {"t-desktop": "Desktop", "t-documents": "Documents", "t-downloads": "Downloads", "t-pictures": "Pictures", "zalo": r"AppData\Roaming\ZaloData", "chrome": r"AppData\Local\Google\Chrome\User Data"}
        miss = [k for k, h in want.items() if (k0 := k.split("\\")[0]) in to and new.get(to[k0] + k[len(k0):]) != h]
        print("chua ve dung cho:", miss); checks["du lieu ve Windows moi"] = not miss
finally: vm.close()
ok = all(checks.values()); vm.say("DAT" if ok else "HONG", checks); sys.exit(not ok)
