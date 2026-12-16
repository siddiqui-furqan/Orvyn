use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/branding/orvyn.rc");
    println!("cargo:rerun-if-changed=assets/branding/orvyn.manifest");
    println!("cargo:rerun-if-changed=assets/branding/Orvyn-Brand-Assets/Windows/orvyn.ico");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR set"));
    let obj_path = out_dir.join("orvyn_res.o");

    let status = Command::new("windres")
        .args([
            "assets/branding/orvyn.rc",
            "-O",
            "coff",
            "-o",
            obj_path.to_str().expect("valid utf-8 path"),
        ])
        .status()
        .expect("failed to invoke windres");

    assert!(status.success(), "windres failed with status {status}");
    println!("cargo:rustc-link-arg={}", obj_path.display());
}
