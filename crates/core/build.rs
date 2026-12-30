//! Mã bản build: băm toàn bộ mã nguồn, giống nhau ở mọi chương trình build cùng lúc.
use std::{collections::hash_map::DefaultHasher, fs, hash::{Hash, Hasher}, path::{Path, PathBuf}};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() { if e.path().is_dir() { walk(&e.path(), out); } else { out.push(e.path()); } }
}

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let mut files = vec![root.join("Cargo.lock")];
    for d in ["crates", "configs"] { println!("cargo:rerun-if-changed={}", root.join(d).display()); walk(&root.join(d), &mut files); }
    files.sort();
    let mut h = DefaultHasher::new();
    for f in &files { fs::read(f).unwrap_or_default().hash(&mut h); }
    println!("cargo:rustc-env=CAIWIN_BUILD={:016x}", h.finish());
}
