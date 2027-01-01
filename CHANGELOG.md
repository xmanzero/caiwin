# Nhật ký phiên bản

Số phiên bản: `0.1.1` là sửa lỗi, `0.2.0` là thêm chức năng. Mỗi bản phát hành phải có một mục ở đây.

## 0.4.0

- **Sao lưu ngay trong WinPE:** lấy Desktop, Documents, Downloads, ảnh, nhạc, video, Zalo, Chrome và driver từ Windows cũ, kể cả khi Windows đó không khởi động được. Dùng riêng để cứu dữ liệu, hoặc bật "Sao lưu trước khi xoá" để cài xong tự khôi phục.
- Sao lưu chỉ tự bật khi nơi sắp cài có Windows cũ. Cài lên ổ trắng thì không sao lưu gì, dữ liệu ở ổ kia giữ nguyên.
- Chọn được tài khoản chính. Tài khoản khác, thư mục lạ ở gốc ổ (ví dụ `C:\KeToan`) và các thư mục khác của tài khoản chỉ sao lưu, không tự chép lại.
- Ổ C: cũ đang khoá BitLocker: nhập mã khôi phục 48 số để đọc dữ liệu.
- Có file không đọc được thì dừng trước khi xoá, hiện danh sách, người cài phải đồng ý mới cài tiếp.
- Trong WinPE, kiểu "Cài vào một phân vùng" chọn được cả ổ cứng trắng chưa chia phân vùng. Kiểu "Cài lên cả ổ" chọn được ổ đang có Windows cũ kể cả khi bộ cài nằm trên ổ đó: phần mềm báo cần chuyển bộ cài đi đâu thay vì khoá ổ.
- Cài xong trong WinPE, máy tự vào Windows mới dù ổ khác vẫn còn Windows cũ (máy UEFI).
- Sửa lỗi không tạo được file khởi động khi cài Windows 10 bằng bộ WinPE đời mới trên máy bật Secure Boot.
- **Tự cập nhật:** mở lên mà có bản mới thì hỏi, đồng ý thì tự tải, kiểm chữ ký, thay file rồi mở lại. Kho phần mềm giữ nguyên. Không có mạng thì bỏ qua.
- Khi khôi phục, chờ ổ chứa bản sao lưu tới 3 phút thay vì 1 phút.

## 0.3.0

- **Cài thẳng trong WinPE:** mở caiwin.net từ USB hoặc ổ cứng di động khi máy đang ở WinPE thì cài luôn, không cần chỗ trống trên ổ cũ, không phải khởi động lại giữa chừng. Chọn "Cài vào một phân vùng" (giữ các ổ còn lại) hoặc "Cài lên cả ổ". Xong thì máy tự khởi động lại.
- Trong WinPE, driver được lấy từ Windows cũ trước khi xoá.
- Trong WinPE, dùng được cả file install.wim, install.esd lấy riêng ra. Tab Sao lưu tạm ẩn.

## 0.2.0

- **Cài lên ổ khác:** cài Windows lên một ổ cứng thứ hai ngay trong Windows đang chạy, không phải khởi động lại, rồi tháo ổ lắp sang máy khác. Chọn được máy nhận ổ là UEFI hay BIOS đời cũ. Phần mềm và tuỳ chỉnh được làm ở máy nhận ổ.
- Đầu tab Cài Windows có hai kiểu: "Cài lại máy này" và "Cài lên ổ khác".

## 0.1.0

Bản phát hành đầu tiên.

- Cài lại Windows không cần USB, từ file ISO, ESD hoặc tải thẳng từ Microsoft: Windows 11 26H2, 25H2, 24H2, 23H2, Windows 10 22H2.
- Nạp lại driver, tạo ổ cài đặt cho máy chỉ có ổ C:, giữ nguyên ký tự ổ, xử lý BitLocker.
- Sao lưu và khôi phục dữ liệu người dùng, Zalo PC, Chrome.
- Cài phần mềm, Office theo từng ứng dụng, tuỳ chỉnh Windows, gỡ ứng dụng rác.
