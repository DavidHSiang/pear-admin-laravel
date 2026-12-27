# 主题插件使用与升级

后台的「系统管理 → 主题管理」负责登录页、工作台、菜单、同源业务页和弹窗。内置主题为「梨青」。项目名称、Logo、验证码、用户权限和菜单内容仍由后台管理。官网和跨域网页拥有各自的样式。

本文对应支持主题 API 1 的开发版。已发布的 v2.2.3 不包含主题功能。市场和官网也需要使用支持主题的版本。只试本地主题时，无需市场账号、数据库扩展或在线目录。

## 试用海盐蓝和暮紫

在仓库根目录构建本地脚手架。以下命令适用于 macOS、Linux 和 WSL 的 Bash 或 Zsh。临时调整当前终端的 PATH 不会覆盖已安装的版本。

```sh
cargo build --locked --manifest-path tools/Cargo.toml
export PATH="$PWD/tools/target/debug:$PATH"
pear-admin-laravel theme doctor
(cd examples/themes/theme-sea && pear-admin-laravel plugin build)
(cd examples/themes/theme-dusk && pear-admin-laravel plugin build)
```

| [海盐蓝](../examples/themes/theme-sea/theme.json) · 浅色侧栏与分栏登录 | [暮紫](../examples/themes/theme-dusk/theme.json) · 顶部导航与居中登录 |
| --- | --- |
| ![海盐蓝浅色工作台](../examples/themes/theme-sea/preview.png) | ![暮紫深色工作台](../examples/themes/theme-dusk/preview.png) |

在已升级的后台打开「主题管理 → 上传 ZIP」，选择示例目录下 `dist/` 中的 ZIP。也可在目标项目根目录执行以下命令，示例路径相对本仓库。

```sh
pear-admin-laravel plugin install --path examples/themes/theme-sea/dist/theme-sea-1.0.0.zip
pear-admin-laravel plugin install --path examples/themes/theme-dusk/dist/theme-dusk-1.0.0.zip
pear-admin-laravel theme list
```

安装只新增候选版本。选中卡片，预览工作台、用户管理、登录页和弹窗，可切换浅色、深色和窄屏。预览运行在独立的 Shadow DOM 样例内，不提交凭据或操作真实业务数据。放弃草稿不会修改全站或个人偏好。

选择「全站启用」或「保存并应用」并确认。需要截图中的暮紫效果时将默认模式设为深色。个人模式允许时，用户在当前浏览器中的选择优先。同源页面同步外观，其他设备在重新访问或回到前台时更新，未保存表单保持打开。遇到修订冲突请重新加载候选版本再操作。

## 新项目

向导第三步可展开「选择主题」，默认使用梨青。仅主动打开时读取公开主题目录。使用旧版市场或离线时仍可选梨青。命令行可用本地 ZIP 或市场 ID。生成时选定的主题会随项目启用，安装失败不会留下半成品。

```sh
pear-admin-laravel init sea-admin --minimal --db-driver sqlite --no-marketplace \
  --theme examples/themes/theme-sea/dist/theme-sea-1.0.0.zip
cd sea-admin
pear-admin-laravel start
```

指定公开主题时，把 `--theme` 后面的路径换成目录里的 ID，并去掉 `--no-marketplace`。例如在终端临时设置 `PEAR_THEME_MARKETPLACE_URL=https://example.org/marketplace/`。生成项目部署时要一同迁移其私有的 `storage/themes/`，该目录默认不进入 Git。

## 运维

在项目根目录执行。在线后台和 CLI 共用同一个带锁的注册表。切换已安装的主题无需重复编译或迁移。

| 命令 | 结果 |
| --- | --- |
| `pear-admin-laravel theme doctor` | 检查宿主能力、当前配置和图片完整性 |
| `pear-admin-laravel theme list --json` | 查看当前、上一版、候选版本、修订号及故障提示 |
| `pear-admin-laravel theme use theme-sea --version 1.0.0` | 启用指定版本，省略版本时使用已安装的最高版本 |
| `pear-admin-laravel theme rollback` | 恢复上一次生效的版本及设置，消费这条回退记录 |
| `pear-admin-laravel theme reset` | 切回内置梨青，保留已安装主题和配置 |
| `pear-admin-laravel theme forget-rollback --yes` | 放弃回退保护，保留安装文件及设置。仅在确认无需回退时执行 |
| `pear-admin-laravel theme uninstall theme-sea --version 1.0.0` | 移除已解除引用的版本，保留设置。删除最后一个版本时可加 `--purge --yes` 清除设置 |

当前版本和回退版本均受保护。如果切回梨青后要卸载之前的主题，请先核对上一版本，在管理页选中它并确认「放弃回退」，再单独确认卸载。更新时先安装新版本，预览后手动启用。重复安装同一份 ZIP 可修复损坏的图片，同版本不同摘要会被拒绝。

- **权限**。在角色管理中勾选主题管理菜单，再独立分配预览、安装、应用、卸载权限。回退使用应用权限，放弃回退同时要求应用与卸载。写请求重新读取当前授权。市场官方身份与本机系统权限独立。
- **持久化**。备份数据库时单独备份整个 `storage/themes/`。其中 `registry.json` 保存主题声明、配置和最近 500 条操作，`failures.jsonl` 记录本地事务失败。磁盘保留规范化的 PNG，原始 ZIP 请另存。多实例须共享支持文件锁、原子替换的持久卷。禁止通过 Web 直接映射此目录。
- **恢复**。资源损坏时自动呈现梨青，检查 `theme doctor`，重新安装原始 ZIP 或回退。需要强制使用内置外观时，设置 `PEAR_THEME_FORCE_DEFAULT=true` 并重启宿主。若注册表损坏，请从备份恢复该目录，复验通过后撤销开关。此开关只控制样式，登录授权仍依赖数据库。
- **隐私**。匿名请求只取得生效的外观和登录图片。使用私有主题时，访客仍能看到登录页实际使用的图像与颜色。私有权限保护原包和目录。

## 创作与分发

```sh
pear-admin-laravel plugin init lagoon --kind theme
cd lagoon
pear-admin-laravel plugin dev --watch
```

编辑 `theme.json` 后本机预览自动刷新，错误时保留上一份有效预览。可加 `--no-open`。按 Ctrl+C 后替换实际预览图，调整清单中的名称、作者、版本和简介，运行 `pear-admin-laravel plugin build`。检验规则见[主题包解析器](../tools/cargo/theme_package.rs)。

- `plugin.toml` 使用 `[plugin].kind = "theme"`，`[theme]` 声明 `api = 1`、`target = "admin"`、`entry = "theme.json"` 和 `preview`。ID 与功能插件共享，保留内置 ID `pear`。
- `layout` 提供 `navigation`（`side-dark`、`side-light`、`top`）、`density`（`compact`、`normal`、`comfortable`）和 0 到 16 的整数 `radius`。登录布局使用 `login.layout`（`split` 或 `center`），可用 `login.image` 指向 `assets/` 下的单张图片。
- `light`、`dark` 可提供 `primary`、`onPrimary`、`text`、`surface`、`background`、`border`、`muted`、`danger`、`success`、`warning`、`focus`、`selected`、`hover`、`disabled`、`chart1` 至 `chart3`。仅允许六位十六进制颜色。主色与其前景、正文与表面均需满足至少 4.5 的对比度。
- ZIP 和解压总量均不超过 8 MiB，最多 12 个条目，每份清单或 JSON 最多 32 KiB。图片支持 PNG、JPEG、WebP，单边不超过 3072 像素，总像素不超过 4194304。禁止脚本、模板、CSS、SQL、外部地址、符号链接和未声明文件。功能插件应使用公共头及 `--pear-primary`、`--pear-surface`、`--pear-text` 等变量，写死颜色的第三方页面需单独适配。

在支持主题的市场登录后执行 `pear-admin-laravel plugin publish`。每个版本只上传一个跨数据库通用包，省略 `--driver`。公开免费主题需人工审核。官方账号可首次选择 `--access private` 或 `--access paid --price 19.90`，付费购买暂时关闭。私有包仅官方作者本人可通过 `pear-admin-laravel plugin download lagoon` 下载，再用 `plugin install --path` 安装。

市场网页入口为 `/store/themes`。公开上架的免费主题使用专用 `/marketplace/themes.json`，保留旧插件 `catalog.json`。后台先读取 `PEAR_THEME_MARKETPLACE_URL`，再读取 `PEAR_MARKETPLACE_URL`、构建时的 `PEAR_DEFAULT_MARKETPLACE_URL` 和官方默认市场。建议配置以 `/marketplace/` 结尾的 HTTPS 目录。仅本机调试允许回环 HTTP。安装时重新读取目录，核对 ID、版本、内容摘要、尺寸和清单，不接受前端指定下载源。

## 升级旧工程

更新 CLI 不会覆盖已有项目。用 `theme doctor` 确认支持情况。旧工程请先提交业务改动并备份数据库和私有存储，在独立分支按下面的顺序合并。

1. 分别用原脚手架和新脚手架在两个空目录生成**同名、同显示名称、同数据库、同模块**的基线项目。使用 `--minimal` 或原来的 `--plugins` 参数，不引入主题包。对比两份基线，再以旧基线为共同起点将差异合并进业务项目。保留自定义代码、`.env`、`storage/`、管理员和数据库配置。不要用新项目覆盖原目录。
2. 对照新工程合并 Cargo 依赖、`src/theme_*.rs`、主题路由和守卫、控制台与权限种子、主题迁移、公共模板、前端样式与脚本、登录页及测试。使用生成工程中的相对路径。若自定义插件与宿主依赖同名且约束不同，先给插件依赖换名，例如 `legacy_sha2 = { package = "sha2", version = "0.10" }`，并修正对应 Rust 引用。
3. 检查旧插件、菜单和 `pear_plugin_powers` 是否占用 `/system/theme/` 或 `system:theme:*`。解决冲突再执行 `pear-admin-laravel plugin sync`。迁移按权限编码定位，不覆盖同 ID 的业务数据。回导旧备份会补齐缺失菜单，冲突时整次回滚。
4. 在隔离测试库先执行 `cargo run -- migrate`、`npm ci`、`npm run build` 和 `cargo test --test themes`。工程测试会重建测试库，请使用专用 `DATABASE_URL`。检查验证码登录、授权、上传、回退和自定义插件。验证后再安排业务环境迁移和重启。
5. 升级失败时先停止新进程，恢复备份的数据库、项目版本和主题存储，再重启旧版。只遇到配色异常时可优先使用强制默认外观开关。
