use super::*;
use clap::Parser;
use serde_json::{json, Value};
use std::os::unix::fs::symlink;
use tempfile::TempDir;

#[derive(Parser)]
struct Cli {
    #[command(flatten)]
    args: PluginArgs,
}

struct Fixture {
    _temp: TempDir,
    root: PathBuf,
    library: PathBuf,
    backups: PathBuf,
}

impl Fixture {
    fn new() -> Result<Self> {
        let temp = tempfile::tempdir()?;
        let parent = temp.path().canonicalize()?;
        let root = parent.join("project");
        let library = parent.join("library");
        let backups = parent.join("backups");
        fs::create_dir_all(root.join("src"))?;
        fs::create_dir(root.join("plugins"))?;
        fs::create_dir(&library)?;
        fs::write(root.join("src/lib.rs"), "")?;
        fs::write(root.join("pear-project.json"), r#"{"format":2}"#)?;
        fs::write(
            root.join("Cargo.toml"),
            r#"[package]
name = "demo"
version = "0.1.0"
edition = "2021"

[dependencies]
# BEGIN Pear dependencies
# END Pear dependencies

[workspace]
"#,
        )?;
        Ok(Self {
            _temp: temp,
            root,
            library,
            backups,
        })
    }

    fn plugin(&self, id: &str, options: &str) -> Result<PathBuf> {
        let path = self.library.join(id);
        fs::create_dir_all(path.join("src"))?;
        fs::write(path.join("src/mod.rs"), "// demo")?;
        fs::write(
            path.join("plugin.toml"),
            format!("[plugin]\nid = \"{id}\"\nname = \"{id}\"\nversion = \"1\"\n{options}"),
        )?;
        Ok(path)
    }

    fn run(&self, args: &[&str]) -> Result<()> {
        let cli = Cli::try_parse_from(std::iter::once("plugin").chain(args.iter().copied()))?;
        run(cli.args, &self.root, &self.library)
    }

    fn enabled(&self) -> Result<BTreeSet<String>> {
        let folder = self.root.join("plugins");
        enabled(&folder, &discover(&folder)?)
    }

    fn snapshot(&self) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
        let mut files = BTreeMap::new();
        for entry in WalkDir::new(&self.root) {
            let entry = entry?;
            if entry.file_type().is_file() {
                files.insert(entry.path().strip_prefix(&self.root)?.into(), fs::read(entry.path())?);
            }
        }
        Ok(files)
    }
}

#[test]
fn layers_preserve_registration_order_and_transitive_defaults() -> Result<()> {
    let f = Fixture::new()?;
    f.plugin("z-base", "")?;
    f.plugin("a", "default_enabled = true\n[dependencies]\nrequired = ['z-base']")?;
    f.plugin("c", "default_enabled = true\n[dependencies]\nrequired = ['a']")?;
    f.plugin(
        "mail",
        "default_enabled = true\n[dependencies]\noptional = ['a', 'missing']\n[local]\nservice='mailbox'",
    )?;
    let catalog = discover(&f.library)?;
    assert_eq!(catalog["mail"].local_service.as_deref(), Some("mailbox"));
    assert!(serde_json::to_value(&catalog["mail"])?.get("local_service").is_none());
    assert_eq!(order(&catalog)?, ["z-base", "a", "c", "mail"]);
    assert_eq!(defaults(&catalog)?, BTreeSet::from(["mail".into()]));
    assert!(validate(&catalog, &BTreeSet::from(["a".into()])).is_err());
    assert!(validate(&catalog, &BTreeSet::from(["mail".into()])).is_ok());
    let file = f.library.join("z-base/plugin.toml");
    fs::write(&file, fs::read_to_string(&file)? + "[dependencies]\noptional = ['c']")?;
    assert!(discover(&f.library).unwrap_err().to_string().contains("循环"));
    Ok(())
}

#[test]
fn rejects_invalid_metadata_and_duplicate_ids() -> Result<()> {
    let f = Fixture::new()?;
    let note = f.plugin("my-note", "")?;
    let file = note.join("plugin.toml");
    let original = fs::read_to_string(&file)?;
    for extra in [
        "default_enabled='true'",
        "[local]\nservice = false",
        "[dependencies]\nrequired=['a']\noptional=['a']",
        "[dependencies]\nbad=[]",
        "[cargo.dependencies]\nfoo={version='1',path='../outside'}",
        "[cargo.dependencies]\nfoo={version='1',features='invalid'}",
        "[cargo.dependencies]\n'bad key'='1'",
    ] {
        fs::write(&file, format!("{original}\n{extra}"))?;
        assert!(discover(&f.library).is_err(), "{extra}");
    }
    fs::write(&file, original)?;
    f.plugin("MY_NOTE", "")?;
    assert!(discover(&f.library).unwrap_err().to_string().contains("冲突"));
    Ok(())
}

#[test]
fn cargo_specs_allow_equivalence_and_reject_conflicts() -> Result<()> {
    let f = Fixture::new()?;
    f.plugin(
        "first",
        "[cargo.dependencies]\nurl = {version='2', default-features=true}\npng='0.18'",
    )?;
    let input = "[dependencies]\nurl = \"2\"\n# BEGIN Pear dependencies\n# END Pear dependencies\n";
    let output = manifest(input, &discover(&f.library)?)?;
    assert_eq!(output.matches("url").count(), 1);
    assert!(output.contains("png = \"0.18\""));
    f.plugin("second", "[cargo.dependencies]\npng='0.19'")?;
    assert!(manifest(input, &discover(&f.library)?).is_err());
    Ok(())
}

#[test]
fn install_enable_disable_uninstall_and_partial_repair() -> Result<()> {
    let f = Fixture::new()?;
    let log = f.plugin("log", "default_enabled=true")?;
    f.plugin("consumer", "[dependencies]\nrequired=['log']")?;
    assert!(f.run(&["install", "consumer"]).is_err());
    f.run(&["install", "log"])?;
    f.run(&["install", "consumer"])?;
    assert!(f.enabled()?.is_empty());
    assert!(f.run(&["enable", "consumer"]).is_err());
    f.run(&["enable", "log"])?;
    f.run(&["enable", "consumer"])?;
    let active = f.snapshot()?;
    assert!(f.run(&["disable", "log"]).is_err());
    assert!(f.run(&["uninstall", "log"]).is_err());
    assert_eq!(active, f.snapshot()?);
    f.run(&["disable", "consumer"])?;
    assert!(f.run(&["uninstall", "log"]).is_err());
    f.run(&["uninstall", "consumer", "--backup-dir", f.backups.to_str().unwrap()])?;
    f.run(&["uninstall", "log", "--backup-dir", f.backups.to_str().unwrap()])?;
    f.run(&["make", "article"])?;
    let manifest = f.root.join("plugins/article/plugin.toml");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest)?.replace("required = []", "required = [\"log\"]"),
    )?;
    let before = f.snapshot()?;
    assert!(f.run(&["install", "log"]).unwrap_err().to_string().contains("--enable"));
    assert_eq!(before, f.snapshot()?);
    f.run(&["install", "--path", log.to_str().unwrap(), "--enable"])?;
    assert_eq!(f.enabled()?, BTreeSet::from(["article".into(), "log".into()]));
    Ok(())
}

#[test]
fn refuses_untrusted_paths_nested_links_and_bad_configuration() -> Result<()> {
    let f = Fixture::new()?;
    let plugin = f.plugin("demo", "")?;
    symlink(&plugin, f.library.join("link"))?;
    assert!(discover(&f.library).is_err());
    fs::remove_file(f.library.join("link"))?;
    let link = f.root.join("demo");
    symlink(&plugin, &link)?;
    assert!(f.run(&["install", "--path", &format!("{}/", link.display())]).is_err());
    assert!(!f.root.join("plugins/demo").exists());
    symlink(f.root.join("missing"), plugin.join("src/escape"))?;
    assert!(f.run(&["install", "--path", plugin.to_str().unwrap()]).is_err());
    assert!(f.run(&["make", "../escape"]).is_err());
    for bad in ["{}", "[1]", "[\"x\",\"x\"]", "[\"unknown\"]"] {
        fs::write(f.root.join("plugins/enabled.json"), bad)?;
        assert!(f.enabled().is_err(), "{bad}");
    }
    let state = f.root.join("plugins/enabled.json");
    fs::remove_file(&state)?;
    symlink(&plugin, &state)?;
    assert!(f.run(&["make", "demo"]).is_err());
    Ok(())
}

#[test]
fn development_refresh_keeps_the_last_successful_copy_on_sync_failure() -> Result<()> {
    let f = Fixture::new()?;
    standalone::init(&f.library, "article", super::Kind::Plugin, "admin")?;
    let src = f.library.join("article");
    let plugin = read_source(&src)?;
    let folder = f.root.join("plugins");
    let view = "resources/views/plugins/article/index.html";
    let reload = || standalone::refresh(&f.root, &folder, &plugin);
    reload()?;
    assert!(f.enabled()?.contains("article"));
    fs::write(src.join(view), "second")?;
    reload()?;
    assert_eq!(fs::read_to_string(f.root.join(view))?, "second");
    let before = f.snapshot()?;
    fs::write(src.join(view), "third")?;
    fs::write(src.join("permissions/menu.json"), "{}")?;
    assert!(reload().is_err());
    assert!(archive::build(&src).is_err());
    assert_eq!(f.snapshot()?, before);
    assert_eq!(fs::read_to_string(src.join(view))?, "third");
    Ok(())
}

#[test]
fn legacy_directory_install_keeps_custom_assets_and_ignores_the_dev_host() -> Result<()> {
    let f = Fixture::new()?;
    let src = f.plugin("legacy", "")?;
    for dir in ["storage", "dist", ".pear-dev"] {
        fs::create_dir(src.join(dir))?;
        fs::write(src.join(dir).join("custom"), dir)?;
    }
    f.run(&["install", "--path", src.to_str().unwrap()])?;
    let installed = f.root.join("plugins/legacy");
    assert!(!installed.join(".pear-dev").exists());
    assert_eq!(fs::read_to_string(installed.join("dist/custom"))?, "dist");
    assert_eq!(fs::read_to_string(installed.join("storage/custom"))?, "storage");
    Ok(())
}

#[test]
fn edits_are_protected_and_backup_can_be_reinstalled() -> Result<()> {
    let f = Fixture::new()?;
    f.run(&["make", "article"])?;
    let view = f.root.join("resources/views/plugins/article/index.html");
    let source = f
        .root
        .join("plugins/article/resources/views/plugins/article/index.html");
    assert!(fs::read_to_string(f.root.join("plugins/mod.rs"))?.contains("article/src/mod.rs"));
    assert!(fs::read_to_string(f.root.join("Cargo.lock"))?.contains("demo"));
    assert!(f
        .run(&["uninstall", "article", "--backup-dir", f.root.to_str().unwrap()])
        .is_err());
    fs::write(&view, "local edits")?;
    let before = f.snapshot()?;
    assert!(f
        .run(&["uninstall", "article", "--backup-dir", f.backups.to_str().unwrap()])
        .is_err());
    assert_eq!(before, f.snapshot()?);
    fs::write(&view, fs::read(&source)?)?;
    fs::write(&source, "amended plugin")?;
    f.run(&["sync"])?;
    assert_eq!(fs::read_to_string(&view)?, "amended plugin");
    f.run(&["uninstall", "article", "--backup-dir", f.backups.to_str().unwrap()])?;
    assert!(!view.exists());
    let backup = fs::read_dir(&f.backups)?
        .filter_map(|e| Some(e.ok()?.path().join("article")))
        .find(|p| {
            fs::read_to_string(p.join("resources/views/plugins/article/index.html"))
                .as_deref()
                .ok()
                == Some("amended plugin")
        })
        .unwrap();
    f.run(&["install", "--path", backup.to_str().unwrap()])?;
    assert_eq!(fs::read_to_string(&view)?, "amended plugin");
    assert!(f.enabled()?.is_empty());
    Ok(())
}

#[test]
fn bad_cargo_project_rolls_back_all_files() -> Result<()> {
    let f = Fixture::new()?;
    f.run(&["make", "article"])?;
    let manifest = f.root.join("Cargo.toml");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest)?.replace("name = \"demo\"", "name = \"bad package name\""),
    )?;
    let before = f.snapshot()?;
    assert!(f.run(&["make", "example"]).unwrap_err().to_string().contains("锁文件"));
    assert_eq!(f.snapshot()?, before);
    assert!(f
        .run(&["uninstall", "article", "--backup-dir", f.backups.to_str().unwrap()])
        .is_err());
    assert_eq!(f.snapshot()?, before);
    Ok(())
}

#[test]
fn tampering_cannot_redirect_publication_or_clobber_managed_dependencies() -> Result<()> {
    let f = Fixture::new()?;
    f.run(&["make", "article"])?;
    let marker = f.root.join("pear-project.json");
    let mut state: Value = serde_json::from_slice(&fs::read(&marker)?)?;
    for path in [
        "../outside",
        "public/static/../../Cargo.toml",
        "Cargo.toml",
        "pear-project.json",
    ] {
        state["files"][path] = json!("forged");
        fs::write(&marker, serde_json::to_vec(&state)?)?;
        let before = f.snapshot()?;
        assert!(sync(&f.root).is_err());
        assert_eq!(f.snapshot()?, before);
        state["files"].as_object_mut().unwrap().remove(path);
    }
    fs::write(&marker, serde_json::to_vec(&state)?)?;
    let folder = f.root.join("resources");
    fs::rename(&folder, f.root.join("saved"))?;
    symlink(&f.library, &folder)?;
    assert!(sync(&f.root).is_err());
    assert!(!f.library.join("views").exists());
    fs::remove_file(&folder)?;
    fs::rename(f.root.join("saved"), folder)?;
    let manifest = f.root.join("Cargo.toml");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest)?.replace("# END", "fake='0.1'\n# END"),
    )?;
    let before = f.snapshot()?;
    assert!(sync(&f.root).unwrap_err().to_string().contains("依赖区"));
    assert_eq!(f.snapshot()?, before);
    Ok(())
}

#[test]
fn published_assets_and_migrations_are_limited_and_unique() -> Result<()> {
    let f = Fixture::new()?;
    for key in ["one", "two"] {
        let plugin = f.plugin(key, "")?;
        let folder = plugin.join("public/static/custom");
        fs::create_dir_all(&folder)?;
        for name in [".env", ".env.local", ".env.example", "shared.js"] {
            fs::write(folder.join(name), "shared")?;
        }
    }
    let catalog = discover(&f.library)?;
    let files = registration::render(&catalog)?;
    assert_eq!(files.len(), 3);
    assert_eq!(files["public/static/custom/shared.js"], b"shared");
    let file = f.library.join("one/public/static/custom/shared.js");
    fs::write(&file, "conflict")?;
    assert!(registration::render(&catalog).is_err());
    fs::write(&file, "shared")?;
    for key in ["one", "two"] {
        let folder = f.library.join(key).join("database/migrations");
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("2026_12_22_000001_duplicate.sql"), "")?;
    }
    assert!(registration::render(&catalog).unwrap_err().to_string().contains("重名"));
    Ok(())
}

#[test]
fn make_detects_reserved_routes_and_concurrent_mutation() -> Result<()> {
    let f = Fixture::new()?;
    fs::create_dir_all(f.root.join("resources/pear"))?;
    fs::write(
        f.root.join("resources/pear/seed.json"),
        r#"{"powers":[{"url":"/system/user/"},{"code":"system:gift:main"}]}"#,
    )?;
    for name in ["user", "gift"] {
        assert!(f.run(&["make", name]).unwrap_err().to_string().contains("同名"));
    }
    let lock = fs::File::open(f.root.join("plugins"))?;
    fs2::FileExt::lock_exclusive(&lock)?;
    assert!(f
        .run(&["make", "article"])
        .unwrap_err()
        .to_string()
        .contains("正在处理"));
    Ok(())
}

#[test]
fn existing_department_routes_prevent_duplicate_installation() -> Result<()> {
    let f = Fixture::new()?;
    let plugin = f.plugin("dept", "default_enabled=true")?;
    let access = f.root.join("src/http/handlers/pear_access");
    fs::create_dir_all(&access)?;
    fs::write(access.join("departments.rs"), "// existing routes")?;
    let before = f.snapshot()?;
    let err = f.run(&["install", "dept", "--enable"]).unwrap_err();
    assert!(err.to_string().contains("已内置部门管理"));
    let err = f.run(&["install", "--path", plugin.to_str().unwrap()]).unwrap_err();
    assert!(err.to_string().contains("已内置部门管理"));
    assert_eq!(f.snapshot()?, before);
    Ok(())
}

#[test]
#[cfg(pear_checkout)]
fn checkout_matches_v2_registration() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let catalog = discover(&root.join("plugins"))?;
    // The checkout also installs the standalone app store, outside the built-in set.
    assert_eq!(catalog.len(), 10);
    assert!(catalog.contains_key("appStore"));
    assert!(!catalog.contains_key("photo"));
    assert!(catalog.contains_key("marketplace"));
    let original = fs::read_to_string(root.join("Cargo.toml"))?;
    assert_eq!(manifest(&original, &catalog)?, original);
    let output = registration::render(&catalog)?;
    let state: Value = serde_json::from_slice(&fs::read(root.join("pear-project.json"))?)?;
    assert_eq!(output.len(), state["files"].as_object().unwrap().len());
    for (path, data) in output {
        use sha2::Digest;
        assert_eq!(
            hex::encode(sha2::Sha256::digest(&data)),
            state["files"][&path],
            "{path}"
        );
        assert!(fs::read(root.join(&path))? == data, "{path}");
    }
    Ok(())
}

#[test]
#[cfg(pear_checkout)]
fn all_512_selections_match_generated_sources() -> Result<()> {
    let library = crate::templates::load(true)?;
    let catalog = discover(&library.path().join("plugins"))?;
    assert_eq!(catalog.len(), 9);
    assert!(!catalog.contains_key("appStore"));
    assert!(!catalog.contains_key("photo"));
    let original = fs::read_to_string(library.path().join("core/Cargo.toml"))?;
    let mut assets = BTreeMap::new();
    let mut sources = BTreeMap::new();
    for (id, plugin) in &catalog {
        let mut published = BTreeMap::new();
        let mut references = BTreeSet::new();
        for item in WalkDir::new(&plugin.path) {
            let item = item?;
            if !item.file_type().is_file() {
                continue;
            }
            let file = item.path().strip_prefix(&plugin.path)?;
            if file.starts_with("resources/views") || file.starts_with("public/static") {
                published.insert(file.to_str().unwrap().to_owned(), fs::read(item.path())?);
            } else if (file.parent() == Some(Path::new("tests")) && file.extension().is_some_and(|ext| ext == "rs"))
                || file.starts_with("database/migrations")
                || file == Path::new("permissions/menu.json")
            {
                references.insert(format!("{id}/{}", file.display()));
            }
        }
        assets.insert(id, published);
        sources.insert(id, references);
    }
    let mut valid = 0;
    for mask in 0..(1 << catalog.len()) {
        let subset: Catalog = catalog
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, (id, plugin))| (id.clone(), plugin.clone()))
            .collect();
        let has = |id: &str| subset.contains_key(id);
        let selected = subset.keys().cloned().collect();
        if has("realip") && !has("log") {
            assert!(validate(&catalog, &selected).unwrap_err().to_string().contains("log"));
            continue;
        }
        validate(&catalog, &selected)?;
        valid += 1;
        let output = registration::render(&subset)?;
        let registry = std::str::from_utf8(&output["plugins/mod.rs"])?;
        let tests = std::str::from_utf8(&output["tests/pear_packages.rs"])?;
        let migrations = output
            .iter()
            .filter(|(path, _)| path.starts_with("database/migrations/"))
            .map(|(_, body)| std::str::from_utf8(body).unwrap())
            .collect::<String>();
        let mut expected = BTreeMap::new();
        for id in catalog.keys() {
            if has(id) {
                expected.extend(assets[id].iter());
            }
            assert_eq!(registry.contains(&format!("id: \"{id}\"")), has(id));
            assert_eq!(registry.contains(&format!("path = \"{id}/src/mod.rs\"")), has(id));
            for reference in &sources[id] {
                let body = if reference.ends_with(".rs") { tests } else { &migrations };
                assert_eq!(body.contains(reference), has(id), "{reference}");
            }
        }
        let published: BTreeMap<_, _> = output
            .iter()
            .filter(|(p, _)| p.starts_with("public/") || p.starts_with("resources/"))
            .collect();
        assert!(published == expected, "unexpected published assets for {selected:?}");
        assert!(!registry.contains("plugins.photo.profile_script"));
        assert_eq!(registry.contains("plugins.log.profile_panel"), has("log"));
        if has("mail") && has("log") {
            assert!(registry.find("log/src/mod.rs") < registry.find("mail/src/mod.rs"));
        }
        let cargo: toml::Table = toml::from_str(&manifest(&original, &subset)?)?;
        for dependency in ["xmlparser", "kamadak-exif"] {
            assert!(cargo["dependencies"].get(dependency).is_none());
        }
        for (dependency, plugin) in [("lettre", "mail"), ("libc", "monitor"), ("sysinfo", "monitor")] {
            assert_eq!(cargo["dependencies"].get(dependency).is_some(), has(plugin));
        }
        assert_eq!(
            published
                .keys()
                .any(|name| name.starts_with("resources/views/system/dept/")),
            has("dept")
        );
    }
    assert_eq!(valid, 384);
    Ok(())
}

#[test]
fn old_plugin_menu_cannot_claim_theme_management_permissions() -> Result<()> {
    let fixture = Fixture::new()?;
    fs::write(fixture.root.join("src/theme_store.rs"), "")?;
    let plugin = fixture.plugin("legacy", "")?;
    fs::create_dir(plugin.join("permissions"))?;
    for power in [
        json!({"code":"system:theme:apply"}),
        json!({"url":"/system/theme/"}),
        json!({"url":"/frontend/theme"}),
        json!({"url":"/frontend/theme?from=plugin"}),
        json!({"url":"/frontend/theme/current.js#preview"}),
    ] {
        fs::write(
            plugin.join("permissions/menu.json"),
            json!({"powers":[power]}).to_string(),
        )?;
        let error = fixture.run(&["install", "legacy"]).unwrap_err();
        assert!(format!("{error:#}").contains("占用系统主题"), "{error:#}");
        assert!(!fixture.root.join("plugins/legacy").exists());
    }
    Ok(())
}

#[test]
fn plugin_menu_cannot_claim_account_access_grants() -> Result<()> {
    let fixture = Fixture::new()?;
    let handlers = fixture.root.join("src/http/handlers");
    fs::create_dir_all(&handlers)?;
    fs::write(handlers.join("account_access.rs"), "")?;
    let plugin = fixture.plugin("legacy", "")?;
    fs::create_dir(plugin.join("permissions"))?;
    for power in [
        json!({"code":"system:user:access:grant"}),
        json!({"url":"/system/user/access?from=plugin"}),
        json!({"url":"/system/user/access/data"}),
    ] {
        fs::write(
            plugin.join("permissions/menu.json"),
            json!({"powers":[power]}).to_string(),
        )?;
        let error = fixture.run(&["install", "legacy"]).unwrap_err();
        assert!(format!("{error:#}").contains("占用用户访问权限"), "{error:#}");
        assert!(!fixture.root.join("plugins/legacy").exists());
    }
    Ok(())
}
