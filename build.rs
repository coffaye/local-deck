use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/localdeck.rc");
    println!("cargo:rerun-if-changed=assets/LocalDeck.ico");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let res_obj = out_dir.join("localdeck_res.o");

    let status = Command::new("windres")
        .args(["assets/localdeck.rc", "-O", "coff", "-o"])
        .arg(&res_obj)
        .status();

    if let Ok(s) = status {
        if s.success() {
            println!("cargo:rustc-link-arg={}", res_obj.display());
        }
    }
}
