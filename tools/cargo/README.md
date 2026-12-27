# Pear Admin · Laravel for Rust

使用三步向导创建独立的 Laravel for Rust 后台。选择 PostgreSQL、SQLite 或 MySQL，按需启用 Redis，设置初始管理员并勾选所需功能。

```sh
cargo install pear-admin-laravel --locked
pear-admin-laravel init my-admin
cd my-admin
pear-admin-laravel start
```

v2.2 的脚手架和本机测试邮箱均使用 Rust，无需安装 Python 或 curl。macOS 和 Linux 支持完整脚手架。Windows 原生支持 `login`、`logout`、`plugin init`、`plugin build`、`plugin publish` 和 `plugin download`，完整后台请使用 WSL。Cargo 发行包首次创建项目或读取内置插件库时，从 GitHub 下载固定提交快照，逐个校验模板的 SHA-256 后缓存。后续可离线复用。

### 创建项目

1. 在项目设置中填写项目目录名、系统显示名称和应用端口。再选择 PostgreSQL、SQLite 或 MySQL，按需启用 Redis。
2. 设置后台管理员账号并确认密码。
3. 在「插件市场」中按名称、功能或 ID 搜索插件。默认仅保留基础功能。点击「创建项目」时按所选数据库获取并校验插件，未选插件的源码不会写入项目。

使用 `pear-admin-laravel init --marketplace-url https://plugins.example.org/index.html` 可连接自己部署的可信市场，请先替换示例地址。也可以设置 `PEAR_MARKETPLACE_URL` 后直接运行 `pear-admin-laravel init`。没有配置市场时可用内置插件。加上 `--no-marketplace` 可跳过市场。

目录名用于项目文件夹和 Cargo 包名。显示名称用于登录页、后台页眉和浏览器标签，留空时使用目录名。也可跳过向导，在终端设置管理员。

```sh
pear-admin-laravel init test-admin --display-name "Test Admin 1.0" --minimal --db-driver sqlite
```

`--db-driver` 支持 `postgres`（默认）、`sqlite` 和 `mysql`。`--redis` 可让登录会话和缓存使用已有 Redis，默认地址为 `127.0.0.1:6379`，会话库号为 `0`，缓存库号为 `1`。数据库和 Redis 连接信息保存在 Git 忽略的 `storage/pear-local/settings.json`，该文件含明文密码，权限为 `0600`。

自动化创建时，按 `--db-password-stdin`、`--redis-password-stdin`、`--admin-password-stdin` 的顺序从标准输入读取密码，每个已指定的参数占一行。管理员密码需配合 `--admin-user`。

运行后台需要 Rust 1.99+、Node.js 和 npm。SQLite 无需单独安装数据库服务。本机独立 PostgreSQL 需要完整服务端。外接 PostgreSQL 或 MySQL 8.0 及以上版本时，请准备专用库和有迁移权限的账号。Redis 仅在启用时需要自行准备。执行 `pear-admin-laravel stop --all` 可停止项目服务和专用 PostgreSQL，保留数据。

从 v2.1.1 起，`pear-admin-laravel update --check` 只查询当前安装方式对应的最新版本。`pear-admin-laravel update` 会调用 Cargo 从 crates.io 升级到原安装目录并同步安装记录。独立安装的命令则从 GitHub Release 下载并校验预编译文件。详见[项目文档](https://github.com/DavidHSiang/pear-admin-laravel#更新脚手架)。

### 插件开发

在已有后台内执行 `pear-admin-laravel plugin make article` 即可添加示例页面。也可以在后台目录外创建独立插件。

```sh
pear-admin-laravel plugin init article
cd article
pear-admin-laravel plugin dev --watch
```

首次启动请设置开发管理员。`--watch` 会自动打开浏览器，并在重新构建成功后刷新页面。加上 `--no-open` 可手动打开地址。按 Ctrl+C 停止后，执行 `pear-admin-laravel plugin build` 打包。在目标后台根目录通过 `pear-admin-laravel plugin install --path ../article/dist/article-0.1.0.zip --enable` 安装，再执行 `pear-admin-laravel start`。也可通过 `plugin install --git` 安装可信的公开 GitHub 仓库。详见[插件指南](https://github.com/DavidHSiang/pear-admin-laravel/blob/main/docs/plugins.md)。

### 提交市场审核（v2.2.1 起）

用已验证的[市场账号](https://pear.davidhsiang.top/register)登录，在插件根目录执行以下命令。

```sh
pear-admin-laravel login
pear-admin-laravel plugin publish --driver sqlite --changelog "首次发布"
```

v2.2.2 起，`login` 默认记住登录。切换插件项目后可直接执行 `plugin publish`。再次运行 `login` 会验证已有会话。用 `login --force` 切换账号，`logout` 清除本机在该市场的登录。

`plugin publish` 首次创建默认为公开免费，重新打包并等待市场校验后提交人工审核。默认数据库为 SQLite。若同一源码支持多个数据库，可指定 `--driver sqlite,postgres,mysql`。审核进度见[开发者工作台](https://pear.davidhsiang.top/developer)。

普通开发者可公开发布免费插件，也可通过 `plugin build` 在本地打包，无需登录或上传。从 v2.2.3 起，仅已验证的官方账号可以用 `plugin publish --access private` 创建私有插件，或用 `plugin publish --access paid --price 19.90` 创建付费商品。私有插件通过自动校验后仅官方作者本人可用 `plugin download article --driver sqlite` 下载。暂未开放购买。发布方式和售价创建后固定，旧市场不支持受限发布时命令会在上传前停止。
