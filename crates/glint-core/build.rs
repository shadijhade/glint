// The modules are written for the `desktop` and `mobile` cfgs; this build is the desktop one.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(desktop)");
    println!("cargo::rustc-check-cfg=cfg(mobile)");
    println!("cargo::rustc-cfg=desktop");
}
