# Pear Admin · Laravel for Rust

使用三步向导创建独立的 Laravel for Rust 后台。选择 PostgreSQL、SQLite 或 MySQL，按需启用 Redis，设置初始管理员、勾选所需功能并选择前后台主题。

```sh
cargo install pear-admin-laravel --locked
pear-admin-laravel init my-admin
cd my-admin
pear-admin-laravel start
```

v2.2 的脚手架和本机测试邮箱均使用 Rust，无需安装 Python 或 curl。macOS 和 Linux 支持完整脚手架。Windows 原生支持 `login`、`logout`、`plugin init`、`plugin build`、`plugin publish` 和 `plugin download`，完整后台请使用 WSL。Cargo 发行包首次创建项目或读取内置插件库时，从 GitHub 下载固定提交快照，逐个校验模板的 SHA-256 后缓存。后续可离线复用。

### 创建项目

1. 在项目设置中填写项目目录名、系统显示名称和应用端口。再选择 PostgreSQL、SQLite 或 MySQL，按需启用 Redis。
2. 设置后台管理员账号并确认密码。首次初始化只创建该管理员。
3. 在「插件市场」中按名称、功能或 ID 搜索插件。默认仅保留基础功能。点击「创建项目」时按所选数据库获取并校验插件，未选插件的源码不会写入项目。展开「选择主题」，可分别设置前台、后台，或在「全站」一次设置两端。默认保留原前台，后台使用内置「梨青」。

使用 `pear-admin-laravel init --marketplace-url https://plugins.example.org/index.html` 可连接自己部署的可信市场，请先替换示例地址。也可以设置 `PEAR_MARKETPLACE_URL` 后直接运行 `pear-admin-laravel init`。未配置地址时，交互向导默认连接 [Pear 官网](https://pear.davidhsiang.top/store)。在第三步勾选[应用市场](https://pear.davidhsiang.top/store/plugins/appStore)即可在项目后台浏览、安装和更新插件。`--no-marketplace` 仅使用内置插件。

目录名用于项目文件夹和 Cargo 包名。显示名称用于登录页、后台页眉和浏览器标签，留空时使用目录名。也可跳过向导，在终端设置管理员。

```sh
pear-admin-laravel init test-admin --display-name "Test Admin 1.0" --minimal --db-driver sqlite
```

`--db-driver` 支持 `postgres`（默认）、`sqlite` 和 `mysql`。`--redis` 可让登录会话和缓存使用已有 Redis，默认地址为 `127.0.0.1:6379`，会话库号为 `0`，缓存库号为 `1`。数据库和 Redis 连接信息保存在 Git 忽略的 `storage/pear-local/settings.json`，该文件含明文密码，权限为 `0600`。

自动化创建时，按 `--db-password-stdin`、`--redis-password-stdin`、`--admin-password-stdin` 的顺序从标准输入读取密码，每个已指定的参数占一行。管理员密码需配合 `--admin-user`。

运行后台需要 Rust 1.99+、Node.js 和 npm。SQLite 无需单独安装数据库服务。本机独立 PostgreSQL 需要完整服务端。外接 PostgreSQL 或 MySQL 8.0 及以上版本时，请准备专用库和有迁移权限的账号。Redis 仅在启用时需要自行准备。执行 `pear-admin-laravel stop --all` 可停止项目服务和专用 PostgreSQL，保留数据。

从 v2.1.1 起，`pear-admin-laravel update --check` 只查询当前安装方式对应的最新版本。`pear-admin-laravel update` 会调用 Cargo 从 crates.io 升级到原安装目录并同步安装记录。独立安装的命令则从 GitHub Release 下载并校验预编译文件。详见[项目文档](https://github.com/DavidHSiang/pear-admin-laravel#更新脚手架)。

### 从插件市场安装

使用 v2.2.4 或更新版 CLI 创建并启动项目后，可在「系统管理 → 插件」上传可信的 ZIP、安装、启停和卸载插件。安装并启用独立插件 `appStore` 后，「应用市场」提供在线安装，「插件」页支持检查版本、单项更新和全部更新。

在项目根目录执行 `pear-admin-laravel plugin install <插件ID> --market --enable`，再运行 `pear-admin-laravel start`。脚手架按当前数据库下载并校验已上架的免费插件。可用 `--marketplace-url` 指定可信市场。独立图库 `pear-gallery` 沿用 ID `photo`，不再随 `--all` 安装。

### 插件开发

在已有后台内执行 `pear-admin-laravel plugin make article` 即可添加示例页面。也可以在后台目录外创建独立插件。

```sh
pear-admin-laravel plugin init article
cd article
pear-admin-laravel plugin dev --watch
```

首次启动请设置开发管理员。`--watch` 会自动打开浏览器，并在重新构建成功后刷新页面。加上 `--no-open` 可手动打开地址。按 Ctrl+C 停止后，执行 `pear-admin-laravel plugin build` 打包。在目标后台根目录通过 `pear-admin-laravel plugin install --path ../article/dist/article-0.1.0.zip --enable` 安装，再执行 `pear-admin-laravel start`。也可通过 `plugin install --git` 安装可信的公开 GitHub 仓库。详见[插件指南](https://github.com/DavidHSiang/pear-admin-laravel/blob/main/docs/plugins.md)。

### 主题插件

在项目目录外创建主题。以下示例从 `my-admin` 的上级目录开始。

| 适用范围 | 创建参数 | `theme.json` 配置 | 预览页面 |
| --- | --- | --- | --- |
| 后台 | `--target admin`，可省略 | 根节点的 `layout`、`login`、`light`、`dark` | 工作台、用户管理、登录页、弹窗 |
| 前台 | `--target frontend` | `frontend` 下的 `layout`、`light`、`dark` | 首页、列表、详情 |
| 全站 | `--target both` | 根节点配置后台，`frontend` 配置前台 | 可切换前后台 |

```sh
pear-admin-laravel plugin init lagoon --kind theme --target both
cd lagoon
pear-admin-laravel plugin dev --watch
```

开发预览只在本机运行，不需要管理员账号或数据库。浏览器可切换样例页面、深色和窄屏视图。修改 `theme.json` 后自动刷新，配置出错时保留上一次有效预览。加上 `--no-open` 可手动打开地址。

在 `plugin.toml` 设置名称、版本、介绍和作者。主题 ZIP 只包含清单、`theme.json`、预览图和可选的登录插图，最大 8 MiB。图片支持 PNG、JPEG、WebP。发布前请将 `preview.png` 替换为实际效果图。按 Ctrl+C 停止预览后执行以下命令。

```sh
pear-admin-laravel plugin build
cd ../my-admin
pear-admin-laravel theme doctor --target both
pear-admin-laravel plugin install --path ../lagoon/dist/lagoon-0.1.0.zip
pear-admin-laravel theme list
pear-admin-laravel theme use lagoon --target both
```

新建项目时，`--theme` 接受免费市场主题 ID 或本地 ZIP 路径，并按包的适用范围启用。额外指定 `--frontend-theme` 时，`--theme` 仅设置后台。任一主题校验失败都会取消创建。

```sh
cd ..
# 同一个全站包在前后台同时生效
pear-admin-laravel init demo --minimal --theme ./lagoon/dist/lagoon-0.1.0.zip
# 分开选择，以下示例保留原前台，仅将全站包应用到后台
pear-admin-laravel init demo2 --minimal --theme ./lagoon/dist/lagoon-0.1.0.zip --frontend-theme pear
```

已有项目需先更新宿主代码并完成迁移。单独更新脚手架无法为旧后台加入前台主题。旧后台主题保持可用。

- `plugin install --path <ZIP>` 默认只安装。加上 `--enable` 按包的适用范围启用。主题保存在 `storage/themes/`，刷新页面即可生效。
- `theme list --json` 保留原后台状态，`frontend` 中提供前台状态。加上 `--target frontend` 可筛选前台可用主题。
- `theme use lagoon` 默认只切换后台，选择兼容的最高版本。可追加 `--version 0.1.0`。`--target frontend` 只切换前台，`--target both` 一次切换两端，要求全站包。
- `theme reset` 切回内置「梨青」，默认沿用后台原有设置。`--target frontend` 清空前台的梨青设置，恢复原有首页与插件外观。`--target both` 清空前后台的梨青设置。已安装主题仍保留。`theme doctor` 检查资源，也支持 `--target admin|frontend|both`，默认后台。
- `theme rollback` 恢复后台上一次选择及配置，`theme rollback --target frontend` 单独恢复前台。确认不再需要回退时，可对相应端执行 `theme forget-rollback --yes`，前台需加 `--target frontend`。
- `theme uninstall lagoon --version 0.1.0` 要求两端都未启用该版本，且都未保留该版本用于回退。卸载最后一个版本时附加 `--purge --yes` 可清除保留的配置。

发布主题前登录支持主题 API 1 的市场。前台和全站主题需要市场声明对应的 `theme_targets`，旧市场仍可发布后台主题。在主题目录运行 `pear-admin-laravel plugin publish` 即可送审。三个数据库共用同一份 ZIP，发布和下载主题时请省略 `--driver`。官方账号首次发布可选择 `--access private`，之后在个人库用 `pear-admin-laravel plugin download lagoon` 下载。付费主题仅限官方送审，购买入口暂未开放。

### 功能插件提交市场审核（v2.2.1 起）

用已验证的[市场账号](https://pear.davidhsiang.top/register)登录，在插件根目录执行以下命令。

```sh
pear-admin-laravel login
pear-admin-laravel plugin publish --driver sqlite --changelog "首次发布"
```

v2.2.2 起，`login` 默认记住登录。切换插件项目后可直接执行 `plugin publish`。再次运行 `login` 会验证已有会话。用 `login --force` 切换账号，`logout` 清除本机在该市场的登录和自动恢复设置。macOS 和 Linux 用户已有私有开发者凭据文件时，可用 `login --credentials-file <绝对路径>` 为 Pear 官网启用自动重新认证。

`plugin publish` 首次创建默认为公开免费，重新打包并等待市场校验后提交人工审核。默认数据库为 SQLite。若同一源码支持多个数据库，可指定 `--driver sqlite,postgres,mysql`。审核进度见[开发者工作台](https://pear.davidhsiang.top/developer)。

普通开发者可公开发布免费插件，也可通过 `plugin build` 在本地打包，无需登录或上传。从 v2.2.3 起，仅已验证的官方账号可以用 `plugin publish --access private` 创建私有插件，或用 `plugin publish --access paid --price 19.90` 创建付费商品。私有插件通过自动校验后仅官方作者本人可用 `plugin download article --driver sqlite` 下载。暂未开放购买。发布方式和售价创建后固定，旧市场不支持受限发布时命令会在上传前停止。
