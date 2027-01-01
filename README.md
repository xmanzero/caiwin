# caiwin.net

Trang web: **[caiwin.net](https://caiwin.net)**

Cài lại Windows ngay từ Windows đang chạy, không cần USB. Chọn bộ cài, chọn ổ, bấm một nút: máy tự khởi động lại, cài Windows, nạp driver, khôi phục dữ liệu và cài phần mềm.

*caiwin.net reinstalls Windows from inside the running Windows, without a USB stick. It also backs up user data, reloads drivers and installs apps. The interface and docs are in Vietnamese.*

> [!WARNING]
> **caiwin.net xoá sạch ổ được chọn để cài Windows**, gồm Desktop, Documents, Downloads và mọi phần mềm trên ổ đó. Hãy sao lưu sang ổ khác hoặc USB trước khi dùng. Phần mềm còn mới, chưa thử trên nhiều loại máy. Bạn tự chịu trách nhiệm với dữ liệu của mình.

![Tab Cài Windows](docs/anh/cai-windows.png)

## Chức năng

**Cài Windows**
- Dùng file `.iso`, `.esd` có sẵn, hoặc tải thẳng từ máy chủ Microsoft: Windows 11 26H2, 25H2, 24H2, 23H2 và Windows 10 22H2. File tải về được kiểm SHA-256.
- Nạp lại driver của máy cũ vào Windows mới, hoặc chỉ driver ổ cứng.
- Máy chỉ có ổ C: vẫn cài được: caiwin.net tạm lấy một phần ổ C: để chứa file cài, xong thì trả lại.
- Tạo sẵn tài khoản, bỏ qua các bước hỏi lần đầu, giữ nguyên ký tự các ổ khác.
- Có BitLocker thì tạm ngưng ở ổ cài, và bắt lưu mã khôi phục hoặc tắt BitLocker ở các ổ dữ liệu trước khi xoá Windows cũ.
- Mất điện giữa chừng thì tự làm tiếp khi có điện lại (xem phần giới hạn bên dưới).

**Cài lên ổ khác**
- Cài Windows lên một ổ cứng thứ hai mà không ảnh hưởng máy đang chạy, rồi tháo ra lắp sang máy khác. Xoá **cả ổ** được chọn.
- Khoá sẵn ổ đang chạy Windows, ổ chứa caiwin.net, ổ chứa bộ cài, USB nhỏ và thẻ nhớ.
- Dùng cho máy nhận ổ kiểu UEFI hoặc BIOS đời cũ. Không mang driver của máy này sang; thêm được driver từ thư mục.

![Cài lên ổ khác](docs/anh/cai-len-o-khac.png)

**Sao lưu, khôi phục**
- Desktop, Documents, Downloads, Pictures, Videos, Music, dữ liệu Zalo PC, dấu trang và lịch sử Chrome, driver, Wi-Fi.
- Đọc lại và đối chiếu từng file sau khi sao lưu. Có thể tự khôi phục vào Windows mới.
- Không lấy được mật khẩu lưu trong Chrome. Zalo phải đăng nhập lại đúng tài khoản cũ.

**Sau khi cài**
- Cài phần mềm thông dụng và Office, chọn được từng ứng dụng Office. File tải từ trang chính hãng và giữ lại trong `kho` để dùng lần sau.
- Tuỳ chỉnh Windows, gỡ ứng dụng rác.

![Tab Sau khi cài](docs/anh/sau-khi-cai.png)

**Tự cập nhật** (từ bản 0.4.0)
- Mở lên mà có bản mới thì hỏi: cập nhật, để sau, hoặc bỏ qua bản đó. Đồng ý thì tự tải, thay file rồi mở lại. `kho` và `danh-muc.json` giữ nguyên.
- Chỉ nhận bản có chữ ký của caiwin.net. Khi hỏi bản mới, phần mềm chỉ tải một file từ GitHub, không gửi thông tin máy. Không có mạng thì bỏ qua.
- Đang dùng bản 0.3.0 trở về trước thì phải tải tay một lần.

caiwin.net **không** kích hoạt hay bẻ khoá Windows và Office. Bạn cần có bản quyền.

## Yêu cầu

- Windows 10 hoặc 11, 64-bit, quyền quản trị.
- Một ổ hoặc phân vùng khác C: còn trống khoảng 8 đến 15 GB. Không có thì dùng mục "Tạo ổ cài đặt".
- Cắm sạc nếu là laptop.

## Cách dùng

1. Tải file `.zip` ở mục [Releases](https://github.com/xmanzero/caiwin/releases/latest), giải nén vào ổ **không** bị xoá, ví dụ `D:\caiwin`. Bốn file `caiwin.exe`, `caiwin-cli.exe`, `pe-agent.exe`, `libwim-15.dll` phải nằm cạnh nhau và cùng một bản build.
2. Mở `caiwin.exe`. File chưa ký số nên Windows có thể cảnh báo.
3. Tab **Sao lưu, khôi phục**: chọn dữ liệu cần giữ và nơi lưu.
4. Tab **Sau khi cài**: chọn phần mềm và tuỳ chỉnh.
5. Tab **Cài Windows**: chọn bộ cài, ổ cài, nơi chứa file cài, rồi bấm **Cài Windows**.
   Muốn cài cho máy khác thì chọn **Cài lên ổ khác** ở đầu tab, chọn ổ cứng nhận Windows. Cài xong tắt máy, tháo ổ, lắp sang máy kia.
6. Đọc kỹ hộp xác nhận. Trước khi khởi động lại vẫn huỷ được.

Có thể làm bằng dòng lệnh, chạy trong cửa sổ có quyền quản trị:

```bat
caiwin-cli windows --id w11-26h2
caiwin-cli info --iso D:\win.iso
caiwin-cli plan --target C --stage D --iso D:\win.iso --index 6
```

`info` in số thứ tự các bản Windows để điền vào `--index`. `plan` chỉ kiểm tra và in ra việc sẽ làm. Đổi `plan` thành `prepare` là hẹn cài thật ở lần khởi động lại kế tiếp; huỷ bằng `caiwin-cli cancel --stage D`. Lệnh `prepare` không tự tạo tài khoản, muốn vậy phải thêm `--unattend`. Các lệnh khác ghi ở đầu file [main.rs](crates/cli/src/main.rs).

### Máy không vào được Windows, hoặc muốn cài từ WinPE

Chép cả thư mục caiwin.net (kèm `kho` nếu có) vào USB hoặc ổ cứng di động. Khởi động máy vào một bộ WinPE có Desktop, rồi mở `caiwin.exe`. caiwin.net tự nhận ra WinPE và cài thẳng, không cần chỗ trống trên ổ cũ.

![Cài trong WinPE](docs/anh/cai-trong-winpe.png)

- **Cài vào một phân vùng:** chỉ xoá phân vùng được chọn, giữ nguyên các ổ còn lại. Ổ cứng mới, chưa chia phân vùng cũng chọn được.
- **Cài lên cả ổ:** xoá và chia lại toàn bộ ổ cứng. Bộ cài Windows, caiwin.net và bản sao lưu phải nằm ở USB hoặc ổ khác.

Đừng rút ổ chứa bộ cài và đừng tắt máy khi đang cài. Nếu lỡ mất điện thì Windows cũ đã mất, vào lại WinPE và cài lại.

**Sao lưu trong WinPE:** caiwin.net đọc thẳng dữ liệu của Windows cũ, kể cả khi Windows đó không khởi động được nữa.

![Sao lưu trong WinPE](docs/anh/sao-luu-trong-winpe.png)

- Chọn nơi cài đang có Windows cũ thì mục "Sao lưu trước khi xoá, cài xong tự khôi phục" tự bật, chỉ cần chọn nơi lưu. Cài lên ổ trắng thì mục này tắt, Windows cũ ở ổ kia giữ nguyên. Hoặc mở tab Sao lưu, bấm "Sao lưu ngay" để chỉ cứu dữ liệu, không cài gì.
- Dữ liệu của tài khoản chính tự về Windows mới: Desktop, Documents, Downloads, ảnh, nhạc, video, Zalo, dấu trang và lịch sử Chrome.
- Tài khoản khác, thư mục lạ ở gốc ổ như `C:\KeToan`, OneDrive và thư mục tự tạo của tài khoản chỉ nằm trong bản sao lưu, cần thì tự chép.
- Không lấy được: mật khẩu Wi-Fi, mật khẩu Chrome, file OneDrive chưa tải về máy. Dữ liệu phần mềm nằm chỗ khác, như SQL Server hoặc email Outlook, cũng không được lấy.
- Ổ đang khoá BitLocker thì phải nhập mã khôi phục 48 số của khách.
- Cài lên cả ổ thì dữ liệu ở D:, E: trên ổ đó cũng mất và không được sao lưu, trừ thư mục của tài khoản nằm ở đó.
- Để ổ chứa bản sao lưu cắm vào máy tới khi Windows mới khôi phục xong.

## Tự thêm phần mềm, bộ cài

Danh sách nằm ở [configs/danh-muc.json](configs/danh-muc.json). Chép file này ra cạnh `caiwin.exe` rồi sửa, không cần build lại.

## Build

Cần Rust bản mới và Visual Studio Build Tools (C++), trên Windows x64.

```bat
cargo test --release --workspace
cargo build --release
mkdir dist
copy target\release\caiwin.exe dist
copy target\release\caiwin-cli.exe dist
copy target\release\pe-agent.exe dist
copy third_party\wimlib\libwim-15.dll dist
```

Các bản đã phát hành và thay đổi: [CHANGELOG.md](CHANGELOG.md). Cách phát hành bản mới: đầu file [tools/release.py](tools/release.py).

## Đã thử tới đâu

- **Máy thật:** một máy Intel Gen 12, UEFI, Secure Boot, cài từ Windows 10 lên 11 và cài lại Windows 11.
- **Cài lên ổ khác:** trên máy ảo, Windows 11 cho máy UEFI và Windows 10 cho máy BIOS đời cũ. Trên máy thật đã cài một lần lên ổ SSD thứ hai rồi mang sang máy khác, Windows chạy bình thường. Chưa thử ổ cắm qua hộp USB.
- **Cài trong WinPE:** thử trên máy ảo bằng Hiren's BootCD PE, Anhdv Boot 23.4 và WinPE gốc của Microsoft, máy UEFI và BIOS đời cũ, cả khi ổ C: cũ đang khoá BitLocker. Bản 0.3.0 và 0.4.0 đã được chạy thử trên máy thật Intel Gen 12 và không gặp lỗi, bản 0.4.0 chạy bằng Anhdv Boot.
- **Sao lưu trong WinPE:** mới thử trên máy ảo, so từng file với bản gốc: có OneDrive, Documents nằm ở ổ khác, hai tài khoản, ổ khoá BitLocker, Windows cũ không khởi động được, registry hỏng, ổ lưu bị rút giữa chừng. Chưa thử với ổ cứng thật đang hỏng.
- **Máy ảo:** UEFI và BIOS cũ, cả năm bộ cài ở trên, BitLocker với TPM ảo, rút điện ở nhiều bước.
- **Chưa thử:** máy BIOS thật, laptop bật VMD, Windows Home tự mã hoá, chạy và sao lưu qua USB, khôi phục driver và Wi-Fi từ bản sao lưu.

**Giới hạn đã biết:** trên máy BIOS cũ có file khởi động nằm chung ổ C:, mất điện đúng vài giây ngay sau khi định dạng thì máy không tự khởi động được, phải cứu bằng USB.

Thiết kế và lý do từng quyết định: [docs/THIET-KE.md](docs/THIET-KE.md).

## Giấy phép

Mã nguồn caiwin.net dùng giấy phép [MIT](LICENSE): dùng, sửa, phân phối và bán tự do, chỉ cần giữ lại dòng bản quyền.

Thành phần của bên khác giữ giấy phép riêng:
- [wimlib](https://wimlib.net) (`libwim-15.dll`): LGPL, xem [third_party/wimlib](third_party/wimlib).
- [Slint](https://slint.dev): dùng theo giấy phép miễn phí bản quyền (Royalty-free) của Slint. Nếu phân phối lại chương trình, bạn cũng phải tuân theo giấy phép này hoặc GPLv3.

Windows, Office và các phần mềm trong danh mục thuộc về hãng của chúng, không nằm trong repo này. caiwin.net không liên quan tới Microsoft.

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-light.svg)](https://slint.dev)
