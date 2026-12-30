use caiwin_winsys::machine::*;
fn main() { println!("{} | {} | {} GB | {} | sb={:?} vmd={} key={}", computer_name(), cpu(), ram_gb(), gpu(), secure_boot(), has_vmd(), has_oem_key()); }
