#!/usr/bin/env python3
"""Phát hành một phiên bản lên GitHub.
1. Sửa version trong Cargo.toml, thêm mục cùng số vào CHANGELOG.md, commit và push.
2. python tools/release.py            kiểm tra, build sạch từ mã đã commit, đóng gói vào target/release-zip
   python tools/release.py --publish  như trên, rồi gắn thẻ v<phiên bản> và đăng lên Releases
Tin cập nhật tự động (cap-nhat.json) ký bằng khoá ở ~/.caiwin/khoa-cap-nhat.pem. Khoá không được vào repo;
mất khoá thì các máy đang dùng không tự cập nhật được nữa."""
import glob, hashlib, json, os, re, shutil, subprocess, sys, tempfile, zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "xmanzero/caiwin"
TARGET = "x86_64-pc-windows-msvc"
sys.stdout.reconfigure(encoding="utf-8")

def run(*a, cwd=ROOT, env=None): return subprocess.run(a, cwd=cwd, env=env, check=True, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout
def stop(why): sys.exit(f"DUNG: {why}")

def notes(version):
    m = re.search(rf"^## {re.escape(version)}\s*\n(.*?)(?=^## |\Z)", (ROOT / "CHANGELOG.md").read_text(encoding="utf-8"), re.S | re.M)
    return m.group(1).strip() if m and m.group(1).strip() else stop(f"CHANGELOG.md chưa có mục {version}")

KEY = Path.home() / ".caiwin/khoa-cap-nhat.pem"

def update_info(version, zipped, sha, body):
    """Ghi cap-nhat.json cạnh file zip. crates/core/src/update.rs kiểm đúng cách ký này."""
    from cryptography.hazmat.primitives import serialization as s
    if not KEY.exists(): stop(f"không thấy khoá ký {KEY}")
    key = s.load_pem_private_key(KEY.read_bytes(), None)
    public = key.public_key().public_bytes(s.Encoding.Raw, s.PublicFormat.Raw).hex()
    if f'const KEY: &str = "{public}"' not in (ROOT / "crates/cli/src/update.rs").read_text(encoding="utf-8"): stop("khoá ký không khớp khoá công khai trong update.rs")
    lines = [re.sub(r"\*\*|`", "", l).replace("- ", "• ", 1) for l in body.splitlines() if l.startswith("- ")]
    short = "\n".join(l if len(l) <= 160 else l[:157].rsplit(" ", 1)[0] + "…" for l in lines[:5])
    data = json.dumps({"version": version, "zip": zipped.name, "sha256": sha, "bytes": zipped.stat().st_size, "notes": short}, ensure_ascii=False)
    out = zipped.with_name("cap-nhat.json")
    out.write_text(json.dumps({"data": data, "sig": key.sign(b"caiwin-update-v1\n" + data.encode()).hex()}), encoding="utf-8")
    return out

def licenses(src, to):
    used = {tuple(l.split()[:2]) for l in run("cargo", "tree", "-e", "normal", "--target", TARGET, "--prefix", "none", "--workspace", cwd=src).splitlines() if l.strip()}
    with open(to, "w", encoding="utf-8-sig") as o:
        for p in sorted(json.loads(run("cargo", "metadata", "--format-version", "1", "--locked", cwd=src))["packages"], key=lambda p: p["name"]):
            if (p["name"], "v" + p["version"]) not in used or not p["source"]: continue
            d = Path(p["manifest_path"]).parent
            o.write(f"\n{'=' * 70}\n{p['name']} {p['version']}  {p['license']}\n{p['repository'] or ''}\n{', '.join(p['authors'])}\n")
            for f in [f for f in d.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"))] + list(d.glob("LICENSES/*")): o.write("\n" + f.read_text(encoding="utf-8", errors="replace") + "\n")

def main():
    publish = "--publish" in sys.argv
    version = re.search(r'^version = "(\d+\.\d+\.\d+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M).group(1); tag = "v" + version
    body = notes(version)
    if run("git", "status", "--porcelain").strip(): stop("còn thay đổi chưa commit")
    run("git", "fetch", "-q", "--tags")
    head = run("git", "rev-parse", "HEAD").strip()
    if head != run("git", "rev-parse", "origin/main").strip(): stop("chưa push lên origin/main")
    if run("git", "tag", "-l", tag).strip(): stop(f"{tag} đã phát hành, hãy tăng version trong Cargo.toml")
    print(f"== {tag} tu {head[:7]}"); subprocess.run(["cargo", "test", "--release", "--workspace", "-q"], cwd=ROOT, check=True)

    # Bản clone sạch: file chạy đúng bằng mã nguồn của thẻ. Thư mục giữ lại để lần sau build nhanh hơn.
    src = Path(tempfile.gettempdir()) / "caiwin-release"
    if not (src / ".git").exists(): run("git", "clone", "-q", str(ROOT), str(src))
    run("git", "fetch", "-q", "origin", cwd=src); run("git", "checkout", "-qf", head, cwd=src); run("git", "clean", "-qfd", cwd=src)
    # Biến này thay cho .cargo/config.toml nên phải ghi lại crt-static. Đường dẫn máy build không lọt vào file chạy.
    flags = ["-Ctarget-feature=+crt-static", f"--remap-path-prefix={src}=caiwin", f"--remap-path-prefix={Path.home()}=~"]
    subprocess.run(["cargo", "build", "--release", "--locked", "-q"], cwd=src, env={**os.environ, "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags)}, check=True, stderr=subprocess.DEVNULL)

    out = ROOT / "target/release-zip" / f"caiwin-{tag}"; shutil.rmtree(out, ignore_errors=True); (out / "giay-phep").mkdir(parents=True)
    exes = ("caiwin.exe", "caiwin-cli.exe", "pe-agent.exe"); builds = set()
    for f in exes:
        data = (src / "target/release" / f).read_bytes(); (out / f).write_bytes(data)
        builds |= set(re.findall(rb"CaiWinBuild:[0-9a-f]+", data))
        if Path.home().name.lower().encode() + b"\\.cargo" in data.lower() or b"vcruntime140.dll" in data.lower(): stop(f"{f} build sai cờ")
        if version.encode("utf-16-le") not in data: stop(f"{f} thiếu thông tin phiên bản")
    if len(builds) != 1: stop(f"các file khác bản: {builds}")
    if f"caiwin.net {version} " not in run(str(out / "caiwin-cli.exe"), "version"): stop("caiwin-cli báo sai phiên bản")
    for f in (src / "third_party/wimlib").iterdir(): shutil.copy(f, out if f.suffix == ".dll" else out / "giay-phep" / f"wimlib-{f.name}")
    shutil.copy(src / "LICENSE", out / "giay-phep/caiwin-MIT.txt"); licenses(src, out / "giay-phep/thu-vien-rust.txt")
    (out / "DOC-TRUOC.txt").write_text(f"""caiwin.net {version}

CẢNH BÁO: phần mềm này xoá sạch ổ được chọn để cài Windows.
Hãy sao lưu dữ liệu sang ổ khác hoặc USB trước.

1. Để cả thư mục này ở ổ KHÔNG bị xoá, ví dụ D:\\caiwin. Các file .exe và .dll phải nằm cạnh nhau.
2. Mở caiwin.exe.

Hướng dẫn đầy đủ: https://github.com/{REPO}
Trang web: https://caiwin.net

Không kích hoạt hay bẻ khoá Windows, Office. Giấy phép: thư mục giay-phep.
""", encoding="utf-8-sig", newline="\r\n")
    scan = sorted(glob.glob(r"C:\ProgramData\Microsoft\Windows Defender\Platform\*\MpCmdRun.exe")) or [r"C:\Program Files\Windows Defender\MpCmdRun.exe"]
    r = subprocess.run([scan[-1], "-Scan", "-ScanType", "3", "-File", str(out), "-DisableRemediation"], capture_output=True, text=True)
    if r.returncode: stop("Windows Defender: " + r.stdout[-300:])
    zipped = out.with_name(f"caiwin-{tag}-x64.zip")
    with zipfile.ZipFile(zipped, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for f in sorted(out.rglob("*")): z.write(f, Path("caiwin") / f.relative_to(out))  # tên chung: tự cập nhật xong thư mục vẫn đúng tên
    sha = hashlib.sha256(zipped.read_bytes()).hexdigest(); print(f"{zipped}  {zipped.stat().st_size >> 20} MB\nSHA-256 {sha}  {builds.pop().decode()}")
    info = update_info(version, zipped, sha, body)
    if not publish: return print("Chua dang. Them --publish de dang len GitHub.")

    text = out.with_name("ghi-chu.md")
    text.write_text(f"""> [!WARNING]
> Phần mềm **xoá sạch ổ được chọn để cài Windows**. Hãy sao lưu trước. Xem [những gì đã thử và chưa thử](https://github.com/{REPO}#đã-thử-tới-đâu).

{body}

**Cách dùng:** tải `{zipped.name}`, giải nén vào ổ không bị xoá, mở `caiwin.exe`. File chưa ký số nên Windows có thể cảnh báo.

SHA-256: `{sha}`

[Made with Slint](https://slint.dev)
""", encoding="utf-8")
    run("git", "tag", "-a", tag, "-m", f"caiwin.net {version}", head); run("git", "push", "-q", "origin", tag)
    print(run("gh", "release", "create", tag, str(zipped), str(info), "--repo", REPO, "--verify-tag", "--title", f"caiwin.net {version}", "--notes-file", str(text)).strip())

main()
