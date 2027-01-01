# Thiết kế tool cài Windows tự động (bản nháp 2, 30/12/2026)

Trạng thái: **chờ chốt các quyết định ở mục 10**. Giai đoạn 0 và lõi giai đoạn 1 đã xong, kết quả ở mục 13 và 14. Bản 2 đã gộp các ý từ `design_spec.md`; khác biệt ghi ở mục 11.
Dấu 🧪 = giả định phải thử trước khi dựa vào.

## 1. Mục tiêu

- Cài lại Windows 10/11 x64 từ ngay trong Windows đang chạy, không cần USB.
- Người dùng chọn một lần rồi bấm cài. Máy tự chạy tới Desktop, có driver, phần mềm, tuỳ chỉnh và dữ liệu cũ.
- Người dùng chính: kỹ thuật viên cửa hàng máy tính.

Chưa làm: ARM64, Windows 7/8, Windows 32-bit, công cụ crack bản quyền.

## 2. Luồng cài đặt

Windows không thể tự format ổ nó đang chạy, nên phải khởi động lại vào một WinPE nằm trong RAM.

| Bước | Chạy ở đâu | Việc |
|---|---|---|
| A. Kiểm tra | Windows cũ | Quyền admin, UEFI/BIOS, BitLocker, pin/nguồn, dung lượng, VMD, file cài hợp lệ |
| B. Chuẩn bị | Windows cũ | Tạo vùng tạm, chép file cài, tải phần mềm, xuất driver, sao lưu dữ liệu, tạo WinPE |
| C. Hẹn khởi động | Windows cũ | Thêm mục boot WinPE dùng **một lần**, khởi động lại |
| D. Cài | WinPE | Nạp driver ổ đĩa, tìm đúng phân vùng, kiểm tra lại, format, bung image, nạp driver, tạo boot |
| E. Hoàn thiện | Windows mới | Cài phần mềm/Office, áp tuỳ chỉnh, khôi phục dữ liệu, dọn vùng tạm, hiện báo cáo |

Cài sang phân vùng **khác** C: đang chạy về lý thuyết không cần WinPE. Bản đầu vẫn đi qua WinPE để chỉ có một luồng phải kiểm thử, và vì DISM của Windows cũ có thể cũ hơn image (Windows 10 không nên xử lý image Windows 11). Cài trực tiếp để sau, chỉ bật khi DISM đủ mới.

### WinPE lấy từ đâu
Lấy `sources\boot.wim` trong chính ISO người dùng chọn. Không phải phân phối lại WinPE, và boot loader có chữ ký Microsoft nên giữ được Secure Boot.
Thêm chương trình của ta và `winpeshl.ini` vào bằng wimlib, không cần mount. ISO thiếu `boot.wim` thì dùng `Winre.wim` của máy.

### Vùng tạm nằm ở đâu
Dung lượng cần **được tính, không cố định**: file cài + boot.wim + driver + Office + phần mềm + dữ liệu sao lưu + 10% dự phòng. Riêng ISO trong ảnh mẫu đã 10,5 GB.

1. Có phân vùng khác C:, đủ chỗ, không khoá BitLocker: dùng thư mục `CaiWin.tmp` ở đó.
2. Chỉ có C:: thu nhỏ C:, tạo phân vùng tạm ngay sau C:, cài xong thì xoá và nối lại vào C:.
3. Không thu nhỏ đủ: báo cần ổ ngoài. Không cố làm tiếp.

Hỏi Windows mức thu nhỏ tối đa trước (`MSFT_Partition.GetSupportedSize`), vì pagefile, hiberfil và shadow copy thường chặn. Máy một ổ C: có nhiều dữ liệu cần sao lưu thì gần như luôn cần ổ ngoài.

## 3. An toàn dữ liệu (phần quan trọng nhất)

- **Nhận diện phân vùng bằng GUID đĩa + GUID phân vùng + offset + dung lượng**, không bằng ký tự ổ. Trong WinPE, C: có thể thành D:. Lệch một thông số là dừng.
- Đĩa MBR dùng chữ ký đĩa + offset + dung lượng.
- Số thứ tự đĩa (`Disk 0`) và nhãn chỉ để hiển thị: số đĩa có thể đổi trong WinPE, bắt khớp sẽ dừng oan.
- Không cho chọn phân vùng chứa ISO, bản sao lưu hoặc vùng tạm làm nơi cài.
- Xuất bản sao BCD (`bcdedit /export`) trước khi sửa.
- **Trước khi format** phải xong hết: kiểm hash image, đủ driver, đủ dữ liệu sao lưu. Hỏng ở đây thì khởi động lại về Windows cũ, không mất gì.
- **Ngay trước khi format**: đổi WinPE thành mục boot mặc định. Mất điện giữa chừng thì bật lại sẽ vào WinPE và làm lại từ image.
- Mỗi bước ghi vào `state.json` trong vùng tạm; các bước phải chạy lại được.
- Màn hình xác nhận ghi rõ tên đĩa, dung lượng, nhãn phân vùng sẽ bị xoá và những thư mục **không** được sao lưu.
- Có chế độ **chạy thử**: làm hết bước kiểm tra, in kế hoạch, không ghi gì.
- BitLocker: tạm ngưng bảo vệ ổ C: trước khi sửa boot; vùng tạm phải không mã hoá. 🧪 Nếu tạm ngưng là đủ thì khỏi chờ giải mã cả ổ. Phân vùng dữ liệu đang khoá thì cảnh báo người dùng lưu khoá khôi phục.

## 4. Kiến trúc mã nguồn

```
crates/
  core/      kiểu dữ liệu, kế hoạch cài (JobPlan), state, log. Không gọi Windows API
  winsys/    đĩa, BCD, BitLocker, driver, registry, firmware (crate `windows`)
  image/     đọc ISO, WIM/ESD/SWM (wimlib qua FFI)
  backup/    driver, thư mục người dùng, Zalo, Chrome
  catalog/   danh mục phần mềm, Office, tuỳ chỉnh, bloatware (dữ liệu JSON)
  app/       caiwin.exe: giao diện chính
  pe-agent/  chạy trong WinPE
  post-agent/ chạy trong Windows mới
```

`configs/branding.json` chứa tên, logo, chân trang để đổi thương hiệu không cần build lại. Tên thư mục và phân vùng tạm dùng tên trung tính.

Ba chương trình nói chuyện qua một file `job.json` có số phiên bản. Giao diện chỉ tạo `JobPlan`; phần thực thi tách riêng nên test được và có thể thêm chế độ dòng lệnh.

| Thành phần | Chọn | Lý do |
|---|---|---|
| Giao diện | **Slint**, vẽ bằng CPU | Một file exe; WinPE không có WebView2 hay OpenGL nên Tauri/egui không dùng chung được. Đã thử: chạy tốt (mục 13) |
| Bung image | **wimlib** (DLL) | Đọc WIM/ESD/SWM, có tiến độ, sửa boot.wim không cần mount. Dự phòng `dism.exe` |
| Đọc ISO | VirtDisk API, mount chỉ đọc | Có sẵn trong Windows |
| Đĩa | Win32 IOCTL + Storage Management API (WMI) | Không phân tích chữ của `diskpart` (đổi theo ngôn ngữ) |
| Boot | `bcdboot`, `bcdedit` | Công cụ chính thức, có trong WinPE |
| Driver offline | `dism /Add-Driver` | Cách Microsoft hỗ trợ |

## 5. Tab 1: Cài Windows

- Thông tin máy: CPU, RAM, VMD, BitLocker, key OEM (bảng ACPI MSDM).
- Chọn ISO/WIM/ESD, liệt kê phiên bản bên trong. File do người dùng chuẩn bị; hoặc tải từ Microsoft (mục 20).
- Sơ đồ đĩa, chọn phân vùng Windows và EFI, tự tạo EFI nếu thiếu.
- **VMD/IRST**: ưu tiên driver đang chạy trên chính máy đó, thiếu mới dùng bộ kèm theo Gen 11–15. Nạp ở hai nơi: WinPE (để thấy ổ) và Windows mới (tránh lỗi `INACCESSIBLE_BOOT_DEVICE`).
- **Key OEM** chỉ ghi vào Unattend khi đúng phiên bản đang cài. Key Home mà cài Pro sẽ gây lỗi.
- Tự sao lưu 3 nhóm driver thiết yếu (touchpad/Serial IO, mạng + Wi-Fi đã lưu, âm thanh) kể cả khi không dùng Tab 2.
- Báo ISO có gói .NET 3.5 (`sources\sxs`) hay không.
- **Unattend.xml**: sinh từ biểu mẫu, ghi vào `Windows\Panther`. Tên máy, tài khoản, múi giờ, bàn phím, bỏ qua OOBE và tài khoản Microsoft.
- Mặc định đề xuất: tạo tài khoản admin riêng, chỉ tự đăng nhập đến khi cài xong. Kiểu "Administrator, luôn tự đăng nhập" vẫn có để chọn.

## 6. Tab 2: Sao lưu, khôi phục

| Mục | Khôi phục được | Hạn chế |
|---|---|---|
| Driver | Có | Driver VGA có thể chiếm hàng chục GB; chỉ lấy bản đang dùng |
| Thư mục người dùng | Có | Lấy đường dẫn thật (có thể đã chuyển sang D: hoặc OneDrive); file OneDrive chưa tải về phải báo riêng |
| Wi-Fi | Có | File xuất chứa mật khẩu dạng chữ thường, xoá ngay sau khi khôi phục |
| Chrome | Dấu trang, lịch sử, tiện ích 🧪 | **Mật khẩu và phiên đăng nhập không mang theo được**: Chrome mã hoá gắn với Windows cũ. Nhắc bật đồng bộ Google hoặc tự xuất mật khẩu |
| Zalo PC | File, ảnh đã nhận | Tin nhắn 🧪: cơ sở dữ liệu mã hoá, phải thử trên máy thật rồi mới hứa |

Driver chia 6 nhóm theo `Class` trong file INF: máy in, mạng, đồ hoạ, âm thanh, ổ cứng/IRST, USB/Bluetooth/khác.
Khi quét và chép thư mục phải bỏ qua junction (`My Music`, `My Pictures`...) để không lặp vô hạn, và dùng đường dẫn dài `\\?\`.
Chế độ **nối mạch**: sao lưu trước khi cài, tự khôi phục sau khi cài. Sao lưu lỗi thì không được đi tiếp sang bước format.

Bản sao lưu có `manifest.json` (đường dẫn, dung lượng, hash). Sao chép xong phải kiểm lại mới báo thành công. File đang mở thì yêu cầu đóng ứng dụng hoặc dùng VSS.

## 7. Tab 3: Phần mềm, tuỳ chỉnh, bloatware

Tất cả là **dữ liệu JSON, không viết cứng trong code**: thêm phần mềm không cần build lại.

- Phần mềm: `id, tên, url, file có sẵn, tham số cài im lặng, cách kiểm tra đã cài`. File tải về **bắt buộc** khớp SHA-256, hoặc đúng chữ ký số của nhà phát hành (cho link luôn đổi bản như Chrome). Nguồn: thư mục `payloads/` trước, rồi link chính chủ. Winget chỉ là phương án cuối vì thường chưa sẵn sàng ngay lần đăng nhập đầu. Tải trước khi khởi động lại để vào Windows mới cài offline.
- Danh mục cập nhật từ máy chủ phải **có chữ ký số**, vì nội dung chạy với quyền admin.
- Tuỳ chỉnh chia 3 pha: sửa registry offline trong WinPE, DISM offline trong WinPE, và chạy trong Windows mới (dịch vụ, `HKCU`).
- `post-agent` khởi chạy bằng `FirstLogonCommands` trong Unattend. **Không dựa vào `SetupComplete.cmd`**: Windows bỏ qua file này khi dùng key OEM.
- Tuỳ chỉnh: mỗi mục ghi phiên bản Windows áp dụng, thao tác bật, thao tác hoàn tác, mức rủi ro. Mục không hợp với ISO đã chọn thì làm mờ.
- Bloatware: gỡ gói cài sẵn khỏi image đã bung, trước lần khởi động đầu; danh sách đọc từ image thật. Trong Windows mới gỡ tiếp phần còn sót và đặt policy chặn tự cài lại.

Mục cần ghi cảnh báo trên giao diện:
- Tắt Defender: 🧪 Windows mới có thể bỏ qua khoá registry; giảm bảo mật; dễ làm phần mềm diệt virus báo nhầm tool.
- Tắt Windows Update, tắt Core Isolation, sửa lỗi máy in 0x0000011b: đều giảm bảo mật.
- Internet Explorer: Windows 11 đã bỏ, chỉ còn chế độ IE trong Edge.

Office: dùng Office Deployment Tool. Làm trước **365 và 2024**. 2016, 2019, 2021 đã hết hỗ trợ, thêm sau. 2010 và 2013 cần bộ cài riêng do người dùng cung cấp. Không kèm crack.

## 8. Mở rộng, đề xuất

1. Lưu và nạp **cấu hình mẫu** ("Máy văn phòng", "Máy game"): lợi nhất cho cửa hàng.
2. Giữ Windows cũ trong `Windows.old` thay cho format.
3. Tạo USB cài Windows kèm toàn bộ cấu hình, dùng cho máy mới hoặc máy không vào được Windows.
4. Báo cáo sau khi cài (cấu hình, driver thiếu, phần mềm lỗi) để in hoặc gửi khách.
5. Kho ISO và phần mềm trong mạng LAN cửa hàng.
6. Sau này: chuyển MBR sang GPT, nhân bản ổ, cài nhiều máy qua mạng.

## 9. Lộ trình và kiểm thử

| Giai đoạn | Kết quả | Điều kiện qua |
|---|---|---|
| 0. Thử rủi ro | Slint chạy trong WinPE; boot WinPE từ ổ cứng có Secure Boot; thử Zalo/Chrome | Trả lời hết các mục 🧪 chính |
| 1. Lõi cài | Dòng lệnh: ISO → Desktop trên máy ảo | UEFI và BIOS; rút điện ở từng bước vẫn cứu được |
| 2. Tab 1 | Giao diện, sơ đồ đĩa, VMD, unattend | Cài thành công trên máy thật có VMD |
| 3. Tab 3 | Phần mềm, Office, tuỳ chỉnh, bloatware | Từng mục có kiểm tra tự động |
| 4. Tab 2 | Sao lưu, khôi phục | Đối chiếu hash trước và sau |
| 5. Phát hành | Ký số, tự cập nhật, tiếng Việt/Anh, sáng/tối | Không bị SmartScreen/Defender chặn |

Trên máy lập trình, thử bung image và sửa offline vào một file VHDX, không đụng ổ thật.
Kiểm thử phá huỷ **chỉ chạy trên máy ảo có snapshot**. VMD không giả lập được, cần một máy thật Intel Gen 11 trở lên không chứa dữ liệu.

Nên mua chứng thư ký số: tool sửa boot, format ổ và gỡ Defender rất dễ bị báo là mã độc.

## 10. Quyết định cần chốt

| # | Câu hỏi | Đề xuất |
|---|---|---|
| 1 | Dùng nội bộ hay phát hành/bán? | **Đã chốt:** nội bộ trước, thương mại tính sau |
| 2 | Tên và thương hiệu? | **Đã chốt:** caiwin |
| 3 | Thứ tự làm? | Tab 1, Tab 3, Tab 2 (hai bản thiết kế trùng nhau, coi như đã chốt) |
| 4 | Máy ảo thử nghiệm ở đâu? | **Đã chốt:** QEMU/KVM trên aicenter, `/fast/caiwin` |
| 5 | Có máy thật có VMD để thử? | Máy thử số 1 không có VMD (mục 12); vẫn cần thêm một máy có VMD |
| 6 | Giao diện chính: Slint hay Tauri? | **Đã chốt:** Slint |

## 11. Khác biệt so với design_spec.md

| Điểm | design_spec.md | Bản này | Lý do |
|---|---|---|---|
| Giao diện chính | Tauri + React | Slint | Tauri dễ làm đẹp hơn, nhưng cần WebView2: Windows đã bị lược bớt có thể thiếu, và không chạy được từ USB WinPE khi máy khách hỏng Windows |
| Mất điện sau khi format | Chưa xử lý | WinPE thành boot mặc định trước khi format | `bootsequence` chỉ có tác dụng một lần, sau đó máy sẽ không vào được đâu |
| Vùng tạm | Cố định 8–12 GB | Tính theo thực tế | Riêng ISO mẫu đã 10,5 GB |
| Nhận diện phân vùng | Khớp cả số đĩa và nhãn | GUID, offset, dung lượng | Số đĩa có thể đổi trong WinPE |
| Khởi chạy sau cài | SetupComplete + FirstLogon | Chỉ FirstLogonCommands | SetupComplete bị bỏ qua khi dùng key OEM |
| SHA-256 | Tuỳ chọn | Bắt buộc hash hoặc chữ ký số | File chạy với quyền admin |
| Khôi phục Zalo | Coi như được | 🧪 phải thử | Dữ liệu mã hoá |
| Cài trực tiếp không qua WinPE | Có ngay | Để sau | Tránh hai luồng và lệch phiên bản DISM |
| Giai đoạn thử rủi ro | Không có | Giai đoạn 0 | Biết sớm điều gì không làm được |

## 12. Máy thử số 1 (đọc ngày 30/12/2026)

- `192.168.110.54`, user `admin`, SSH bằng khoá, chỉ nhận kết nối từ `192.168.110.6`.
- MSI PRO H610M-E DDR4, i3-12100F, RAM 16 GB, NVMe Toshiba 256 GB, LAN Realtek.
- UEFI, Secure Boot bật, có TPM, không BitLocker, WinRE đang tắt.
- Windows 10 build 18363, DISM/BitLocker tool 18362: đúng trường hợp Windows cũ hơn image Windows 11.
- Một đĩa: Recovery 529 MB, EFI 100 MB, MSR, C: 117 GB (trống 96 GB), D: DATA 121 GB (trống 54 GB, **đang có khoảng 67 GB dữ liệu**).
- Không thấy thiết bị VMD; ổ NVMe chạy driver chuẩn của Microsoft.
- Dùng để thử: Secure Boot, vùng tạm trên D:, thu nhỏ C:, thiếu WinRE. Không thử được: VMD, Wi-Fi, touchpad.

## 13. Kết quả giai đoạn 0 (30/12/2026)

| Câu hỏi | Kết quả |
|---|---|
| Slint vẽ bằng CPU chạy trong WinPE? | **Được**, đủ dấu tiếng Việt, một file exe 8,7 MB, không cần thêm DLL hay phông |
| Sửa `boot.wim` của ISO có làm hỏng Secure Boot? | **Không.** Máy ảo và máy thật đều vào được khi Secure Boot bật |
| Khởi động một lần từ ổ cứng qua BCD? | **Được** trên máy thử số 1. Đi và về Windows cũ mất 45 giây, mục mặc định không đổi |
| Ký tự ổ có đổi trong WinPE? | **Có.** D: của máy thật thành C:. Không bao giờ dùng ký tự ổ để chọn nơi format |
| Tin nhắn Zalo sau khi cài lại | Còn, phải đăng nhập lại (mục 16) |
| Tiện ích Chrome sau khi cài lại | Chưa thử |
| BitLocker chỉ tạm ngưng có đủ? | **Đủ** (máy ảo, mục 22) |

Đã thử với `boot.wim` của Windows 11 23H2. Chưa thử máy có VMD.

Ghi chú kỹ thuật:
- WinPE không tạo cổng COM, kể cả sau `wpeinit` và `drvload msports.inf`. Nhật ký ghi vào vùng tạm, nhận ra bằng file `caiwin-stage.id`.
- Máy ảo Secure Boot (OVMF có SMM) treo màn hình đen trên aicenter nếu dùng irqchip mặc định của KVM. Chữa bằng `kernel-irqchip=split` (thử 6/6 máy vào được); đổi CPU, HPET, S3 không có tác dụng.
- AppArmor chỉ cho swtpm ghi trong `/tmp` và thư mục home.
- Chạy lại: `tools/vm/build-pe.sh`, `tools/vm/make-disk.sh`, `tools/vm/test-install.py binh-thuong|rut-dien|sai-dich`; máy thật: `tools/real/boot-once.ps1`, `cleanup.ps1`.

## 14. Kết quả giai đoạn 1 (30/12/2026)

Máy ảo, Secure Boot + TPM, chỉ một ổ cứng, chạy từ trong Windows 11 cũ:

| Rút điện | Kết quả |
|---|---|
| Trong WinPE, trước khi xoá | Đạt: về Windows cũ, không mất gì |
| Ngay sau khi format | Đạt: tự quay lại WinPE từ ổ cứng, cài lại, tới Desktop |
| Ngay sau khi tạo khởi động | Đạt: vào Windows mới, menu khởi động sạch |
| (Không rút điện) phân vùng đích bị đổi GUID | Đạt: từ chối, chưa xoá gì |

Máy thật số 1 (Windows 10 18363 → Windows 11 Pro 22631 từ ISO): đạt ngay lần đầu, 448 giây từ lúc hẹn khởi động lại tới khi SSH mở. Secure Boot vẫn bật, WinRE bật, không thiết bị lỗi, D: 3.171 file / 71,6 GB giữ nguyên.

Bài học, không được bỏ khi sửa code:
- Ghi BCD và đổi tên file nằm trong bộ nhớ đệm. Phải flush **cả volume** EFI và vùng tạm trước khi format.
- Boot manager bỏ qua mục `default` nếu mục đó không có trong `displayorder`.
- `bcdedit /enum` in tên tắt (`{default}`, `{current}`); muốn GUID phải thêm `/v`.
- `state.json` gắn với mã lần cài, để vùng tạm cũ không làm bỏ qua lần cài mới.

Chưa thử: VMD, BitLocker đang bật, máy chỉ có một ổ C: (tạo vùng tạm bằng cách thu nhỏ), rút điện đúng lúc `bcdboot` đang ghi. ISO dùng `install.esd` đã thử trên máy ảo (30/12/2026), kể cả rút điện sau khi format.

### Driver (30/12/2026)

- **Người dùng chọn khi cài** (chủ dự án yêu cầu 30/12/2026; giao diện Tab 1 phải có lựa chọn này): `--drivers all` nạp lại mọi driver của máy (mặc định), `storage` chỉ driver ổ cứng, `none` không nạp. `--driver-dir THU-MUC` thêm driver ngoài (Intel VMD/RST…). Chọn `none` trên máy có VMD thì WinPE không thấy ổ và tự về Windows cũ.
- Driver được xuất bằng `pnputil /export-driver` vào `CaiWin.tmp\driver-may`, luôn bỏ nhóm máy in.
- Driver nhóm ổ cứng (theo `ClassGuid`) được đưa thêm vào `boot.wim`; `pe-agent` chạy `drvload` trước khi tìm vùng tạm. Các gói còn lại chỉ nạp vào Windows mới, bằng `dism /Add-Driver` sau khi bung image.
- Nạp driver lỗi thì chỉ ghi nhật ký (`driver-loi`), không dừng: lúc đó Windows cũ đã bị xoá.

| Thử | Kết quả |
|---|---|
| Máy ảo, ổ virtio (WinPE không tự nhận, giống VMD), có driver | Đạt: WinPE thấy ổ, cài xong, vào Desktop |
| Như trên, `--drivers none` (đối chứng) | Đạt: tự về Windows cũ, chưa xoá gì |
| Máy thật số 1, 34 gói | Đạt: 520 giây, RTX 3060 nhận driver NVIDIA 32.0.15.6094, không thiết bị lỗi, D: giữ nguyên |

Bài học:
- Sau `drvload`, ổ và volume hiện ra dần. Phải chờ rồi mới tìm vùng tạm, không thì báo "tìm thấy 0".
- `bcdedit /enum {guid}` trả mã 0 cả khi mục không tồn tại. Phải tìm GUID trong đầu ra.

VMD thật vẫn chưa thử; bài virtio chỉ chứng minh cơ chế nạp driver.

### Chọn ổ chứa file cài (chủ dự án quyết định 30/12/2026)

- **Người dùng tự chọn ổ.** caiwin không tự chọn, chỉ kiểm tra, làm mờ ổ không dùng được và ghi lý do: sẽ bị xoá, USB/thẻ nhớ, BitLocker, không phải NTFS, không ghi được, thiếu chỗ (`caiwin-cli drives`).
- **Chương trình nằm trên ổ sẽ cài Windows thì khoá nút Cài**, báo chép sang ổ khác rồi chạy lại. Các tab khác vẫn dùng được.
- **"Tạo ổ cài đặt" luôn là một lựa chọn**, cho máy chỉ có C: hoặc người muốn ổ riêng. Chọn mục này thì chạy từ C: cũng được, vì chương trình được chép sang ổ mới. Mặc định xoá sau khi cài; có thể giữ lại (`--keep-stage yes`).
- **File ISO do người dùng chuẩn bị trước.** Từ 31/12/2026 tải được ngay trong caiwin (mục 20). ISO nằm trên ổ sẽ bị xoá vẫn dùng được, nhưng phải cảnh báo là file sẽ mất.

### Tạo ổ cài đặt (`--stage new`)

1. Thu nhỏ C: đúng N MB, tạo phân vùng NTFS `CAIWIN` ngay sau C:. N = file cài + driver (ước tính từ kho driver) + dự phòng.
2. Hỏng ở bất kỳ bước chuẩn bị nào, hoặc `cancel`: xoá phân vùng đó và nới C: đúng N MB.
3. WinPE chép chương trình dọn vào `C:\ProgramData\CaiWin` của Windows mới. Lần đăng nhập đầu chạy `finish`: gỡ mục khởi động, chép nhật ký, xoá vùng tạm, nới C:.
4. `finish` đặt tác vụ `CaiWinDon` chạy lúc khởi động trước khi xoá, gỡ khi xong: mất điện giữa chừng thì lần sau làm tiếp.

- Tác vụ hẹn giờ vừa tạo sẽ mất khi mất điện (Registry còn trong bộ nhớ, dù file tác vụ đã có). Phải `RegFlushKey` rồi flush C: trước khi xoá vùng tạm.
- Lúc Windows vừa khởi động, `diskpart` có thể báo lỗi vì dịch vụ đĩa chưa sẵn sàng: `finish` thử lại tới 2 phút.
- Vùng tạm chỉ bị xoá khi khớp đủ GUID đĩa, GUID phân vùng, vị trí, dung lượng và nằm sau C:.
- `unattend.xml` phải gọi `finish`; ứng dụng chính sẽ tự sinh. File unattend ngoài không có lệnh này thì vùng tạm nằm lại.
- Có kế hoạch cài khác chưa xong trên ổ nào đó thì `prepare` từ chối.

Máy ảo, Secure Boot. Yêu cầu: bảng phân vùng cuối giống hệt ban đầu.

| Thử | Kết quả |
|---|---|
| Cài bình thường | Đạt |
| boot.wim hỏng → tự trả lại; chuẩn bị xong rồi huỷ | Đạt |
| Rút điện trước khi xoá / sau format / sau tạo khởi động | Đạt cả ba |
| Rút điện lúc đang dọn vùng tạm | Đạt |

Chưa thử trên máy thật và C: bật BitLocker. Đĩa MBR: xem mục 17.

### Giao diện Tab 1 (`crates/app`, 30/12/2026)

- `caiwin.exe` (Slint) gọi thư viện `caiwin_setup`, cùng code với `caiwin-cli`. Mọi việc chậm chạy ở một luồng riêng. Chương trình đòi quyền quản trị khi mở.
- Cần nằm cùng thư mục: `caiwin.exe`, `caiwin-cli.exe`, `pe-agent.exe`, `libwim-15.dll`.
- Lệnh hệ thống phải chạy ẩn (`caiwin_setup::hidden`): cửa sổ `diskpart` hiện ra thì người dùng có thể tắt nhầm lúc đang chia ổ.
- Tab 2 mới là dữ liệu mẫu. Chưa có: lưu cấu hình mẫu, chọn WIM/ESD rời.
- Đạt: máy ảo, bấm chuột thật từ mở chương trình tới Windows mới, kiểu tạo ổ cài đặt (`tools/vm/test-giao-dien.py`). Trên máy thật mới mở xem, chưa bấm cài.

## 15. Tab 3: Sau khi cài (30/12/2026)

**Nguồn phần mềm (chủ dự án quyết định 30/12/2026): kết hợp.** File có trong thư mục `kho` cạnh `caiwin.exe` thì dùng, thiếu thì tải từ link chính hãng rồi giữ lại trong `kho` cho lần sau.

Khác với mục 7: mọi việc chạy trong Windows mới ở lần đăng nhập đầu, không sửa offline trong WinPE. Một chỗ làm, một chỗ báo lỗi, và áp dụng được cho cả Windows đang chạy (`caiwin-cli apply`).

1. Windows cũ: tải phần thiếu **trước khi đụng tới ổ đĩa**. Không tải được thì dừng, máy còn nguyên. Sau đó chép vào `CaiWin.tmp\phan-mem`.
2. WinPE chép `caiwin.exe`, `sau-cai.json`, `phan-mem` vào `C:\ProgramData\CaiWin` (`Job.carry`). Chép lỗi chỉ ghi nhật ký.
3. Lần đăng nhập đầu: `finish` dọn vùng tạm, rồi `caiwin.exe sau-cai` hiện cửa sổ tiến độ: tuỳ chỉnh → gỡ ứng dụng rác → phần mềm → Office. Không cần mạng.
4. Mỗi mục độc lập, lỗi thì ghi lại và làm tiếp mục khác. Kết quả ở `ket-qua.json`; tác vụ `CaiWinSauCai` chạy tiếp ở lần đăng nhập sau nếu mất điện. Không có lỗi thì xoá bộ cài.

### Danh mục (`configs/danh-muc.json`)

- Đã nằm sẵn trong chương trình. Đặt file `danh-muc.json` cạnh `caiwin.exe` để thay: thêm phần mềm không cần build lại.
- Mỗi phần mềm: `id`, `name`, `note`, `file` (tên trong `kho`), `url`, `mb`, `signer` hoặc `sha256`, `install`, `installed` (phần đầu tên trong "Ứng dụng đã cài", dùng để kiểm tra), `recommend`.
- `install`: `{"exe": "tham số"}`, `{"msi": ""}`, `{"zip": {"exe": "...", "startup": true}}`, `"netfx3"`.
- File **tải về** phải đúng nhà phát hành (`signer`) hoặc khớp `sha256`. File người dùng tự chép vào `kho` thì không kiểm.
- Link có số phiên bản (Zalo, WinRAR, 7-Zip, Foxit, VLC, K-Lite, Notepad++, Everything, CrystalDiskInfo, UniKey, EVKey) sẽ cũ dần, phải cập nhật danh mục.

Office dùng Office Deployment Tool, tải trọn bộ vào `kho\office-*`. Không kèm crack, `AUTOACTIVATE=0`.

Bỏ khỏi danh sách trong ảnh mẫu: tắt Defender (Windows 11 chặn, và làm phần mềm diệt virus nghi caiwin), Internet Explorer và Cortana (Windows 11 không còn), Group Policy cho bản Home (chưa có máy Home để thử), .NET 4.8 (Windows 10 22H2 và 11 có sẵn).

Bài học:
- Tắt Explorer bằng `taskkill` thì Windows không tự mở lại: màn hình đen. Phải tự mở `explorer.exe`.
- `curl` của Windows báo lỗi khi máy chủ thu hồi chứng chỉ không trả lời (gặp ở voidtools.com): cần `--ssl-revoke-best-effort`. An toàn vì file được kiểm lại sau khi tải.
- `OneDriveSetup /uninstall` có thể trả mã lỗi dù đã gỡ: xét bằng file `OneDrive.exe` còn hay không.
- Danh sách mục đã xong (`ket-qua.json`) phải ghi xuống đĩa rồi mới đổi tên; không thì mất điện là làm lại từ đầu.

Máy ảo Windows 11 23H2, 30/12/2026:

| Thử | Kết quả |
|---|---|
| 24 phần mềm tải từ mạng, 22 tuỳ chỉnh, gỡ ứng dụng rác | Đạt |
| Office LTSC 2024 | Đạt, tải 3,6 GB |
| Bấm chuột từ đầu tới cuối, Windows mới không có mạng, 8 phần mềm gồm .NET 3.5 | Đạt |
| Rút điện giữa lúc cài phần mềm | Đạt: đăng nhập lại thì làm tiếp |

Chưa thử: các bản Office khác, Windows 10, máy thật.

## 16. Tab 2: Sao lưu, khôi phục (30/12/2026)

- Nơi lưu do người dùng chọn: ổ khác hoặc USB, không được là ổ sẽ cài Windows. Bản sao lưu: `CaiWin-SaoLuu\<tên máy>_<ngày-giờ>\`, có `danh-sach.txt` (SHA-256 từng file) và `manifest.json`.
- `manifest.json` ghi **cuối cùng**, sau khi đọc lại mọi file thẳng từ đĩa (bỏ qua bộ nhớ đệm) và đối chiếu. Không có file này thì không phải bản sao lưu hoàn chỉnh.
- Không đi theo junction. File OneDrive chỉ có trên đám mây thì đếm và báo, không chép. File không đọc được thì liệt kê.
- Khôi phục không ghi đè: file trùng tên khác nội dung được lưu thêm chữ "(sao lưu)". Zalo, Chrome đã có dữ liệu thì từ chối, vì trộn hai cơ sở dữ liệu sẽ hỏng cả hai.
- Zalo, Chrome đang mở thì không sao lưu.
- Chrome chỉ lấy dấu trang, lịch sử, biểu tượng trang và tên hồ sơ. Không lấy mật khẩu, phiên đăng nhập, email.
- Zalo lấy `%AppData%\ZaloData` trừ bộ nhớ đệm. **Đã thử với tài khoản thật trên máy Gen 12 (30/12/2026, Zalo 26.12.20, một tài khoản, 267 MB):** cài lại Windows xong Zalo đòi đăng nhập lại; đăng nhập đúng tài khoản cũ, không đồng bộ từ điện thoại, tin nhắn và ảnh cũ còn đủ. Khôi phục vào bản Zalo cũ hơn bản đã sao lưu thì chưa thử, nên link Zalo trong danh mục phải theo kịp bản mới.
- Wi-Fi xuất kèm mật khẩu dạng chữ thường, nằm trong thư mục sao lưu.

**Nối với cài Windows** (`auto_copy`, `prepare --restore`): sao lưu trước, thiếu một file cũng dừng khi chưa xoá gì. Windows mới tìm bản sao lưu theo mã trong `manifest.json` (ký tự ổ có thể đổi, USB nhận chậm: chờ tới 60 giây), khôi phục trước khi cài phần mềm. Tab 1 đã nạp lại mọi driver thì bỏ qua phần driver.

Zalo và Chrome có ở cả phần khôi phục lẫn phần mềm, nên mục khôi phục mang mã `khoi-phuc-<mã>` trong `ket-qua.json`. Nếu trùng mã, rút điện sau khi khôi phục sẽ làm phần mềm cùng tên bị bỏ qua, và lỗi khôi phục bị kết quả cài phần mềm che mất.

Kiểm tra trên máy ảo: `test-sao-luu.py` (từng tình huống), `test-sau-cai-dien.py` (rút điện sau khi khôi phục), `test-giao-dien.py` (trọn quy trình). Phải tắt Windows bình thường rồi mới đọc đĩa ảo: đọc lúc đang chạy có thể thấy thư mục chưa ghi xong và báo hỏng nhầm.

Chưa thử: khôi phục driver, Wi-Fi, file OneDrive, USB thật.

## 17. Máy BIOS cũ, đĩa MBR (31/12/2026)

- `boot_partition` (`prepare.rs`) tìm phân vùng khởi động trên đĩa cài: EFI với GPT, phân vùng active với MBR, và phải trùng `HKLM\SYSTEM\Setup\SystemPartition`. BIOS + GPT hoặc UEFI + MBR thì từ chối.
- File khởi động nằm chung ổ C: thì format sẽ xoá mất. WinPE cất `bootmgr`, `Boot\` vào `khoi-dong\` trong vùng tạm, format xong trả lại ngay rồi mới bung Windows. **Mất điện đúng vài giây giữa format và trả lại thì máy không tự khởi động được**, phải vào WinPE bằng USB.
- "Tạo ổ cài đặt" cần một chỗ trống trong bảng 4 phân vùng chính của MBR; đã đủ 4 thì báo dùng ổ khác.
- Thử trên máy ảo SeaBIOS + ổ SATA, D: là ổ logic (`make-disk-mbr.sh`, `DIA=-mbr|-mbr1` cho các bài thử): cài mới, rút điện sau format (cả hai kiểu), rút điện trước khi xoá, tạo ổ cài đặt rồi rút điện sau format. Đều đạt, ký tự ổ giữ nguyên.

Chưa thử: máy BIOS thật, Windows 10, đĩa đủ 4 phân vùng, C: là ổ logic. caiwin không chạy trên Windows 7.

## 18. Không ghép nhầm bản (31/12/2026)

Máy Gen 12 báo `job.json hỏng: unknown field drivers`: `caiwin.exe` được mở từ `CaiWin.tmp`, nơi còn `pe-agent.exe` đời cũ chép tay. Từ nay `build.rs` của `caiwin-core` băm mã nguồn thành `CaiWinBuild:<mã>` nhúng trong mọi chương trình; `bundled()` từ chối file đi kèm khác mã, ngay ở bước kiểm tra trong Windows.

## 19. Chọn từng ứng dụng Office (31/12/2026)

- Nguồn: Office Deployment Tool từ `officecdn.microsoft.com/pr/wsus/setup.exe` (kiểm chữ ký "Microsoft Corporation"), rồi chính công cụ này tải bộ cài từ máy chủ Microsoft. Link công cụ nằm ở `office_tool` trong `danh-muc.json`.
- `parts` trong `danh-muc.json` là các ứng dụng có trong từng bản. Chọn sẵn Word, Excel, PowerPoint. Dòng lệnh: `--pick ltsc2024:Word+Excel`. Phần bỏ chọn thành `ExcludeApp`.
- Tải về kho luôn lấy cả bộ, nên đổi lựa chọn không phải tải lại; bỏ bớt ứng dụng không làm giảm dung lượng tải.
- OneDrive trước đây đi kèm Office và cài lại sau khi đã gỡ ở phần ứng dụng rác; nay mặc định không cài.
- `danh-muc.json` tự sửa từ bản trước phải thêm `parts` cho từng bản Office.
- **Tải nhanh:** máy chủ Microsoft giới hạn tốc độ từng kết nối (đo được 2-5 MB/s), nên `fast_office` tự tải 3 file `stream.*.dat` bằng 16 kết nối vào đúng chỗ, rồi mới chạy công cụ Office. Công cụ kiểm lại mọi file, tự sửa file hỏng (đã thử làm hỏng 4 byte) và tải phần còn thiếu, nên bước tải nhanh lỗi thì vẫn cài được. Máy Gen 12: LTSC 2024 từ 505 giây còn 115 giây, từng file giống hệt; Home 2024 (4,8 GB) 147 giây.

## 20. Tải bộ cài Windows (31/12/2026)

- Nguồn: file `.esd` trên máy chủ Microsoft (`dl.delivery.mp.microsoft.com`), lấy từ danh mục chính thức của Media Creation Tool. Có Windows 11 26H2, 25H2, 24H2, 23H2 và Windows 10 22H2, tiếng Anh, 64-bit. Danh mục từng đời: 25H2 ở Download Center id 108396; 24H2 ở fwlink 2156292; 23H2 ở `products_win11_20231208.cab`. Danh mục 23H2 và 24H2 chỉ có SHA-1, đã đối chiếu rồi mới tính SHA-256. Danh mục của Microsoft không có bản tiếng Việt.
- Danh sách `windows` trong `danh-muc.json`: `id, name, note, file, url, sha256, mb`. Thêm bộ cài riêng (`.iso` hoặc `.esd`) đặt trên máy chủ của tiệm chỉ cần thêm một dòng. Link được là `http` vì **bắt buộc có SHA-256**; Microsoft chỉ cho tải mấy file này qua `http`.
- Tải vào `kho\windows` cạnh chương trình bằng 16 kết nối, tên tạm `.dang-tai`, SHA-256 khớp mới đổi thành tên thật. Dừng, mất mạng, sai mã thì xoá file dở; không tải tiếp phần dang dở. Dòng lệnh: `caiwin-cli windows --id w11-26h2`.
- `.esd` gồm nhiều image: 1 là file của bộ cài (`boot.sdi`, .NET 3.5), 2-3 là WinPE, từ 4 là các bản Windows. caiwin tách image 3 thành `boot.wim` nén LZX, vì trình khởi động không đọc được kiểu nén LZMS của `.esd`. File `.esd` không kèm WinPE thì từ chối.
- Danh sách phiên bản ẩn các image không phải Windows, nên số thứ tự image không còn bằng vị trí trong danh sách (`edition-ids`).
- Windows 10 22H2 hiện là "build 19041", Windows 11 23H2 là "build 22621" vì Microsoft ghi vậy trong file; cài xong là 19045 và 22631.
- Windows 11 24H2 trở đi không khởi động được trên CPU thiếu SSE4.2, nên caiwin chặn trước.
- Microsoft ra bản mới thì phải sửa `url`, `sha256` trong danh mục; link cũ có thể bị gỡ.

Kiểm tra: `NGUON=w11.esd|w10.esd test-reinstall.py` (cài và rút điện sau format), `test-tai-ve.py` (bấm nút Tải về, dừng, tải lại).

## 21. Giữ ký tự ổ (31/12/2026)

Windows mới phát ký tự theo thứ tự nhận ổ, nên máy có hai đĩa hoặc có ổ CD hay bị đổi D: với E: (gặp ở bài thử BIOS + đĩa thứ hai). `job.json` có `letters`: ký tự và định danh của mọi phân vùng trong Windows cũ, trừ ổ sẽ bị xoá. Lần đăng nhập đầu, `finish` trả lại đúng ký tự trước khi khôi phục dữ liệu và cài phần mềm; ổ khác đang chiếm ký tự đó (ví dụ ổ CD) nhận ký tự trống. Nhật ký: `ky-tu-o` trong `C:\ProgramData\CaiWin\caiwin.log`. Ổ đã rút ra thì bỏ qua.

## 22. BitLocker (31/12/2026)

- **Rủi ro chính là ổ dữ liệu**, không phải C:. Ổ dữ liệu tự mở nhờ khoá nằm trong Windows cũ; xoá Windows cũ mà không có mã khôi phục là mất dữ liệu.
- `bitlocker.rs` dùng WMI `Win32_EncryptableVolume` (không phụ thuộc ngôn ngữ). Không có ổ nào mang dấu `-FVE-FS-` thì không gọi WMI.
- Ổ dữ liệu đang bảo vệ: `Plan::new` từ chối cho tới khi `--bitlocker-keys FILE` chứa mã đúng ID của ổ đó, hoặc ổ đã giải mã xong. File bị xoá hay USB bị rút ra thì lại chặn. Ổ chưa có mã khôi phục thì `save` tạo thêm một mã.
- Không cho lưu mã vào ổ sẽ bị xoá hoặc ổ cũng đang bật BitLocker. Nơi sao lưu (Tab 2, tự khôi phục) cũng vậy.
- Ổ đã bị khoá sẵn: chỉ cảnh báo. Ổ mã hoá nhưng không có khoá bảo vệ (Protection Off): Windows nào cũng mở được, không chặn.
- Ổ cài: `DisableKeyProtectors` với DisableCount = 1 ngay trước khi sửa BCD, không giải mã. WinPE dừng trước khi xoá thì Windows cũ vào thẳng rồi tự bảo vệ lại. Huỷ hoặc chuẩn bị hỏng thì bật lại ngay (dấu `bitlocker-tam-ngung.txt` trong vùng tạm).
- Tắt hẳn: bấm Dừng chỉ là thôi chờ, Windows vẫn giải mã tiếp.
- File mã khôi phục là chữ thường, ai có file đều mở được ổ.

Kiểm tra: `test-bitlocker.py sau-format|truoc-xoa|huy|mot-o` (C: và K: mã hoá thật, TPM ảo, Secure Boot), `test-bitlocker-gd.py` (bấm chuột trên giao diện). Chưa thử: máy thật, mã hoá thiết bị của Windows Home, ổ lớn giải mã nhiều giờ.

## 23. Cài lên ổ khác để mang đi (31/12/2026)

**Chủ dự án chốt:** hai thẻ ở đầu tab Cài Windows ("Cài lại máy này", "Cài lên ổ khác"), chỉ cài lên **cả ổ**. Cài lên ổ thứ hai rồi để luôn trong máy (hai Windows) làm sau.

- `other.rs`, lệnh `disks`, `plan-disk`, `install-disk`. Làm ngay trong Windows đang chạy: không WinPE, không vùng tạm, không khởi động lại, không sửa BCD và firmware của máy này.
- Ổ được nhận ra bằng số thứ tự + dung lượng + tên + số sê-ri. Đọc lại ngay trước khi xoá, khác một thứ là dừng. Giao diện không bao giờ tự chọn sẵn ổ.
- Khoá: ổ có Windows đang chạy, có file khởi động, có caiwin.net, có bộ cài, có thư mục driver, có vùng tạm của lần cài lại chưa chạy, USB nhỏ, đĩa động, Storage Spaces. Không xác định được Windows đang ở ổ nào thì không cho chọn ổ nào. `diskpart clean` cũng tự từ chối ổ hệ thống.
- UEFI: EFI 260 MB (đủ cho sector 4 KB), MSR 16 MB, Windows. BIOS: phân vùng khởi động 500 MB (active), Windows; ổ trên 2 TB bị từ chối.
- File khởi động ghi sau cùng, nên ổ làm dở không khởi động được. Phải có `EFI\Boot\bootx64.efi`, vì máy nhận ổ chưa có mục khởi động nào.
- Xong thì ghi hết xuống đĩa rồi `remove all dismount`. Phân vùng Windows được ngắt hẳn; phân vùng EFI thì Windows không cho ngắt, có khi còn giữ ký tự ổ. Nút "Tắt máy để tháo ổ" dùng `shutdown /s` nên không vướng khởi động nhanh (Fast Startup).
- Tên máy để trống thì Windows tự đặt, tránh trùng tên với máy đang dùng trong cùng mạng.
- Không mang driver của máy này. Laptop Intel bật VMD cần thêm driver RST, nếu không sẽ lỗi khởi động.
- Lỗi nạp driver không làm hỏng lần cài nhưng phải báo ra.

Kiểm tra (31/12/2026, đúng gói 0.2.0): `test-o-khac-gd.py` (bấm chuột, dừng giữa chừng, cài lại, tắt máy, máy B tới Desktop), `test-reinstall.py` Windows 10 và 11 để chắc kiểu cài cũ không hỏng. Lõi chạy bằng `test-o-khac.py uefi|bios` ở bản build ngay trước đó: từ chối ổ Windows, ổ bộ cài, sai mã ổ; BCD và firmware máy A không đổi. Bung Windows trong máy ảo mất 15 đến 21 phút, chậm hơn trong WinPE, chưa rõ nguyên nhân. Máy thật (31/12/2026, chủ dự án tự thử): cài từ máy Gen 12 lên ổ thứ hai, mang sang máy khác chạy bình thường; chưa ghi lại thời gian, bản Windows và kiểu khởi động. Chưa thử: ổ cắm qua USB, thêm driver VMD.

## 24. Cài thẳng trong WinPE (31/12/2026)

Trước bản 0.3.0, mở caiwin trong WinPE vẫn đòi vùng tạm trên ổ cũ và từ chối ổ USB, vì luôn coi như đang ở trong Windows. Vùng tạm chỉ cần khi Windows đang chạy nằm trên ổ sẽ xoá; trong WinPE thì không.

**Chủ dự án chốt:** hai kiểu "Cài vào một phân vùng" và "Cài lên cả ổ"; không chọn sẵn ổ nào; ẩn tab Sao lưu ở bản này; xong thì tự khởi động lại (đếm ngược 15 giây, có nút hoãn).

- `pe.rs` chọn phân vùng và dọn dẹp; các bước cài dùng chung với mục 23 trong `other.rs`. Lệnh `parts`, `install-disk --part ID`.
- Phân vùng nhận ra bằng ổ cứng (số, dung lượng, tên, sê-ri) + vị trí + dung lượng, đọc lại ngay trước khi xoá.
- Khoá: ổ cắm qua USB (thường chứa chính bộ cài), đĩa động, phân vùng EFI, phân vùng dưới 32 GB, phân vùng WinPE không đọc được. Bộ cài nằm ở D: trên cùng ổ cứng thì vẫn cài được vào C:.
- Nơi chứa caiwin, bộ cài, driver, bản sao lưu: không khoá mà vẫn cho chọn, rồi báo rõ cần chuyển thứ gì đi đâu, chưa cho cài. Khoá hẳn thì người dùng chỉ thấy ổ bị mờ, tưởng phần mềm chọn sai (chủ dự án gặp ngày 01/01/2027: ổ chứa Windows không chọn được ở kiểu cả ổ).
- Ổ trắng ở kiểu cài vào một phân vùng: mã `--part "trang:<mã ổ>"`, dùng cả ổ. Kiểm tra lại còn trắng ngay trước khi cài. Phân vùng MSR 16 MB vẫn tính là trắng.
- Phân vùng khởi động: lấy trên cùng ổ, không có thì lấy ở ổ khác trong máy và báo; nhiều hơn một thì dừng. Không bao giờ dùng ổ USB.
- Trước khi xoá: đọc hết bộ cài một lượt, file trong danh mục phải khớp SHA-256. Đối chiếu từng luồng bằng wimlib đã thử và bỏ: ISO 6 GB mất hơn 9 phút.
- Driver: chép các gói `oem*.inf` từ kho driver của Windows cũ (chỉ Windows 10 trở lên) ra `caiwin-tam` cạnh chương trình, xong thì xoá. Cài hỏng thì giữ lại.
- Windows cũ đã hẹn một lần cài lại chưa chạy: gỡ mục khởi động đó và cất `job.json`, không thì lần khởi động kế tiếp sẽ xoá Windows vừa cài.
- `bcdboot /s` không ghi gì vào bo mạch chủ, bỏ `/f` cũng vậy. Còn Windows ở ổ khác thì cài xong máy vẫn vào Windows đó. Nên `winsys/efi.rs` tự ghi mục `Boot####` trỏ vào phân vùng EFI của ổ vừa cài và đặt đầu `BootOrder`; các mục khác giữ nguyên. Không ghi được thì báo để người dùng tự đặt trong BIOS. Máy BIOS cũ không có cách này, chỉ báo.
- Dùng `bcdboot.exe` của chính Windows vừa cài, hỏng mới dùng bản của WinPE. Bản trong Hiren's 2.0.3, khi Secure Boot bật và có chứng chỉ 2023, đòi file `EFI_EX` mà bộ cài Windows 10 19041 không có, nên dừng ở bước cuối sau khi đã xoá ổ. `pe-agent` cũng làm như vậy.
- Mất điện sau khi xoá: Windows cũ đã mất, vào lại WinPE và cài lại. Chấp nhận, vì người dùng đang có sẵn WinPE và bộ cài.

Kiểm tra: `test-winpe.py part|part-hen|part-bl|disk|trang` (WinPE gốc, `DIA=|-mbr|-mbr1`, `BO=w10.esd|w11.esd|iso`), và bấm tay giao diện trong Hiren's BootCD PE 2.0.3, Anhdv Boot 23.4 (11PEx64, cài Windows 10 vào ổ trắng). Ổ C: cũ đang khoá BitLocker: cài được (máy ảo). Máy thật Gen 12 với Anhdv Boot: chủ dự án chạy thử ngày 01/01/2027, báo ổn. Chưa thử: VMD.

Khi bấm tay bằng đĩa CD ảo có `bootindex`: OVMF xoá các mục khởi động khác ở lần bật kế tiếp, nên phải bảo QEMU tắt thay vì khởi động lại (`set-action reboot=shutdown`) rồi bật lại không có CD, không thì tưởng caiwin đặt sai thứ tự.

## 25. Sao lưu từ Windows cũ trong WinPE (01/01/2027)

**Chủ dự án chốt:** chép được nhiều tài khoản nhưng chỉ một tài khoản chính tự khôi phục; thư mục lạ ở gốc ổ chỉ sao lưu, không tự chép lại; ô sao lưu chỉ bật sẵn khi nơi sắp cài có Windows cũ (sửa ngày 01/01/2027, trước đó thấy Windows cũ ở bất kỳ ổ nào cũng bật).

- `old.rs` tìm Windows cũ theo `Users\*\NTUSER.DAT`, không đòi Windows đó còn chạy được. Tài khoản dùng gần đây nhất là tài khoản chính mặc định.
- Nơi cài quyết định lấy dữ liệu của Windows nào: chọn ổ có Windows cũ thì chuyển sang đúng Windows đó, chọn ổ trắng thì tắt. Người dùng vẫn bật tay được để chép dữ liệu từ ổ kia sang Windows mới. Cài lên cả ổ thì Documents nằm ở D:, E: cùng ổ được chọn kèm, phần còn lại của D:, E: báo là sẽ mất.
- Registry đọc bằng `hive.rs` tự viết, không nạp bằng `reg load`: lệnh đó ghi vào file của khách. Không áp dụng nhật ký `.LOG`.
- Thư mục đã chuyển đi nơi khác: đọc `User Shell Folders` của tài khoản, đổi ký tự ổ của Windows cũ sang phân vùng thật qua `MountedDevices`. Không tìm thấy thì tính là thiếu, không im lặng bỏ qua.
- OneDrive: WinPE không có bộ lọc đám mây. File, thư mục mang nhãn đám mây phải mở bằng `FILE_FLAG_OPEN_REPARSE_POINT`. File chưa tải đọc ra toàn số 0 mà không báo lỗi, nên phải hỏi các đoạn có thật trên đĩa rồi mới chép.
- Đọc mọi file bất kể phân quyền nhờ `SeBackupPrivilege`.
- Không cho lưu lên chính ổ Windows cũ hoặc lên ổ sẽ bị xoá. Ổ FAT32 mà có file từ 4 GB thì báo trước khi chép.
- Sao lưu xong thì nhớ bản đó (`kept`): cài hỏng sau khi xoá thì lần cài lại vẫn khôi phục được. Đổi lựa chọn thì bỏ. Nút "Dùng bản đã sao lưu" để chọn lại sau khi khởi động lại WinPE.
- BitLocker: mở bằng `manage-bde -unlock`. Ổ đang mở khoá mà format thì vẫn còn mã hoá và Windows mới sẽ đòi mã, nên khoá lại trước khi format và kiểm tra lại sau đó.
- Mật khẩu Wi-Fi mã hoá theo Windows cũ nên không lấy. Chưa lấy: `Windows.old`, tài khoản để ở ngoài `Users`.

- `NTUSER.DAT` hỏng thì không biết thư mục nào đã chuyển đi: lấy theo chỗ mặc định và luôn báo thiếu.
- Ổ lưu bị rút giữa chừng: dừng, chưa xoá gì. Bản dở dang không có `manifest.json` nên cắm lại cũng không dùng để cài được.

Kiểm tra: `test-sao-luu-pe.py chep|cai|cai-bl|rut|hong|hong-reg`, và bấm tay giao diện trong Hiren's BootCD PE.

## 26. Tự cập nhật (01/01/2027)

**Chủ dự án chốt:** ký bằng khoá riêng; có từ bản 0.4.0; chỉ hỏi, không ép.

- Mỗi bản phát hành kèm `cap-nhat.json`, lấy ở `releases/latest/download/`: số phiên bản, tên zip, SHA-256, dung lượng, tóm tắt thay đổi. Không dùng API của GitHub vì giới hạn 60 lần mỗi giờ cho một địa chỉ mạng.
- Nội dung ký Ed25519, khoá công khai nằm trong `update.rs`. SHA-256 trên trang tải chỉ chống file hỏng: ai chiếm được tài khoản GitHub cũng sửa được mã đó, mà chương trình thì chạy quyền quản trị. Số phiên bản nằm trong phần được ký và phải lớn hơn bản đang chạy, nên không ép về bản cũ được.
- Khoá ký: `~/.caiwin/khoa-cap-nhat.pem` trên máy phát hành, không vào repo. Mất khoá thì phải phát hành bản mới với khoá mới và người dùng tải tay một lần. Lộ khoá cũng làm như vậy.
- Thay file bằng đổi tên trong thư mục `cap-nhat` cùng ổ, vì Windows không cho ghi đè file đang chạy. `caiwin.exe` thay sau cùng; có dấu `dang-thay` thì lần mở sau trả lại bản cũ.
- Không cập nhật khi đang chờ khởi động lại để cài: các file đã chuẩn bị phải cùng bản build. Bản nằm trong `ProgramData\CaiWin` không tự cập nhật.
- Thư mục không ghi được (USB khoá ghi) thì chỉ báo có bản mới.
- File zip dùng thư mục chung tên `caiwin`, để cập nhật xong tên thư mục không sai phiên bản.
- Thử với máy chủ riêng: đặt `CAIWIN_CAPNHAT` là địa chỉ thay cho trang Releases. Chữ ký vẫn bị kiểm.
