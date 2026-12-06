fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.get(1).map(|s| s == "--ns-helper").unwrap_or(false) { warule_launcher_lib::ns_helper(a[2..].to_vec()); }
    warule_launcher_lib::run()
}
