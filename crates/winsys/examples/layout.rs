//! In phân vùng dạng job.json. Chỉ đọc. Cần quyền admin.
fn main() {
    for p in caiwin_winsys::disk::partitions() {
        println!("Disk {} {:?} -> {:?}", p.disk_number, p.reference, caiwin_winsys::volume::find(&p));
    }
}
