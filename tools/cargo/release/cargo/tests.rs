use super::*;
use crate::{release::update_at, VERSION};
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";
const NEXT: &str = "2.100.0";

fn fixture() -> Result<(TempDir, PathBuf)> {
    let temp = tempfile::tempdir()?;
    let exe = temp.path().join("custom root/bin").join(NAME);
    fs::create_dir_all(exe.parent().unwrap())?;
    fs::write(&exe, "original")?;
    Ok((temp, exe))
}

fn manifest(exe: &Path, name: &str, source: &str) -> Result<()> {
    let root = exe.ancestors().nth(2).unwrap();
    fs::write(
        root.join(".crates.toml"),
        format!("[v1]\n\"{name} {VERSION} ({source})\" = [\"{NAME}\"]\n"),
    )?;
    Ok(())
}

fn index(tag: &str) -> Vec<u8> {
    json!({"name": NAME, "vers": tag, "yanked": false})
        .to_string()
        .into_bytes()
}

fn check(exe: &Path, tag: &str, check_only: bool, cargo: &mut Command) -> Result<()> {
    update_at(
        exe,
        check_only,
        || panic!("unexpected GitHub lookup"),
        |url, _| {
            assert_eq!(url, INDEX);
            Ok(index(tag))
        },
        cargo,
    )
}

#[test]
fn detection_is_scoped_to_the_owner_of_the_actual_binary() -> Result<()> {
    let (_temp, exe) = fixture()?;
    let root = exe.ancestors().nth(2).unwrap();
    let tracker = root.join(".crates2.json");
    assert!(detect(&exe)?.is_none());
    fs::write(
        &tracker,
        json!({"installs": {
            (format!("{NAME}-other {VERSION} ({REGISTRY})")): {"bins":["other"]},
            (format!("{NAME} {VERSION} ({REGISTRY})")): {"bins":["different-bin"]}
        }})
        .to_string(),
    )?;
    assert!(detect(&exe)?.is_none());
    fs::write(
        &tracker,
        json!({"installs": {
            (format!("{NAME} {VERSION} ({REGISTRY})")): {"bins":[NAME]}
        }})
        .to_string(),
    )?;
    assert_eq!(detect(&exe)?.unwrap().root, root);
    manifest(&exe, NAME, REGISTRY)?;
    assert_eq!(detect(&exe)?.unwrap().installed, VERSION);
    assert!(detect(&root.join("bin/renamed"))?.is_none());
    assert!(detect(&root.join("other").join(NAME))?.is_none());
    manifest(&exe, NAME, "path+file:///another")?;
    assert!(detect(&exe).is_err());
    fs::remove_file(&tracker)?;
    assert_eq!(detect(&exe)?.unwrap().installed, VERSION);
    manifest(&exe, "another-package", REGISTRY)?;
    assert!(detect(&exe).is_err());
    manifest(&exe, NAME, "registry+https://other.invalid")?;
    assert!(detect(&exe).is_err());
    fs::write(root.join(".crates.toml"), "invalid")?;
    assert!(detect(&exe).is_err());
    Ok(())
}

#[test]
fn selects_highest_stable_non_yanked_crate_even_out_of_order() -> Result<()> {
    let data = [
        index("2.10.3"),
        index("3.0.0-rc.1"),
        json!({"name":NAME,"vers":"3.0.0","yanked":true})
            .to_string()
            .into_bytes(),
        index("2.9.9"),
    ]
    .join(&b'\n');
    assert_eq!(latest(&mut |_, _| Ok(data.clone()))?, "2.10.3");
    for body in [
        index("2.2.0-alpha"),
        b"invalid".to_vec(),
        br#"{"name":"other","vers":"4.0.0","yanked":false}"#.to_vec(),
    ] {
        assert!(latest(&mut |_, _| Ok(body.clone())).is_err());
    }
    Ok(())
}

#[test]
fn read_only_and_failed_cargo_updates_never_fall_back_to_github() -> Result<()> {
    let (temp, exe) = fixture()?;
    manifest(&exe, NAME, REGISTRY)?;
    let mut missing = Command::new(temp.path().join("missing-cargo"));
    check(&exe, NEXT, true, &mut missing)?;
    check(&exe, VERSION, false, &mut missing)?;
    check(&exe, "2.0.5", false, &mut missing)?;
    assert!(missing.get_args().next().is_none());
    assert!(check(&exe, NEXT, false, &mut missing).is_err());
    assert!(check(&exe, NEXT, false, &mut Command::new("/usr/bin/false")).is_err());
    assert!(check(&exe, NEXT, false, &mut Command::new("/usr/bin/true")).is_err());
    assert_eq!(fs::read_to_string(&exe)?, "original");
    assert_eq!(detect(&exe)?.unwrap().installed, VERSION);
    Ok(())
}

#[test]
fn changing_ownership_during_the_lookup_cancels_the_update() -> Result<()> {
    let (_temp, exe) = fixture()?;
    let mut cargo = Command::new("unused-cargo");
    let result = update_at(
        &exe,
        false,
        || {
            manifest(&exe, NAME, REGISTRY)?;
            Ok(NEXT.to_owned())
        },
        |_, _| panic!("unexpected download"),
        &mut cargo,
    );
    assert!(result.unwrap_err().to_string().contains("安装记录已被替换"));
    assert!(cargo.get_args().next().is_none());
    Ok(())
}

#[test]
fn cargo_updates_the_original_custom_root_and_its_tracking_files_offline() -> Result<()> {
    for source in [REGISTRY, "path+file:///tmp/local-source"] {
        upgrade_offline(source)?;
    }
    Ok(())
}

fn upgrade_offline(source: &str) -> Result<()> {
    let (temp, exe) = fixture()?;
    let root = exe.ancestors().nth(2).unwrap();
    let home = temp.path().join("cargo-home");
    fs::create_dir(&home)?;
    let package = temp.path().join("source");
    fs::create_dir_all(package.join("src"))?;
    fs::write(
        package.join("Cargo.toml"),
        format!("[package]\nname='{NAME}'\nversion='{NEXT}'\nedition='2021'\n"),
    )?;
    fs::write(
        package.join("src/main.rs"),
        format!(r#"fn main() {{ std::hint::black_box("\0PEAR-CLI/{TARGET}/{NEXT}\0"); }}"#),
    )?;
    // Exercise Cargo's real tracking and replacement logic with an entirely offline registry.
    let registry = temp.path().join("target/package");
    let status = Command::new(env!("CARGO"))
        .current_dir(&package)
        .env("CARGO_HOME", &home)
        .env("CARGO_TARGET_DIR", temp.path().join("target"))
        .args(["package", "--offline", "--no-verify", "--quiet"])
        .status()?;
    assert!(status.success());
    let checksum = hex::encode(Sha256::digest(fs::read(registry.join(format!("{NAME}-{NEXT}.crate")))?));
    let index_dir = registry.join("index/pe/ar");
    fs::create_dir_all(&index_dir)?;
    fs::write(
        index_dir.join(NAME),
        format!(
            "{}\n",
            json!({
                "name": NAME, "vers": NEXT, "deps": [], "cksum": checksum, "features": {}, "yanked": false
            })
        ),
    )?;
    fs::write(
        home.join("config.toml"),
        "[source.crates-io]\nreplace-with = 'test'\n[source.test]\nlocal-registry = 'target/package'\n",
    )?;
    manifest(&exe, NAME, source)?;
    let mut cargo = Command::new(env!("CARGO"));
    cargo
        .env("CARGO_HOME", &home)
        .env("CARGO_INSTALL_ROOT", temp.path().join("wrong-root"))
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_TARGET_DIR", temp.path().join("target"));
    check(&exe, NEXT, false, &mut cargo)?;
    assert_eq!(detect(&exe)?.unwrap().installed, NEXT);
    for file in [".crates.toml", ".crates2.json"] {
        assert!(fs::read_to_string(root.join(file))?.contains(&format!("{NAME} {NEXT} (registry+")));
    }
    assert!(!temp.path().join("wrong-root/bin").join(NAME).exists());
    Ok(())
}
