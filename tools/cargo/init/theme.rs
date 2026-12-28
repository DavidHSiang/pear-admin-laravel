//! A theme selection is independent from the source plugin dependency graph.
use crate::{theme_catalog, theme_package, theme_store::Store};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Choice {
    id: String,
    version: String,
    sha256: String,
}

struct Theme {
    bytes: Vec<u8>,
    source: &'static str,
    target: String,
    id: String,
    version: String,
}

impl Theme {
    fn checked(bytes: Vec<u8>, source: &'static str, target: Option<&str>) -> Result<Self> {
        let package = theme_package::parse(&bytes)?;
        let target = target.unwrap_or(&package.target);
        ensure!(
            package.target == "both" || package.target == target,
            "主题 {} 仅支持 {}，无法用于 {target}。",
            package.id,
            package.target
        );
        Ok(Self {
            bytes,
            source,
            target: target.to_owned(),
            id: package.id,
            version: package.version,
        })
    }

    fn from_cli(value: &str, url: Option<&str>, target: Option<&str>) -> Result<Self> {
        if value.ends_with(".zip") {
            let path = Path::new(value);
            ensure!(
                path.is_file() && !path.is_symlink() && path.metadata()?.len() <= 8 * 1024 * 1024,
                "请选择不超过 8 MiB 的本地主题 ZIP 文件"
            );
            return Self::checked(fs::read(path)?, "local", target);
        }
        let catalog = theme_catalog::list(url.context("离线创建请使用本地主题 ZIP 文件")?)?;
        let item = catalog["themes"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|item| item["id"] == value)
            .context("未找到指定主题")?;
        let selection = Choice {
            id: value.into(),
            version: item["version"].as_str().context("缺少主题版本")?.to_owned(),
            sha256: item["sha256"].as_str().context("缺少主题摘要")?.to_owned(),
        };
        Self::market(selection, url, target)
    }

    fn market(choice: Choice, url: Option<&str>, target: Option<&str>) -> Result<Self> {
        let bytes = theme_catalog::download(
            url.context("主题市场已关闭")?,
            &choice.id,
            &choice.version,
            &choice.sha256,
        )?;
        Self::checked(bytes, "marketplace", target)
    }
}

pub(super) struct Bundle(Vec<Theme>);

impl Bundle {
    pub fn from_cli(value: Option<&str>, frontend: Option<&str>, url: Option<&str>) -> Result<Option<Self>> {
        let mut themes = Vec::new();
        if let Some(value) = value.filter(|s| *s != "pear") {
            let target = match frontend {
                Some(other) if other == value => Some("both"),
                Some(_) => Some("admin"),
                None => None,
            };
            themes.push(Theme::from_cli(value, url, target)?);
        }
        if let Some(frontend) = frontend.filter(|s| *s != "pear" && Some(*s) != value) {
            themes.push(Theme::from_cli(frontend, url, Some("frontend"))?);
        }
        Ok((!themes.is_empty()).then_some(Self(themes)))
    }

    pub fn market(admin: Option<Choice>, frontend: Option<Choice>, url: Option<&str>) -> Result<Option<Self>> {
        let mut themes = Vec::new();
        if let Some(choice) = admin {
            if Some(&choice) == frontend.as_ref() {
                return Ok(Some(Self(vec![Theme::market(choice, url, Some("both"))?])));
            }
            themes.push(Theme::market(choice, url, Some("admin"))?);
        }
        if let Some(choice) = frontend {
            themes.push(Theme::market(choice, url, Some("frontend"))?);
        }
        Ok((!themes.is_empty()).then_some(Self(themes)))
    }

    pub fn install(self, root: &Path) -> Result<()> {
        // The caller only renames the staging directory after all selections succeed.
        let store = Store::new(root);
        for theme in self.0 {
            let installed = store.install(&theme.bytes, theme.source, "init")?;
            store.apply_to(
                &theme.target,
                &theme.id,
                Some(&theme.version),
                None,
                installed["revision"].as_u64(),
                "init",
            )?;
        }
        Ok(())
    }
}
