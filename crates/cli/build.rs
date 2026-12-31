fn main() {
    // Tên và phiên bản trong thuộc tính file, và trong hộp hỏi quyền quản trị.
    let mut r = winresource::WindowsResource::new();
    r.set("ProductName", "caiwin.net").set("FileDescription", "caiwin.net (dòng lệnh)").set("LegalCopyright", "MIT License").set_language(0x042A);
    r.compile().expect("ghi thông tin phiên bản");
}
