# Pear Admin · Laravel for Rust

使用三步向导创建独立的 Laravel for Rust 后台。选择 PostgreSQL、SQLite 或 MySQL，按需启用 Redis，设置初始管理员并勾选所需功能。

```sh
cargo install pear-admin-laravel --locked
pear-admin-laravel init my-admin
cd my-admin
pear-admin-laravel start
```

v2.1 的脚手架和本机测试邮箱均使用 Rust，无需安装 Python 或 curl。支持 macOS 和 Linux。Cargo 发行包首次创建项目或读取内置插件库时，从 GitHub 下载固定提交快照，逐个校验模板的 SHA-256 后缓存。后续可离线复用。

### 创建项目

1. 填写项目名和应用端口，在下拉框中选择 PostgreSQL、SQLite 或 MySQL。需要 Redis 时打开「启用 Redis」并配置连接。
2. 设置后台管理员账号并确认密码。
3. 选择数据字典、图片上传、邮件管理、日志管理、系统监控等模块。未选插件的源码不会写入项目。

也可跳过向导，在终端设置管理员。以下命令创建一个使用 SQLite 的精简后台。

```sh
pear-admin-laravel init lite-admin --minimal --db-driver sqlite
```

`--db-driver` 支持 `postgres`（默认）、`sqlite` 和 `mysql`。`--redis` 可让登录会话和缓存使用已有 Redis，默认地址为 `127.0.0.1:6379`，会话库号为 `0`，缓存库号为 `1`。数据库和 Redis 连接信息保存在 Git 忽略的 `storage/pear-local/settings.json`，该文件含明文密码，权限为 `0600`。

自动化创建时，按 `--db-password-stdin`、`--redis-password-stdin`、`--admin-password-stdin` 的顺序从标准输入读取密码，每个已指定的参数占一行。管理员密码需配合 `--admin-user`。

运行后台需要 Rust 1.99+、Node.js 和 npm。SQLite 无需单独安装数据库服务。本机独立 PostgreSQL 需要完整服务端。外接 PostgreSQL 或 MySQL 8.0 及以上版本时，请准备专用库和有迁移权限的账号。Redis 仅在启用时需要自行准备。执行 `pear-admin-laravel stop --all` 可停止项目服务和专用 PostgreSQL，保留数据。

从 v2.1.1 起，`pear-admin-laravel update --check` 只查询当前安装方式对应的最新版本。`pear-admin-laravel update` 会调用 Cargo 从 crates.io 升级到原安装目录并同步安装记录。独立安装的命令则从 GitHub Release 下载并校验预编译文件。详见[项目文档](https://github.com/DavidHSiang/pear-admin-laravel#更新脚手架)。
