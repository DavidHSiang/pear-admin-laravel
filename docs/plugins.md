# 开发和管理 Pear Admin 插件

脚手架在创建工程时只安装选中的插件。Cargo 编译已安装的源码，应用在启动时决定哪些插件提供路由、命令和页面。项目生成、插件管理和本机服务都由 Rust 原生命令处理，无需 Python。生成的工程仍可自行构建和部署。

如果插件仅改变外观，请阅读[主题插件使用与升级](themes.md)。主题在 `plugin.toml` 中声明 `kind = "theme"`，使用通用 ZIP 和 `theme` 命令管理，安装后无需编译宿主。下文的 Rust 入口、数据库驱动和源码同步规则适用于功能插件。请保留 `/system/theme/`、`/frontend/theme/` 和 `system:theme:*`。新页面可以按[功能插件主题接入说明](themes.md#接入功能插件)声明前台布局。

## 独立开发与分发

从 v2.2.0 起，脚手架支持独立创建、预览和打包插件，也支持直接安装 ZIP 或公开 GitHub 仓库中的插件。已有项目仍可[在后台中创建插件](#在后台中创建插件)。新项目可在[创建向导的插件市场](../marketplace/README.md#从创建向导访问)勾选插件。

### 创建并预览

切换到存放插件项目的目录，执行以下命令。保留 `article` 与业务后台各自独立的目录，便于单独提交和发布。

```sh
pear-admin-laravel plugin init article
cd article
pear-admin-laravel plugin dev --watch
```

首次启动会在 `.pear-dev/host` 创建最小后台并使用 SQLite。需要 Rust、Node.js 和 npm。按提示设置管理员账号和密码。服务就绪后，`--watch` 会自动打开默认浏览器。登录后打开「系统管理」中的 `article`。示例页面为 `/system/article/`，权限码为 `system:article:main`。自动化首次启动可以指定 `--admin-user editor --admin-password-stdin`，通过标准输入提供一行密码。

编辑 `src/mod.rs`、`permissions/menu.json` 和 `resources/views/plugins/article/index.html`。`--watch` 会同步源码、构建并重启服务。服务就绪后，已打开的后台或插件页面会自动刷新。构建失败时页面保持原样，修复后保存即可重试。菜单文件变更时，开发后台会增量补入新增权限。按 Ctrl+C 停止监听和服务。开发数据会保留。

| 在插件根目录运行 | 用途 |
| --- | --- |
| `pear-admin-laravel plugin dev` | 启动后台服务并返回终端。再次运行可同步改动 |
| `pear-admin-laravel plugin dev --watch --no-open` | 手动打开终端显示的地址，保留自动刷新 |
| `pear-admin-laravel plugin dev --port 18100` | 指定开发端口。首次未指定时从 18083 起选择空闲端口 |
| `pear-admin-laravel plugin dev --stop` | 停止后台模式启动的服务，保留数据库 |
| `pear-admin-laravel plugin build` | 按清单 ID 和版本生成源码 ZIP |
| `pear-admin-laravel login` | 登录插件市场或验证本机已有会话，可在任意目录运行 |
| `pear-admin-laravel plugin publish` | 重新打包当前插件，首次创建默认为公开免费 |
| `pear-admin-laravel plugin download article` | 从个人插件库下载本人有权访问的源码包，默认使用 SQLite |

插件依赖其他模块时，先在 `.pear-dev/host` 中用 `pear-admin-laravel plugin install log --enable` 等命令准备必需依赖，再回插件根目录运行 `plugin dev`。请直接维护独立插件目录中的原件，开发后台内的同名副本会被刷新。

### 登录与送审

使用[已验证邮箱的开发者账号](https://pear.davidhsiang.top/register)登录。请在插件根目录核对 `plugin.toml` 的 ID、名称、介绍、分类、依赖和版本号，确认源码与示例配置不含私密信息。登录和送审需要脚手架 v2.2.1 或更新版本。以下跨项目登录说明适用于 v2.2.2 及以上版本。

```sh
pear-admin-laravel login
pear-admin-laravel plugin publish
```

在同一台电脑上，同一系统用户的所有项目和终端共用该市场的登录状态。首次运行 `login` 时输入邮箱和密码，密码不回显。切换项目后可直接运行 `plugin publish`，也可再次运行 `login` 验证登录。Windows 原生支持 `login`、`logout`、`plugin init`、`plugin build`、`plugin publish` 和 `plugin download`。WSL 有独立的用户目录。

- CLI 默认请求长期登录。市场 v1.0.1 签发的长期凭据有效期为 400 天，短会话过期后自动恢复。短会话被拒绝时，CLI 只在长期登录凭据仍有效时用它再读一次工作台。长期凭据过期、被撤销或密码变更后需重新认证。升级前的短会话可继续使用，执行一次 `login --force` 可立即获取长期凭据。
- macOS 和 Linux 将会话保存到 `~/.config/pear-admin-laravel/`，目录权限为 `0700`，文件权限为 `0600`。Windows 使用当前用户的 DPAPI 加密后保存到 `%LOCALAPPDATA%\pear-admin-laravel`。请勿分享登录文件。
- `login --force` 可切换账号。`pear-admin-laravel logout` 清除本机对该市场的登录，不影响其他设备。网络错误不会触发重新登录，上传请求不会自动重发。
- 自动化运行时可用 `login --email developer@example.com --password-stdin` 从标准输入读取一行密码。显式指定邮箱会重新登录。
- CLI 默认不保存密码。旧市场未签发长期凭据时，macOS 可显式选择 `login --keychain`，将密码存入系统钥匙串以便过期后自动登录。该兼容选项只支持 HTTPS，可在「钥匙串访问」中按 `pear-admin-laravel` 和市场网址移除对应记录。

在 macOS 或 Linux 已有 Pear 官网开发者凭据文件时，可按需启用自动重新认证。文件须由当前用户持有、仅本人可读写，包含 `email` 和 `password` 字段。请勿把文件放在项目或版本库内。

```sh
pear-admin-laravel login --marketplace-url https://pear.davidhsiang.top --credentials-file "$HOME/.config/pear-admin-marketplace/developer.json"
```

仅在首次读取工作台发现登录失效且无法续期时，CLI 才会重新读取该文件并向官网登录一次。它会核对邮箱和用户 ID。会话只额外记录文件路径。使用其他市场、账号变化、网络异常或权限不足时会停止。执行 `pear-admin-laravel logout` 会删除本机登录及自动恢复设置，保留原始凭据文件。

`plugin publish` 默认按独立开发后台使用的 SQLite 送审。若同一源码已通过多个数据库的测试，可以一次声明多个数据库并附上更新说明。

```sh
pear-admin-laravel plugin publish --driver sqlite,postgres,mysql --changelog "添加文章分类"
```

- 首次送审会创建插件资料和版本。后续执行会按照清单同步资料，并在 `dist/` 重新生成 ZIP。命令不会转换数据库代码。
- 同一草稿已有的其他数据库包会保留。需要为不同数据库上传不同源码包时，请使用[开发者工作台](https://pear.davidhsiang.top/developer)分别上传。新版本需要重新指定支持的数据库。
- 公开插件校验通过后自动提交人工审核。校验超时可重新执行相同命令，已送审的相同内容不会重复提交。被退回后可修正重提，已发布版本需要在 `plugin.toml` 中递增版本号。

两个命令默认使用 `https://pear.davidhsiang.top`。连接自建市场时，优先使用 `--marketplace-url`，其次使用 `PEAR_MARKETPLACE_URL`，再使用编译时配置的默认市场。登录和发布必须使用同一站点。地址中的 `/marketplace/` 等路径只用于目录下载，开发者接口位于该站点根路径。远程市场须使用 HTTPS，本机调试可用回环 HTTP 地址。

### 个人插件库和官方付费商品

普通开发者可以公开发布免费插件。只想保存源码时，在插件根目录运行 `pear-admin-laravel plugin build`，即可在 `dist/` 生成 ZIP，无需登录或上传。

创建私有插件和付费商品需要已验证的官方账号（`official`）。请使用 v2.2.3 或更新版本。以下命令默认连接 [Pear 官网](https://pear.davidhsiang.top/store)。若市场不支持受限发布或账号没有相应权限，脚手架会在上传前停止。

```sh
pear-admin-laravel login

# 在新插件 article 的根目录执行
pear-admin-laravel plugin publish --access private
pear-admin-laravel plugin download article --driver sqlite --output-dir ../downloads
```

私有插件通过自动校验后直接存入个人插件库。只有保有官方身份的作者本人可见和下载，其他官方账号也无权访问。也可在网页开发者中心新建私有插件，上传并校验后点「存入个人库」。下载命令校验文件大小、SHA-256 和 ZIP 目录，保留已有同名文件。安装时在目标项目中运行 `pear-admin-laravel plugin install --path <下载的 ZIP 路径>`。

官方发布账号可以在另一个新插件目录执行 `pear-admin-laravel plugin publish --access paid --price 19.90`。价格以人民币元输入，范围为 0.01 至 999999.99，最多两位小数。审核通过后市场展示商品资料和价格，作者可以上下架。暂未开放购买。

发布方式和售价在创建时确定。已有插件省略这些参数会沿用原设置，更新版本前请修改 `plugin.toml` 中的版本号。个人库提供当前已存入或已审核的版本。私有和付费源码包均不会进入公开下载目录、静态市场或 `init` 向导。

### 打包和安装

在 `plugin.toml` 修改版本号后执行 `pear-admin-laravel plugin build`。默认产物为 `dist/article-0.1.0.zip`，内含单个顶层目录。打包会校验清单、源码入口、迁移文件名和菜单结构。Rust 代码随目标后台编译，发布前请在开发站点和目标数据库上测试。

`plugin init` 在 `[plugin]` 写入 `standalone = true`。独立插件使用统一的源码范围，包括 `plugin.toml`、`src/`、`permissions/`、`database/`、`resources/`、`public/`、`tests/`、文档等。`.pear-dev/`、顶层 `dist/`、`storage/`、`.git/`、`target/`、`node_modules/` 和本地 `.env` 文件均会排除。`.env.example` 可以随包分发。发布前检查压缩包内容，避免在源码和示例配置中写入密钥。

在含 `pear-project.json` 的目标后台根目录，任选以下一种方式。已有同 ID 插件时会中止，避免覆盖本地改动。

```sh
# v2.2.4 起，按项目数据库下载市场中已上架的免费插件
pear-admin-laravel plugin install article --market --enable

# 本地源码包
pear-admin-laravel plugin install --path ../article/dist/article-0.1.0.zip --enable

# 独立插件仓库，替换 OWNER 和版本
pear-admin-laravel plugin install --git https://github.com/OWNER/article.git --rev v0.1.0 --enable

# 多插件仓库中的一个子目录
pear-admin-laravel plugin install --git https://github.com/DavidHSiang/pear-admin-laravel.git --rev v2.2.4 --subdir plugins/replacePage --enable
```

`--market` 使用官方市场或配置的默认市场。`--marketplace-url` 可直接指定可信的市场目录，优先于环境变量 `PEAR_MARKETPLACE_URL`。安装前会校验大小、SHA-256 和插件清单。没有匹配包时会停止。独立图库的安装和旧版迁移见[安装独立图库](../README.md#安装独立图库)。

`--git` 支持公开 GitHub 仓库的 HTTPS 地址。默认读取 HEAD，`--rev` 可指定分支、标签或提交哈希。`--subdir` 指向包含 `plugin.toml` 的仓库相对目录。GitHub 下载的整个仓库 ZIP 限 32 MiB，本地 ZIP 限 64 MiB。需要固定源码时建议指定完整提交哈希。

省略 `--enable` 时只安装，之后可以用 `plugin enable article` 启用。执行 `pear-admin-laravel start` 重新编译、迁移并启动。只安装可信源码，提前核对目标数据库和必需插件。原有的安装、启停、同步和卸载方式仍然适用。

## 在后台中创建插件

请按[安装说明](../README.md#项目脚手架)下载 v2.2.4，或执行 `cargo install pear-admin-laravel`。使用 `pear-admin-laravel --version` 确认当前命令版本。

从 v2.1.1 起，新工程支持 PostgreSQL、SQLite 和 MySQL。安装内置插件时，脚手架会根据工程的数据库类型生成相应代码和迁移。仓库根目录的演示后台使用 PostgreSQL。

切换到用于存放新工程的目录，创建仅含核心功能的项目，再添加一个示例插件。

```sh
pear-admin-laravel init demo-admin --minimal
cd demo-admin
pear-admin-laravel plugin make article
pear-admin-laravel start
```

可在第一条命令后添加 `--db-driver sqlite`，用项目内的 SQLite 文件运行示例。也可用 `--db-driver mysql --db-name pear_app --db-user pear_dev` 连接已有 MySQL 8.0 或更高版本。请提前创建专用库并授予账号迁移权限。

用管理员账号登录，在「系统管理」打开 `article`。未登录时访问 `/system/article/` 会跳转，未获得 `system:article:main` 的普通用户会被拒绝。可在角色管理中分配权限。

```text
plugins/article/
├── plugin.toml
├── src/mod.rs
├── permissions/menu.json
└── resources/views/plugins/article/index.html
```

尝试修改上面的 HTML，运行 `pear-admin-laravel plugin sync` 和 `pear-admin-laravel start`，重新打开页面。添加新路由时，同时维护 Rust 路由和策略。可用 `pear-admin-laravel artisan check auth` 核对当前生效的规则。

## 生命周期

在含有 `pear-project.json` 的项目根目录执行以下命令。插件可执行 Rust 代码和数据库迁移，请仅安装经过审查的源码。

| 命令 | 对工程的影响 |
| --- | --- |
| `pear-admin-laravel plugin list --json` | 列出可用、已安装及项目配置启用的插件。省略 `--json` 可读文本列表 |
| `pear-admin-laravel plugin install dict` | 从脚手架安装源码并同步，初始停用 |
| `pear-admin-laravel plugin install log --enable` | 安装并同时启用 |
| `pear-admin-laravel plugin install --path ../local/article --enable` | 复制本地源码，以清单 ID 命名安装目录 |
| `pear-admin-laravel plugin enable dict` | 写入启用列表，重启生效 |
| `pear-admin-laravel plugin disable dict` | 保留源码、已发布的静态文件和数据，重启后隐藏入口并停止执行相关行为 |
| `pear-admin-laravel plugin uninstall dict` | 在工程外备份源码，移除插件及其独占的发布文件、注册和依赖，保留数据库表与记录 |
| `pear-admin-laravel plugin sync` | 按当前源码重新生成注册、迁移入口、资源、依赖与测试入口 |

安装、卸载、创建插件和同步后，运行 `pear-admin-laravel start` 重新构建、迁移并启动。默认备份目录为 `~/.local/share/pear-admin-laravel/backups/`，可用 `--backup-dir` 指定工程外的其他目录。通过 `install --path` 指向备份内的插件目录即可恢复。源码备份不含数据库、上传文件及运行密钥。

`plugin list` 报告的是工程配置。应用读入 `plugins/enabled.json`，再追加 `PEAR_PLUGINS`，最后应用 `PEAR_DISABLED_PLUGINS`。两个环境变量都使用逗号分隔的 ID。未安装的插件无法通过环境变量补入。缺失配置文件时采用清单中的默认值，显式空数组表示全部停用。运行时停用必需依赖会连带停用依赖方。

## 清单和依赖

```toml
[plugin]
id = "article"
name = "文章管理"
version = "0.1.0"
description = "管理文章和分类"
category = "business"
default_enabled = true

[dependencies]
required = []
optional = ["log"]

[cargo.dependencies]
url = "2"
```

- ID 以英文字母开头，最多 64 个字符，可用英文字母、数字、短横线和下划线。大小写和连字符归一化后不得重名。
- `required` 控制安装和启用。先装依赖，后装使用方。卸载顺序相反。若一次新增多个必需依赖，先安装并启用它们，再改清单。单个缺失依赖可用 `install log --enable` 补齐，已安装时用 `enable log` 修复。
- `optional` 控制已安装插件的顺序。插件须能在可选依赖缺席时工作。例如邮件可以独立发送，启用日志时才记录失败。
- 注册按依赖排序。循环、缺失依赖或不兼容的 Cargo 声明会阻止同步。同名 crate 要使用一致的版本与特性。支持版本字符串及包含 `version`、`package`、`features`、`default-features` 的 TOML 表。
- 向导默认选中「仅基础功能」。勾选后，第一组插件随项目启用，第二组只安装源码。如果必需依赖默认关闭，依赖方也等到显式启用时才生效。

## 添加业务能力

[核心扩展接口](../src/plugins.rs) 定义了 `Hooks`。每个插件在 `src/mod.rs` 导出 `pub const HOOKS: Hooks`，未使用的项通过 `..Hooks::EMPTY` 补齐。增加插件无需手动维护中央插件列表。

| 需要扩展的能力 | 约定及现有示例 |
| --- | --- |
| 路由与授权 | 在 `routes` 中注册路由，在 `policies` 对应声明方法、路径、登录、权限、审计或限流。缺失策略的受管路由返回 404。参见[字典](../plugins/dict/src/mod.rs) |
| 命令、初始化 | `commands` 注册命令，按需提供启动回调。参见[兑换码](../plugins/giftManager/src/mod.rs) |
| 个人中心 | `profile` 提供模板数据，`resources/views/plugins/<id>/profile_panel.html` 与 `profile_script.html` 提供可选片段。参见[日志](../plugins/log) |
| 前台首页 | `frontend_link` 异步返回可选的路径和名称。宿主仅显示已启用插件提供且 GET 策略允许匿名访问的链接。前台页面在根元素声明 `data-pear-page="list"` 或 `data-pear-page="detail"` 可接入主题 |
| 页面与事件 | `homepage`、`client_ip` 采用首个提供者。审计、投递失败和个人中心按依赖顺序调用各个提供者 |
| 资源与测试 | `resources/views/`、`public/static/` 按原相对路径发布。优先使用插件自己的子目录。只有内容完全相同的资源可以共享发布路径。`tests/*.rs` 会纳入应用测试 |
| 本机辅助服务 | 在 `plugin.toml` 的 `[local]` 中声明内置服务。目前支持 [mailbox 收件箱](../plugins/mail/plugin.toml) |

手动编辑插件目录中的原件。由 `plugin sync` 维护的文件包括 `plugins/mod.rs`、`tests/pear_packages.rs`、发布副本、插件迁移入口、Cargo.toml 中标记的依赖区和 `pear-project.json`。同步前会检查路径和文件校验值。若发布副本被手改，先保留改动并合并到插件内，再恢复受管副本并同步。应用自己的依赖写在标记区外。

## 本机测试收件箱

[邮件管理插件](../plugins/mail/README.md)在清单中声明了脚手架内置的 [Rust SMTP 服务](../tools/cargo/local/mail.rs)。同一项目只能启用一个提供该服务的插件。

```toml
[local]
service = "mailbox"
```

启用插件后，运行 `pear-admin-laravel start` 会启动仅监听 `127.0.0.1` 的测试收件箱。邮件原文保存在 `storage/pear-local/mailbox/new/`，不会投递到外部邮箱。默认端口 `11026` 被占用时自动换用可用端口。通过 `PEAR_SMTP_PORT` 指定的端口若不可用，启动会报错。运行 `pear-admin-laravel stop` 可同时停止应用和收件箱。

需要对外发信时，在启动命令的终端中设置非空的 `MAIL_HOST`，脚手架将跳过本机收件箱。其他 SMTP 配置见[邮件配置示例](../plugins/mail/.env.example)。

旧工程安装新版邮件插件后，请直接用 v2.1 的 `pear-admin-laravel start` 启动。旧版 `tools/pear-local` 无法启动新版测试收件箱。对于旧版内置 `mail` 插件，v2.1 命令即使未找到 `[local]` 声明也会识别收件箱。脚手架不再执行插件的 `tools/local.py`，其他自定义辅助服务请独立管理。

## 数据库兼容性

从 v2.1.1 起，创建项目时会将数据库类型记录在 `pear-project.json` 中。未写入 `driver` 的项目使用 PostgreSQL，`sqlite` 和 `mysql` 对应各自的驱动。更改标记无法转换已有数据库和项目代码。

- **内置插件**在 `init` 和 `plugin install <id>` 时使用项目对应的业务代码、迁移及测试。SQLite 和 MySQL 项目可直接执行 `pear-admin-laravel plugin install dict --enable`，随后重启并执行迁移。
- **本地插件或源码备份**通过 `plugin install --path` 原样复制。安装前请检查插件的查询、迁移、初始化命令和测试是否与目标数据库兼容。跨项目复用时，特别注意自增主键、保留字、日期类型和冲突处理。`plugin sync` 不会翻译 SQL。
- **Redis** 由项目在创建时按需启用，也可在私有的 `storage/pear-local/settings.json` 中配置。它只用于登录会话和缓存，插件业务表仍在所选关系数据库中。请勿将连接密码写入插件清单或迁移。

修改插件后可执行 `pear-admin-laravel test pear_packages`，测试不使用 Redis。PostgreSQL 使用本机隔离测试库，SQLite 使用独立文件。MySQL 需先创建以 `pear_test_` 开头的专用测试库，并允许账号创建带编号的副本，例如 `pear_test_cli_1`。运行 `PEAR_TEST_MYSQL_DATABASE=pear_test_cli pear-admin-laravel test pear_packages`。完整准备步骤见[测试与验收](../README.md#测试与验收)。

## 迁移与权限

1. 将适用于目标数据库的 SQL 迁移放在插件的 `database/migrations/`，例如 `2026_12_22_000001_create_articles.sql`。同一工程的迁移名称应唯一。已执行的迁移按名称记录，结构变更请追加新文件。兼容旧库时，从 v2.1.3 起可用同名 `.exists` 文件写入检查查询。查询返回至少一行时跳过该条迁移的 SQL。
2. 在 `permissions/menu.json` 维护 `powers`。菜单类型为 `"1"`，按钮为 `"2"`，每项使用稳定的权限码及正整数 ID。对应角色的初始授权可写入 `roles`。参见[字典权限](../plugins/dict/permissions/menu.json)。
3. 首次安装时迁移会写入菜单及归属，停用状态下隐藏。对于已迁移的插件，追加菜单后依次运行下面的命令，增量补入新项。现有菜单名称、手工授权和撤权会保留。修改已存在的记录请通过管理页面或显式的前向迁移完成。

```sh
pear-admin-laravel plugin sync
pear-admin-laravel start
pear-admin-laravel artisan admin init
```

## 部门管理

从 v2.1.3 起，创建项目时默认不勾选「部门管理」。用户管理直接显示完整列表，新建和编辑用户无需选择部门。需要组织层级时，可在向导中勾选「部门管理」，或执行 `pear-admin-laravel init team-admin --plugins dept`。

也可以在新建的基础项目中用同一版脚手架执行 `pear-admin-laravel plugin install dept --enable`，再重启应用。已有用户保持原样，可在用户编辑页分配部门。停用后，部门菜单、用户列表的部门树和表单中的部门选择器一同隐藏。重新启用可继续使用原有数据。

v2.1.2 及更早版本生成的项目和仓库演示后台已内置部门管理。更新脚手架不会改变这些项目的代码或数据库。

## 从 v1.0 升级

先备份完整 PostgreSQL 数据库、应用密钥、配置、上传目录和自定义代码。基础数据导出的 JSON 只覆盖组织、用户与权限相关数据。建议先在还原出的副本上验证升级。

使用选择「全部功能」的完整工程连接已有数据库，先运行迁移。使用本机命令时，在同一工程保留原来的 `storage/` 和端口设置后执行 `pear-admin-laravel start`。自管部署可在正确的环境下运行 `cargo run --locked -- migrate --force`。这一步为原有菜单建立插件归属。核对账号、授权、菜单和业务数据后再裁减插件。

日常升级请勿运行 `admin init --force` 或 `admin import --force`，这两条命令会重置基础数据。回退版本时使用升级前的备份与匹配源码。

使用 `pear-admin-laravel update --check` 查看更新来源和可用版本，运行 `pear-admin-laravel update` 升级本机命令。从 v2.1.1 起，Cargo 版通过 crates.io 更新，独立版通过 GitHub Release 更新。已有工程和插件源码保持不变。旧版首次升级步骤见[更新脚手架](../README.md#更新脚手架)。
