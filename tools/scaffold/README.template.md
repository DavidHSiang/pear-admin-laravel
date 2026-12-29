# __PROJECT__

由 Pear Admin 支持主题 API 1 的原生脚手架生成的独立 Laravel for Rust 后台。登录、工作台、个人中心和组织权限管理随核心提供。

## 系统显示名称

`pear-project.json` 的 `display_name` 决定登录页、后台页眉和浏览器标签的标题。创建时留空会使用项目目录名。修改后重新执行 `pear-admin-laravel start` 即可生效，项目目录和 Cargo 包名保持不变。可通过环境变量 `APP_NAME` 为不同部署环境覆盖显示名称。

## 本机运行

在 macOS 或 Linux 上准备 Rust 1.99+、Cargo、npm 和 Node.js（22.x ≥ 22.18、24.x ≥ 24.11 或 26 及以上）。脚手架和本机服务无需 Python。启动前请根据[项目的数据库类型](#数据库与-redis)准备相应服务。

在本项目根目录检查脚手架版本并启动项目。请使用 v2.2.4 或更新版本，以支持后台插件管理和应用市场。

```sh
pear-admin-laravel --version
pear-admin-laravel start
```

在新机器上可用 `cargo install pear-admin-laravel` 安装脚手架，或按[安装说明](https://github.com/DavidHSiang/pear-admin-laravel#项目脚手架)下载独立版。

首次启动安装依赖、构建并执行迁移。网页端口默认为 `18082`，可用 `PEAR_PORT` 临时覆盖。从终端显示的地址打开后台，使用创建项目时设置的管理员账号、密码和图片验证码登录。后台账号与数据库账号独立。首次迁移会从 `storage/pear-local/admin.json` 读取管理员账号和加盐密码哈希。该文件权限为 `0600`，已排除在 Git 之外，请妥善保管。

如果从 Git 克隆项目或自动生成源码时未提供管理员凭据，请在交互式终端运行 `pear-admin-laravel start`，按提示设置本机的初始管理员。已迁移的数据库仍沿用原有账号和密码。日常改密请使用后台「基本资料 → 更改密码」。普通重启或增量执行 `admin init` 会保留已修改的密码，`admin init --force` 会重置系统数据并重新使用初始凭据。

## 前后台账号与权限

前台和后台共用账号。首次初始化只创建配置的管理员，保留「管理员」和「普通用户」两个角色。通过第三方登录新注册的用户默认只能访问前台。账号名为 `admin` 不会自动获得管理权限。

管理员可在「用户访问权限」页面（`/system/user/access`）选择用户、分配后台角色或撤销后台访问。开通后台后，用户在授权有效期内享有永久会员权益。撤销后台访问会保留前台账号和已购买的会员记录。需要阻止用户登录整个站点时，选择「停用整个账号」。

## 数据库与 Redis

项目在创建时已选定数据库驱动。查看 `pear-project.json` 中的 `driver` 了解项目类型，省略时为 PostgreSQL。请只准备对应的数据库。更换连接参数不会转换代码和数据，也不会重置数据库账号或密码。

| 项目类型 | 启动要求 |
| --- | --- |
| PostgreSQL（默认） | 本机独立模式需要完整服务端，可用 `PEAR_PG_BIN` 指定服务端 `bin` 目录。首次启动自动创建实例，默认端口 `15433`、库名 `pear_app`、用户名 `pear_local`，密码留空则自动生成。已有 PostgreSQL 使用 `"mode": "external"`，默认端口 `5432`。可用 `PEAR_PG_PORT` 临时覆盖端口。 |
| SQLite（`sqlite`） | 无需另装数据库服务。首次启动会在 `storage/pear-local/` 下创建文件，默认 `pear_app.sqlite`。`database` 只填写文件名，支持 `.sqlite`、`.sqlite3` 和 `.db`。 |
| MySQL（`mysql`） | 需自行准备 MySQL 8.0 或更高版本，默认地址 `127.0.0.1:3306`。连接已有服务，密码必填。 |

本机设置保存在 `storage/pear-local/settings.json`。该文件含明文密码，权限为 `0600`，已排除在 Git 之外。新机器上缺少此文件时，PostgreSQL 和 SQLite 项目使用本机默认配置。MySQL 项目需先创建该文件。外接 PostgreSQL 和 MySQL 时请先创建专用库和有迁移权限的账号。

手动创建配置时，先执行 `mkdir -p -m 700 storage/pear-local`，保存后执行 `chmod 600 storage/pear-local/settings.json`。以下示例适用于 MySQL 项目，请替换连接信息。PostgreSQL 项目外接数据库时请填写 `"driver": "postgres"` 和相应端口。SQLite 项目可从 `{"driver":"sqlite","database":"pear_app.sqlite"}` 开始配置。

```json
{
  "driver": "mysql",
  "mode": "external",
  "host": "127.0.0.1",
  "db_port": 3306,
  "database": "pear_app",
  "username": "pear_dev",
  "password": "替换为数据库密码",
  "http_port": 18082
}
```

**Redis 可选。** 默认使用项目数据库存储登录会话和缓存。如需启用，请准备 Redis 服务，在 `settings.json` 顶层加入以下 `redis` 字段，按需填写用户名和密码。会话库号 `db` 和缓存库号 `cache_db` 需在服务端可用。删除整个 `redis` 字段即可关闭。配置变更后重新运行 `pear-admin-laravel start`，切换会话存储后可能需要重新登录。

```json
{
  "redis": {
    "host": "127.0.0.1",
    "port": 6379,
    "username": "",
    "password": "",
    "db": 0,
    "cache_db": 1
  }
}
```

## 启动与停机

在项目根目录使用以下命令。`tools/pear-local` 是兼容入口，会调用 `PATH` 中的 `pear-admin-laravel`。如果安装在其他位置，可将环境变量 `PEAR_ADMIN_CLI` 设为原生命令的绝对路径。

| 脚手架命令 | 兼容入口 | 效果 |
| --- | --- | --- |
| `pear-admin-laravel start` | `tools/pear-local start` | 构建、迁移并启动或重启应用及已启用的本机服务 |
| `pear-admin-laravel db` | `tools/pear-local db` | 启动本机专用 PostgreSQL，或用 `psql` 检查外接 PostgreSQL。SQLite 和 MySQL 查询迁移状态，均不执行迁移 |
| `pear-admin-laravel stop` | `tools/pear-local stop` | 停止应用和插件服务，保持数据库的运行状态 |
| `pear-admin-laravel stop --all` | `tools/pear-local stop --all` | 同时停止项目专用 PostgreSQL，保留数据。外部数据库和 Redis 继续运行 |

## 删除项目

如需永久删除，先将重要内容备份到项目目录外，再从项目根目录执行以下命令。

```sh
cd ..
pear-admin-laravel destroy __PROJECT__ --dry-run
pear-admin-laravel destroy __PROJECT__
```

预览不会停止服务。最后一条命令要求输入目录名确认，随后停止服务并**永久删除整个目录**，包括未提交的代码、上传文件、本机专用 PostgreSQL 数据目录和 SQLite 文件。外接 PostgreSQL、MySQL 和 Redis 的数据不受影响。

## 前台、后台与全站主题

进入「系统管理 → 主题管理」选择主题市场，或上传一个主题 ZIP。安装后可分别预览前台页面或后台登录、工作台和弹窗。全站主题能单独应用到一端，也可同时启用。默认前台保持原样，启用后已有首页插件仍然优先。应用时无需重新编译。请将私有目录 `storage/themes/` 和数据库一起备份，部署时挂载到应用项目目录的相同位置。

```sh
pear-admin-laravel theme doctor --target both
pear-admin-laravel theme list
```

使用 `pear-admin-laravel theme use 主题ID --target frontend` 切换前台，范围改为 `both` 可同时应用全站包。`pear-admin-laravel theme reset --target frontend` 恢复原页。

`pear-admin-laravel theme rollback` 恢复后台上一版，添加 `--target frontend` 可单独回退前台，`pear-admin-laravel theme reset` 切回梨青。当前和上一版受卸载保护。确认无需回退时，可在管理页选择上一版并放弃回退。市场不可用时仍可操作本地主题。

## 测试与插件

使用生成本项目的 Pear CLI 启动后，可从「系统管理 → 插件」浏览本地插件、上传 ZIP、安装、启用、停用和卸载。变更需要「插件」「管理插件」权限及当前账号密码。安装会编译并运行代码，请先确认插件来源。

在创建向导中勾选「应用市场」后即可在线安装和更新插件。若未勾选，可在「插件 → 上传安装」中选择独立插件 `appStore` 的 ZIP，安装并启用。拥有「应用市场」权限的用户可浏览市场。重新打开「插件」页即可检查版本，选择单个更新或全部更新。停用市场后本地管理仍然可用。

运行 `pear-admin-laravel update --check` 只检查版本。从 v2.1.1 起，`pear-admin-laravel update` 会按安装方式升级。Cargo 安装的命令通过 Cargo 从 crates.io 升级到原目录，独立版通过 GitHub Release 校验、备份并替换。两种方式均保留本项目的源码、插件和数据。

使用 `pear-admin-laravel test` 运行测试。测试不连接 Redis，各数据库的准备方式如下。

- PostgreSQL 使用本机隔离测试库，需要完整服务端。外接模式下可用 `PEAR_TEST_PG_PORT` 指定本机测试端口。
- SQLite 使用独立的 `storage/pear-local/pear_test_*.sqlite` 测试文件。
- MySQL 需在当前服务上创建专用测试库，例如 `pear_test_cli`。测试库名必须以 `pear_test_` 开头，账号还需有权限创建 `pear_test_cli_1` 等带编号的测试库副本。运行 `PEAR_TEST_MYSQL_DATABASE=pear_test_cli pear-admin-laravel test`。

从市场安装公开免费插件时，运行 `pear-admin-laravel plugin install <插件ID> --market --enable`。也可用 `--marketplace-url` 指定可信市场。脚手架会匹配当前数据库并校验安装包，已有同名插件时会停止。安装后重新运行 `pear-admin-laravel start`。

安装内置插件时，脚手架会按本项目的数据库类型提供相应的源码和迁移。使用 `plugin install --path` 安装本地插件时，请先确认其 SQL 和迁移兼容当前驱动。

本机启用的插件列在 `plugins/enabled.json`，部署时可用 `PEAR_PLUGINS` 追加，`PEAR_DISABLED_PLUGINS` 优先禁用。部分插件的运行要求见各自的 `plugins/<id>/README.md`。以下示例创建并启用一个文章管理页面。

```sh
pear-admin-laravel plugin list
pear-admin-laravel plugin make article
pear-admin-laravel start
```

编辑 `plugins/<id>/` 的源码。改动插件资源、依赖或迁移之后执行 `pear-admin-laravel plugin sync`，再运行 `pear-admin-laravel start`。已迁移插件新增菜单时，再执行 `pear-admin-laravel artisan admin init` 增量补入，保留已有授权。已发布的副本由 `pear-project.json` 跟踪，请在插件目录内维护原件。仅安装自己信任的源码。卸载保留数据库记录。

独立插件可在项目外用 `pear-admin-laravel plugin init article` 创建，进入插件目录后用 `plugin dev --watch` 开发、`plugin build` 打包。回到本项目后执行 `pear-admin-laravel plugin install --path ../article/dist/article-0.1.0.zip --enable`，或通过 `plugin install --git` 安装可信的公开 GitHub 仓库。重新运行 `pear-admin-laravel start` 生效。详见[插件指南](https://github.com/DavidHSiang/pear-admin-laravel/blob/main/docs/plugins.md)。

如果启用了邮件管理且未在终端设置 `MAIL_HOST`，启动命令会同时启动 Rust 本机测试收件箱。测试邮件保存在 `storage/pear-local/mailbox/new/`，不会对外投递。默认回环端口为 `11026`，可用 `PEAR_SMTP_PORT` 指定其他端口。

[项目许可证](LICENSE.md) · [Pear Admin 原始许可证](resources/pear/LICENSE)
