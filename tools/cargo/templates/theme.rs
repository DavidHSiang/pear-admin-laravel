//! Apply a reviewed, content-addressed delta to the immutable snapshot. A source
//! checkout already contains those changes, and must match the same final digest.
use super::{department, edit, entries};
use anyhow::{ensure, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Deserialize)]
pub(super) struct Delta {
    pub sha256: String,
    changes: Vec<(usize, usize, String)>,
}

pub(super) fn changes() -> Result<BTreeMap<String, Delta>> {
    Ok(serde_json::from_str(include_str!("theme.delta"))?)
}

pub(super) fn install(root: &Path, overlay: BTreeMap<String, Delta>, checkout: bool, all: bool) -> Result<()> {
    let core = &root.join("core");
    for (name, delta) in overlay {
        let plugin = name.starts_with("plugins/");
        if !plugin && !all && !department::source(&name) {
            continue;
        }
        ensure!(Path::new(&name)
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_))));
        let path = if plugin { root } else { core }.join(&name);
        let existing = entries().any(|(_, file)| file == name);
        if checkout && existing {
            continue;
        }
        let base = if existing {
            fs::read_to_string(&path)?
        } else {
            String::new()
        };
        let mut lines: Vec<&str> = base.split_inclusive('\n').collect();
        for (start, count, insert) in delta.changes.iter().rev() {
            ensure!(
                *start <= lines.len() && *count <= lines.len() - start,
                "模板增量不匹配 {name}"
            );
            lines.splice(*start..*start + count, [insert.as_str()]);
        }
        let content = lines.concat();
        ensure!(
            hex::encode(Sha256::digest(&content)) == delta.sha256,
            "模板校验失败 {name}"
        );
        #[cfg(all(test, pear_checkout))]
        if !existing {
            ensure!(
                fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(&name))? == content,
                "请重新同步模板 {name}"
            );
        }
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, content)?;
    }
    if all {
        for (name, source) in [
            ("theme_package", include_str!("../theme_package.rs")),
            ("theme_store", include_str!("../theme_store.rs")),
            ("theme_catalog", include_str!("../theme_catalog.rs")),
        ] {
            fs::write(core.join(format!("src/{name}.rs")), source)?;
        }
        edit(
            core,
            "src/lib.rs",
            &[
                ("#[path = \"../tools/cargo/theme_package.rs\"]\n", "", 1),
                ("#[path = \"../tools/cargo/theme_catalog.rs\"]\n", "", 1),
            ],
        )?;
        fs::write(
            core.join("resources/views/system/theme/preview.js"),
            include_str!("../plugins/theme-preview.js"),
        )?;
        edit(
            core,
            "src/http/handlers/themes.rs",
            &[(
                "../../../tools/cargo/plugins/theme-preview.js",
                "../../../resources/views/system/theme/preview.js",
                1,
            )],
        )?;
    }
    Ok(())
}
