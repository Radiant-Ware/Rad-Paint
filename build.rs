//! Embeds the Windows icon and version resource into the executable.
//!
//! The build script runs on the host, so the target platform is checked through
//! `CARGO_CFG_TARGET_OS`; `cfg!(windows)` would describe the host instead.

fn main() {
    println!("cargo:rerun-if-changed=packaging/rad-paint.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("packaging/rad-paint.ico");
    resource
        .compile()
        .expect("failed to compile the Windows resource script");
}
