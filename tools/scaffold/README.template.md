# __PROJECT__

由 Pear Admin v2.1 原生脚手架生成的独立 Laravel for Rust 后台。登录、工作台、个人中心和组织权限管理随核心提供。

## 本机运行

在 macOS 或 Linux 上准备 Rust 1.99+、Cargo、npm 和 Node.js（22.x ≥ 22.18、24.x ≥ 24.11 或 26 及以上）。脚手架和本机服务无需 Python。本机独立数据库模式需要完整的 PostgreSQL 服务端。脚手架会跳过只有客户端工具的 libpq，也可用 `PEAR_PG_BIN` 指定服务端的 `bin` 目录。

在本项目根目录确认使用 v2.1 原生命令并启动项目。

```sh
pear-admin-laravel --version
pear-admin-laravel start
```

换到新机器后，请按[脚手架安装说明](https://github.com/DavidHSiang/pear-admin-laravel#项目脚手架)安装原生命令。crates.io 发布 2.1.0 之前，请在脚手架源码仓库的根目录运行 `cargo install --path tools --locked`，安装后再切回本项目。

首次启动安装依赖、构建并执行迁移。使用「本机独立数据库」时会在项目内初始化独立的 PostgreSQL 实例，密码留空则自动生成。使用「已有 PostgreSQL」时，请提前创建专用数据库及有迁移权限的角色，启动命令会直接迁移指定库。

如果创建时配置了连接信息，设置保存在 `storage/pear-local/settings.json`。该文件含明文密码，权限为 `0600`，已排除在 Git 之外。修改此文件不会重置数据库中的角色和密码。未配置时使用本机模式，默认库名 `pear_app`、用户名 `pear_local`、数据库端口 `15433`、网页端口 `18082`。可用 `PEAR_PORT`、`PEAR_PG_PORT` 临时覆盖网页和数据库端口。

从终端显示的地址打开后台，使用 `admin`、初始密码 `123456` 和图片验证码登录。请及时更改密码，勿将本机测试配置直接暴露到公网。

## 数据库与停机

在项目根目录使用以下命令。`tools/pear-local` 是兼容入口，会调用 `PATH` 中的 `pear-admin-laravel`。如果安装在其他位置，可将环境变量 `PEAR_ADMIN_CLI` 设为原生命令的绝对路径。

| 脚手架命令 | 兼容入口 | 效果 |
| --- | --- | --- |
| `pear-admin-laravel start` | `tools/pear-local start` | 构建、迁移并启动或重启应用及已启用的本机服务 |
| `pear-admin-laravel db` | `tools/pear-local db` | 启动本机专用数据库，或用 `psql` 检查外接数据库连接，不执行应用迁移 |
| `pear-admin-laravel stop` | `tools/pear-local stop` | 停止应用和插件服务，保持数据库的运行状态 |
| `pear-admin-laravel stop --all` | `tools/pear-local stop --all` | 同时停止项目专用 PostgreSQL，保留数据，不停止外接数据库 |

## 删除项目

如需永久删除，先将重要内容备份到项目目录外，再从项目根目录执行以下命令。

```sh
cd ..
pear-admin-laravel destroy __PROJECT__ --dry-run
pear-admin-laravel destroy __PROJECT__
```

预览不会停止服务。最后一条命令要求输入目录名确认，随后停止服务并**永久删除整个目录**，包括未提交的代码、上传文件和本机专用数据库。外接 PostgreSQL 及其数据不受影响。

## 测试与插件

运行 `pear-admin-laravel update --check` 可检查脚手架版本。运行 `pear-admin-laravel update` 会在有新正式版时自动校验、备份并升级本机命令，保留本项目的源码、插件和数据。

使用 `pear-admin-laravel test` 运行测试。即使项目连接外部数据库，测试也使用本机独立的 PostgreSQL 测试库，需要完整服务端。外接模式下可用 `PEAR_TEST_PG_PORT` 指定本机测试端口。

本机启用的插件列在 `plugins/enabled.json`，部署时可用 `PEAR_PLUGINS` 追加，`PEAR_DISABLED_PLUGINS` 优先禁用。部分插件的运行要求见各自的 `plugins/<id>/README.md`。以下示例创建并启用一个文章管理页面。

```sh
pear-admin-laravel plugin list
pear-admin-laravel plugin make article
pear-admin-laravel start
```

编辑 `plugins/<id>/` 的源码。改动插件资源、依赖或迁移之后执行 `pear-admin-laravel plugin sync`，再运行 `pear-admin-laravel start`。已迁移插件新增菜单时，再执行 `pear-admin-laravel artisan admin init` 增量补入，保留已有授权。已发布的副本由 `pear-project.json` 跟踪，请在插件目录内维护原件。仅安装自己信任的源码。卸载保留数据库记录。

如果启用了邮件管理且未在终端设置 `MAIL_HOST`，启动命令会同时启动 Rust 本机测试收件箱。测试邮件保存在 `storage/pear-local/mailbox/new/`，不会对外投递。默认回环端口为 `11026`，可用 `PEAR_SMTP_PORT` 指定其他端口。

[项目许可证](LICENSE.md) · [Pear Admin 原始许可证](resources/pear/LICENSE)
