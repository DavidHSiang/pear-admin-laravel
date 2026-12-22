# __PROJECT__

由 Pear Admin v2.0 生成的独立 Laravel for Rust 后台。登录、工作台、个人中心和组织权限管理随核心提供。

## 本机运行

准备 Rust 1.99+、Python 3.11+、Node.js 22.18+ 或 24.11+ 和 npm。本机模式需要安装完整 PostgreSQL 服务端。启动脚本会跳过仅提供客户端工具的 libpq，也可用 `PEAR_PG_BIN` 指定完整服务端的 bin 目录。

在本项目根目录运行以下命令。

```sh
pear-admin-laravel start
```

该命令从脚手架 2.0.3 起提供。没有安装脚手架或使用较早版本时，也可运行 `tools/pear-local start`。

首次启动安装依赖、构建并执行迁移。使用「本机独立数据库」时会在项目内初始化独立的 PostgreSQL 实例，密码留空则自动生成。使用「已有 PostgreSQL」时，请提前创建专用数据库及有迁移权限的角色，启动脚本会直接迁移指定库。

如果创建时配置了连接信息，设置保存在 `storage/pear-local/settings.json`。该文件含明文密码，权限为 `0600`，已排除在 Git 之外。修改此文件不会重置数据库中的角色和密码。未配置时使用本机模式，默认库名 `pear_app`、用户名 `pear_local`、数据库端口 `15433`、网页端口 `18082`。可用 `PEAR_PORT`、`PEAR_PG_PORT` 临时覆盖网页和数据库端口。

从终端显示的地址打开后台，使用 `admin`、初始密码 `123456` 和图片验证码登录。请及时更改密码，勿将本机测试配置直接暴露到公网。

## 数据库与停机

在项目根目录使用脚手架 2.0.4 或更高版本，也可直接运行项目脚本。

| 脚手架命令 | 项目脚本 | 效果 |
| --- | --- | --- |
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

使用 `tools/pear-local test -- --test-threads=1` 运行测试。测试使用本机专用 PostgreSQL 测试库，可通过 `PEAR_TEST_PG_PORT` 指定外接模式下的本机测试端口。本机启用的插件列在 `plugins/enabled.json`，部署时可用 `PEAR_PLUGINS` 追加，`PEAR_DISABLED_PLUGINS` 优先禁用。开发、安装及管理插件需要同版本的脚手架命令。部分插件的运行要求见各自的 `plugins/<id>/README.md`。

```sh
pear-admin-laravel plugin list
pear-admin-laravel plugin make article
pear-admin-laravel start
```

编辑 `plugins/<id>/` 的源码。改动插件资源、依赖或迁移之后执行 `pear-admin-laravel plugin sync`，再运行 `pear-admin-laravel start`。已迁移插件新增菜单时，再执行 `tools/pear-local artisan admin init` 增量补入，保留已有授权。已发布的副本由 `pear-project.json` 跟踪，请在插件目录内维护原件。仅安装自己信任的源码。卸载保留数据库记录。

[项目许可证](LICENSE.md) · [Pear Admin 原始许可证](resources/pear/LICENSE)
