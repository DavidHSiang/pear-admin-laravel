//! A theme selection is independent from the source plugin dependency graph.
use crate::{theme_catalog, theme_package, theme_store::Store};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Choice {
    pub id: String,
    pub version: String,
    pub sha256: String,
}

pub(super) struct Bundle {
    bytes: Vec<u8>,
    source: &'static str,
}

impl Bundle {
    pub fn from_cli(value: Option<&str>, url: Option<&str>) -> Result<Option<Self>> {
        let Some(value) = value.filter(|s| *s != "pear") else {
            return Ok(None);
        };
        if value.ends_with(".zip") {
            let path = Path::new(value);
            ensure!(
                path.is_file() && !path.is_symlink() && path.metadata()?.len() <= 8 * 1024 * 1024,
                "请选择不超过 8 MiB 的本地主题 ZIP 文件"
            );
            return Ok(Some(Self {
                bytes: fs::read(path)?,
                source: "local",
            }));
        }
        let catalog = theme_catalog::list(url.context("离线创建请使用 --theme 本地文件.zip")?)?;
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
        Self::market(selection, url).map(Some)
    }

    pub fn market(choice: Choice, url: Option<&str>) -> Result<Self> {
        Ok(Self {
            bytes: theme_catalog::download(
                url.context("主题市场已关闭")?,
                &choice.id,
                &choice.version,
                &choice.sha256,
            )?,
            source: "marketplace",
        })
    }

    pub fn install(self, root: &Path) -> Result<()> {
        let package = theme_package::parse(&self.bytes)?;
        let store = Store::new(root);
        let installed = store.install(&self.bytes, self.source, "init")?;
        store.apply(
            &package.id,
            Some(&package.version),
            None,
            installed["revision"].as_u64(),
            "init",
        )?;
        Ok(())
    }
}
