# __PROJECT__

由 Pear Admin v2.0 生成的独立 Laravel for Rust 后台。登录、工作台、个人中心和组织权限管理随核心提供。

## 本机运行

准备 Rust 1.99+、Python 3.11+、Node.js 22.18+ 或 24.11+、npm 与 PostgreSQL 18。可用 `PEAR_PG_BIN` 指定 PostgreSQL 的 bin 目录。首次执行会初始化独立数据库、安装依赖并构建。多个工程同时运行时可设置 `PEAR_PORT` 和 `PEAR_PG_PORT`。

```sh
tools/pear-local start
```

从终端显示的地址打开后台，使用 `admin`、初始密码 `123456` 和图片验证码登录。请及时更改密码，勿将本机测试配置直接暴露到公网。

使用 `tools/pear-local stop` 停止应用，使用 `tools/pear-local test -- --test-threads=1` 运行测试。数据保存在 `storage/pear-local/`。本机启用的插件列在 `plugins/enabled.json`，部署时可用 `PEAR_PLUGINS` 追加，`PEAR_DISABLED_PLUGINS` 优先禁用。开发、安装及管理插件需要同版本的脚手架命令。部分插件的运行要求见各自的 `plugins/<id>/README.md`。

```sh
pear-admin-laravel plugin list
pear-admin-laravel plugin make article
tools/pear-local start
```

编辑 `plugins/<id>/` 的源码。改动插件资源、依赖或迁移之后执行 `pear-admin-laravel plugin sync`，再运行 `tools/pear-local start`。已迁移插件新增菜单时，再执行 `tools/pear-local artisan admin init` 增量补入，保留已有授权。已发布的副本由 `pear-project.json` 跟踪，请在插件目录内维护原件。仅安装自己信任的源码。卸载保留数据库记录。

[项目许可证](LICENSE.md) · [Pear Admin 原始许可证](resources/pear/LICENSE)
