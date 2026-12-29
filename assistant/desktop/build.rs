//! Packs the assistant and DeskDive into this one program. RSP_PARTS names the folder they were built into; without it
//! the program is only good for working on its window.
use flate2::{Compression, write::DeflateEncoder};
use std::{env, fs, io::Write, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=RSP_PARTS");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let from = env::var_os("RSP_PARTS").map(PathBuf::from);
    for name in ["deskdive-assistant.exe", "deskdive.exe"] {
        let mut z = DeflateEncoder::new(vec![], Compression::best());
        if let Some(dir) = &from {
            let file = dir.join(name);
            println!("cargo:rerun-if-changed={}", file.display());
            z.write_all(&fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))).unwrap();
        }
        fs::write(out.join(format!("{name}.z")), z.finish().unwrap()).unwrap();
    }
    println!("cargo:rerun-if-changed=icon.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("icon.ico").set("ProductName", "RSP").set("FileDescription", "RSP");
    r.compile().unwrap();
}
