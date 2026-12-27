// A checkout embeds its allowlisted assets. The crates.io package has no parent project.
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn main() -> std::io::Result<()> {
    println!("cargo:rustc-check-cfg=cfg(pear_checkout)");
    println!("cargo:rustc-env=PEAR_TARGET={}", std::env::var("TARGET").unwrap());
    println!("cargo:rerun-if-changed=scaffold/templates.sha256");
    println!("cargo:rerun-if-env-changed=PEAR_THIN_BUILD");
    println!("cargo:rerun-if-env-changed=PEAR_DEFAULT_MARKETPLACE_URL");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("templates.zip");
    let file = File::create(out)?;
    // Never include files from an unrelated workspace when Cargo unpacks a crate.
    let root = fs::canonicalize("..")?;
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        || std::env::var_os("PEAR_THIN_BUILD").is_some()
        || !root.join("pear-project.json").is_file()
        || !root.join("tools/cargo/main.rs").is_file()
        || root.join("tools") != fs::canonicalize(".")?
    {
        return Ok(());
    }
    println!("cargo:rustc-cfg=pear_checkout");
    let mut archive = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_level(Some(1));
    for line in include_str!("../scaffold/templates.sha256").lines() {
        let (_, name) = line.split_once("  ").expect("invalid template manifest");
        let path = root.join(name);
        assert!(
            path.is_file() && path.canonicalize()? == path && path.starts_with(&root),
            "invalid template: {name}"
        );
        println!("cargo:rerun-if-changed=../{name}");
        archive.start_file(name, options)?;
        archive.write_all(&fs::read(path)?)?;
    }
    archive.finish()?;
    Ok(())
}
