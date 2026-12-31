fn main() {
    slint_build::compile("ui/app.slint").expect("biên dịch giao diện Slint");
    // Tên và phiên bản trong thuộc tính file, và trong hộp hỏi quyền quản trị.
    let mut r = winresource::WindowsResource::new();
    r.set("ProductName", "caiwin.net").set("FileDescription", "caiwin.net").set("LegalCopyright", "MIT License").set_language(0x042A);
    r.compile().expect("ghi thông tin phiên bản");
    // Đọc đĩa và bcdedit cần quyền quản trị: Windows hỏi UAC ngay khi mở.
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'");
}
