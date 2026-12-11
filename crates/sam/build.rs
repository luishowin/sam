//! Compiles the panel's own icons into the binary, so they need no
//! install step and work the same from `cargo run`.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("sam.gresource");
    println!("cargo:rerun-if-changed=resources");
    let status = Command::new("glib-compile-resources")
        .arg("--sourcedir=resources")
        .arg(format!("--target={}", out.display()))
        .arg("resources/sam.gresource.xml")
        .status()
        .expect("glib-compile-resources (from glib2-devel) is needed to build Sam");
    assert!(status.success(), "glib-compile-resources failed");
}
