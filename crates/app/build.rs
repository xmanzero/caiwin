fn main() {
    slint_build::compile("ui/app.slint").expect("biên dịch giao diện Slint");
    // Đọc đĩa và bcdedit cần quyền quản trị: Windows hỏi UAC ngay khi mở.
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'");
}
