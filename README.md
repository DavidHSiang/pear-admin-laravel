<p align="center">
  <img src="public/static/system/admin/images/logo-vue.png" width="64" alt="Pear Admin">
</p>

<h1 align="center">Pear Admin · Laravel for Rust</h1>

<p align="center">
  <a href="#项目脚手架">项目脚手架</a> ·
  <a href="#插件市场">插件市场</a> ·
  <a href="#快速开始">快速开始</a> ·
  <a href="#内置功能">内置功能</a> ·
  <a href="#界面预览">界面预览</a> ·
  <a href="#可选插件">可选插件</a> ·
  <a href="docs/reference/acceptance.md">验收记录</a>
</p>

## 项目简介

Pear Admin v2.2 是一套基于 Rust 的后台管理系统和项目脚手架。核心内置用户、角色和权限管理，支持按角色分配菜单与按钮权限。

后端使用 Laravel for Rust 0.3.0，登录页使用 Inertia、React 和 TypeScript，工作台沿用 Pear Admin Layui 的多页签、主题和弹窗交互。运行本项目无需安装 Flask。

v2.1 将脚手架迁移到 Rust。创建项目时可选择需要的功能，生成后也能增删插件。详见[插件开发与升级](docs/plugins.md)、[v2.1 实现与验收](docs/v2.1.md)和[v2.0 历史记录](docs/v2.0.md)。

标签 `v1.0` 对应首个验收版本，功能和界面以 [Pear Admin Flask](https://gitee.com/lunarlanding/pear-admin-flask) 的 [`master@97eda740`](https://gitee.com/lunarlanding/pear-admin-flask/blob/97eda740fee635740f145757a6ced9488f9e6174/README.md) 为参照。

v2.2.4 支持[主题插件](#主题插件)。管理员可以分别设置前台和后台，也可以一次应用全站主题。两个范围分别保留回退记录。现有 v2.2.3 用户请先阅读[旧工程升级说明](docs/themes.md#升级旧工程)。

## 项目脚手架

用 `pear-admin-laravel init` 可以在浏览器中选择功能，生成一个独立的 Laravel for Rust 后台。要直接运行仓库里的完整后台，请看[快速开始](#快速开始)。

> **v2.2.4** 的创建向导默认连接 [Pear 官网](https://pear.davidhsiang.top/store)。第三步勾选[应用市场](https://pear.davidhsiang.top/store/plugins/appStore)，即可从新项目后台安装和更新插件。

### 安装 v2.2.4 原生脚手架

命令行、向导服务、插件管理和本机测试邮箱均由 Rust 实现，安装和运行无需 Python。macOS 和 Linux 支持完整脚手架。Windows 原生支持登录、退出、创建独立插件、打包、发布和下载，完整后台请使用 WSL。查看 [v2.2.4 中文更新说明](https://github.com/DavidHSiang/pear-admin-laravel/releases/tag/v2.2.4)。

#### 直接下载安装（推荐）

无需克隆仓库。请下载适合自己平台的安装文件和同一行的校验文件，放在同一目录。

| 适用平台 | v2.2.4 安装文件 | SHA-256 |
| --- | --- | --- |
| Apple 芯片的 Mac | [原生可执行文件](https://github.com/DavidHSiang/pear-admin-laravel/releases/download/v2.2.4/pear-admin-laravel-aarch64-apple-darwin) | [下载校验文件](https://github.com/DavidHSiang/pear-admin-laravel/releases/download/v2.2.4/pear-admin-laravel-aarch64-apple-darwin.sha256) |
| Windows x64 插件开发 | [原生可执行文件](https://github.com/DavidHSiang/pear-admin-laravel/releases/download/v2.2.4/pear-admin-laravel.exe) | [下载校验文件](https://github.com/DavidHSiang/pear-admin-laravel/releases/download/v2.2.4/pear-admin-laravel.exe.sha256) |
| macOS、Linux 或 Windows，已安装 Rust 和 Cargo | [Cargo 源码包](https://github.com/DavidHSiang/pear-admin-laravel/releases/download/v2.2.4/pear-admin-laravel-2.2.4.crate) | [下载校验文件](https://github.com/DavidHSiang/pear-admin-laravel/releases/download/v2.2.4/pear-admin-laravel-2.2.4.crate.sha256) |

**Windows x64** 可用 PowerShell 的 `Get-FileHash .\pear-admin-laravel.exe` 核对 SHA-256。将可执行文件放入已加入用户 PATH 的目录后，在插件目录执行 `pear-admin-laravel login` 和 `pear-admin-laravel plugin publish`。

**Apple 芯片的 Mac** 可在下载目录直接校验并安装。v2.2.4 可执行文件已内嵌向导、核心模板和九个内置插件。

```sh
shasum -a 256 -c pear-admin-laravel-aarch64-apple-darwin.sha256 &&
chmod +x pear-admin-laravel-aarch64-apple-darwin &&
./pear-admin-laravel-aarch64-apple-darwin install
```

默认安装到 `~/.local/bin`，可使用 `install --bin-dir <目录>` 指定其他位置。已有旧版单文件的用户请参阅[更新脚手架](#更新脚手架)。

**用 Cargo 源码包安装**时，在下载目录中执行以下命令。Linux 上也可用 `sha256sum -c` 校验。

```sh
shasum -a 256 -c pear-admin-laravel-2.2.4.crate.sha256 &&
tar -xzf pear-admin-laravel-2.2.4.crate &&
cargo install --path pear-admin-laravel-2.2.4 --locked
```

#### 通过 Cargo 安装

在任意目录执行以下命令即可安装 [crates.io 上的最新正式版](https://crates.io/crates/pear-admin-laravel/versions)。

```sh
cargo install pear-admin-laravel
```

Cargo 发行版首次创建项目、列出插件或安装内置插件时，会从 GitHub 下载约 26 MiB 的固定提交快照。脚手架逐个校验模板文件的 SHA-256，默认缓存到 `~/.local/share/pear-admin-laravel/templates/`。可通过绝对路径 `XDG_DATA_HOME` 更改数据目录。缓存通过校验后可离线复用。构建项目仍需下载或提前缓存 Cargo 和 npm 依赖。

如果已克隆仓库，在仓库根目录执行 `cargo install --path tools --locked` 即可安装内嵌模板的脚手架。也可直接执行 `./pear-admin-laravel init`。

#### 确认安装

```sh
command -v pear-admin-laravel
pear-admin-laravel --version
```

使用上方的 v2.2.4 附件时应显示 `pear-admin-laravel 2.2.4`。若仍显示旧版，请检查 PATH 中 `~/.local/bin` 和 `~/.cargo/bin` 的先后顺序。

### 更新脚手架

从 2.0.x 升级时，Cargo 用户可按上面的方式重新安装。对于 `~/.local/bin` 下的旧版单文件，请先执行 `command -v pear-admin-laravel` 确认路径。Apple 芯片的 Mac 用户下载并校验新版可执行文件后，在下载目录执行以下命令，脚手架会先备份旧命令。

```sh
chmod +x pear-admin-laravel-aarch64-apple-darwin
./pear-admin-laravel-aarch64-apple-darwin install --upgrade
pear-admin-laravel --version
```

从 **v2.1.1** 起，脚手架会根据当前命令的安装记录选择升级方式。先用 `--check` 查看检查来源和可用版本，确认后再运行第二条命令。

```sh
pear-admin-laravel update --check
pear-admin-laravel update
```

| 安装方式 | `update` 的行为 |
| --- | --- |
| Cargo 安装，包括 `--root` 指定的目录 | 从 crates.io 选择未撤回的最新稳定版，由 Cargo 安装到原目录并同步安装记录。需要可用的 Cargo。 |
| 独立可执行文件或通过 `install` 复制的命令 | 从 [GitHub Release](https://github.com/DavidHSiang/pear-admin-laravel/releases/latest) 下载对应平台的预编译文件，校验 SHA-256、平台和版本，备份旧文件后替换。 |

`--check` 只查询版本。没有新版时不会重新安装或降级。Cargo 升级失败时不会改用 GitHub 覆盖文件。两种方式均保留现有工程、配置和数据库。

通过 `cargo install --path` 安装的命令也由 Cargo 管理，执行升级时会切换到 crates.io 正式版。要继续跟随本地源码，请在源码根目录重新执行 `cargo install --path tools --locked`。使用 Git 或其他注册表安装的版本，请沿用原安装命令升级。

**从 v2.1.0 升级的 Cargo 用户**请先执行一次 `cargo install pear-admin-laravel`。旧版 `update` 只检查 GitHub，升级到当前版本后即可用 `pear-admin-laravel update` 从 crates.io 升级。

**已有 v2 工程**可使用新版命令。升级 CLI 不会改写已生成的宿主源码。需要后台「插件」管理或「应用市场」时，请使用 v2.2.4 新建项目或先合并相应的宿主改动。进入工程目录运行 `pear-admin-laravel stop`，再运行 `pear-admin-laravel start`。保留自定义端口时，在启动前设置原有的 `PEAR_PORT`。旧工程里的 Python 启动脚本不会自动重写，安装新版邮件插件后请始终使用原生命令启动本机测试邮箱。自定义插件的 `tools/local.py` 不再执行，迁移方式见[插件指南](docs/plugins.md)。

### 创建项目

切换到存放新项目的父目录，运行以下命令。

```sh
pear-admin-laravel init
```

本机向导分三步。可以点「上一步」修改配置，已填写的内容和模块选择会保留。只有最后点击「创建项目」才会写入项目目录。

1. **[项目与数据库](docs/scaffold-database.png)**　在「项目设置」中填写项目目录名、系统显示名称和应用端口。再选择 PostgreSQL、SQLite 或 MySQL，按需启用 Redis。点击「下一步」检查目录冲突和配置格式。
2. **[管理员](docs/scaffold-admin.png)**　设置登录账号，输入至少 8 个字符的密码并再次确认。账号支持中文，最多 64 个字符。新项目只创建这里指定的管理员，保留「管理员」和「普通用户」两个角色供后续分配。
3. **[插件市场](docs/scaffold-market.png)**　默认仅启用基础功能。按名称、功能或 ID 搜索，按分类筛选，再勾选所需插件。点击「创建项目」时，脚手架会按第一步的数据库下载、校验并安装所选市场插件。「按需启用」组只安装源码，稍后可以手动启用。

> v2.2.4 提供九个内置插件，图库已拆分为[独立市场插件](#安装独立图库)。交互向导默认读取 [Pear 官网](https://pear.davidhsiang.top/store) 的公开目录，创建时只下载勾选的安装包。可[改用其他市场](#创建项目时勾选)，也可用 `--no-marketplace` 仅查看内置插件。

**项目命名**　项目目录名决定文件夹和 Cargo 包名，默认 `my-admin`，以小写字母开头，最多 64 位，可用小写字母、数字、短横线和下划线。系统显示名称用于登录页、后台页眉和浏览器标签，最多 64 个字符，留空时使用目录名。应用端口用于访问后台，与数据库端口独立。

从 v2.1.2 起，可在打开向导时预填目录名和显示名称。例如，下面的命令将目录名设为 `test-admin`，将登录页、后台页眉和浏览器标题设为 **Test Admin 1.0**。

```sh
pear-admin-laravel init test-admin --display-name "Test Admin 1.0"
```

准备好[运行环境](#准备环境)后，按页面提示进入新目录并启动。

```sh
cd test-admin
pear-admin-laravel start
```

打开终端打印的地址，用第 2 步设置的账号、密码和图片验证码登录。首次迁移从本机的 `storage/pear-local/admin.json` 读取初始账号和加盐密码哈希。该文件权限为 `0600`，已排除在 Git 之外。重启不会重置密码，升级脚手架也不会改动已有工程的账号。

从 v2.1.1 起，新项目不再预设管理员密码。升级脚手架不会修改已有项目的登录账号和密码。

![向导中的插件市场，显示数据库版本对应的安装包大小及已选插件](docs/scaffold-market.png)

选择页仅监听本机，15 分钟后或创建成功后自动关闭服务。浏览器未自动打开时可复制终端中的地址。使用 `--no-open` 可只打印地址。创建时 Cargo 会优先使用本机缓存，缺少依赖索引时需要联网。

### 数据库与端口

脚手架会按所选数据库生成对应的 Laravel 驱动、迁移和插件代码。想先在本机试用且无需配置数据库服务时，可选择 **SQLite**。默认选项仍为本机独立 PostgreSQL。

| 数据库 | 连接和首次启动 |
| --- | --- |
| 本机独立 PostgreSQL | 默认 `127.0.0.1:15433`。脚手架在项目内初始化实例，创建数据库 `pear_app` 和角色 `pear_local`。密码留空时自动生成。 |
| 已有 PostgreSQL | 默认端口 `5432`。填写主机、专用库名、用户名和密码。 |
| SQLite | 仅填写文件名，默认 `pear_app.sqlite`。首次启动在 `storage/pear-local/` 下创建文件。支持 `.sqlite`、`.sqlite3` 和 `.db`，不能填写路径。 |
| 已有 MySQL 8.0 或更高版本 | 默认 `127.0.0.1:3306`，用户名预填 `root`。请使用有迁移权限的项目专用账号，填写专用库名和密码。 |

网页默认监听 `127.0.0.1:18082`。向导会为网页和本机独立 PostgreSQL 建议可用端口。数据库账号与后台管理员账号相互独立。向导只校验配置格式，首次启动会执行迁移。请提前为外接数据库准备专用空库和有迁移权限的账号。接入已有数据的库前请先备份。

### 可选 Redis

三种数据库都可配合 Redis 使用。默认关闭时，登录会话和缓存保存在项目数据库。打开「启用 Redis」后，请提供可用的 Redis 服务，默认连接 `127.0.0.1:6379`，用户名和密码可留空。会话库号默认为 `0`，缓存库号默认为 `1`。请填写服务端已配置的库号。业务数据仍保存在创建时选择的数据库中。

数据库和 Redis 的连接信息以明文保存到项目内的 `storage/pear-local/settings.json`，权限为 `0600`，Git 已忽略该目录。请勿分享该文件或包含它的压缩包。可按[配置示例](tools/scaffold/README.template.md#数据库与-redis)在此文件中添加或删除 `redis` 对象后重启应用。切换会话存储后可能需要重新登录。数据库类型在生成时确定，修改连接配置不会切换数据库驱动或重置已有账号密码。

### 选择范围

每个项目都保留 Laravel 的初始化结构、`.agents/skills/`、`AGENTS.md` 和 `CLAUDE.md`，以及登录、工作台、个人中心、用户、角色和权限管理。

> 从 v2.1.3 起，「部门管理」默认不勾选。创建时可用 `pear-admin-laravel init team-admin --plugins dept`，也可在基础项目中执行 `pear-admin-laravel plugin install dept --enable` 后重启应用。v2.1.2 及以前生成的项目和仓库演示后台仍内置部门管理，无需重复安装。

| 可选内容 | 命令行名称 | 关联功能 |
| --- | --- | --- |
| 部门管理 | `dept` | 部门树、用户所属部门与按部门筛选 |
| 数据字典 | `dict` | 字典分类与字典项 |
| 邮件管理 | `mail` | 邮件发送、发送记录与本机测试邮箱 |
| 日志管理 | `log` | 登录记录、操作日志与个人中心登录记录 |
| 系统监控 | `monitor` | CPU、内存与磁盘信息 |
| [可选插件](#可选插件) | `helloworld`、`replacePage`、`realip`、`giftManager` | 分别选择插件源码，`realip` 依赖 `log` |

生成器先写入核心，再复制勾选的插件，生成相应路由注册、页面、数据库迁移、菜单权限、专用依赖和测试。未勾选的插件源码不会进入新工程。生成结果不会复制原仓库的 Git 历史、本地配置、运行数据、GSD 记录或脚手架本身。

v2.2.4 的 `--all` 会安装九个内置插件。前五项随项目启用，后四项按需启用。每个工程的启用列表保存在 `plugins/enabled.json`。停用保留源码，卸载将源码备份到工程外并移除注册和发布文件，两种操作都保留已有数据库记录。

### 无界面创建

下面的命令分别创建三个项目。用 `--plugins` 或其别名 `--modules` 只写入列出的插件。脚手架会在终端询问后台管理员账号和密码。可用 `--admin-user` 指定账号，密码输入时不回显。

```sh
pear-admin-laravel init basic-admin --minimal
pear-admin-laravel init sales-admin --plugins dict,mail --admin-user sales.owner
pear-admin-laravel init full-admin --all
```

用命令行指定数据库时，需要同时提供项目目录和 `--minimal`、`--all` 或 `--plugins` 之一。以下示例分别使用 SQLite、本机独立 PostgreSQL、已有 PostgreSQL 和已有 MySQL。外接数据库会在终端提示输入密码。

```sh
pear-admin-laravel init demo-admin --minimal --db-driver sqlite --db-name demo.db
pear-admin-laravel init office-admin --minimal --db-name office --db-user office_dev --db-port 15434 --port 18083
pear-admin-laravel init team-admin --all --db-mode external --db-host 127.0.0.1 --db-port 5432 --db-name team --db-user team_dev --port 18084
pear-admin-laravel init shop-admin --plugins dict,log --db-driver mysql --db-name shop --db-user shop_dev
```

加上 `--redis` 可连接已有 Redis。以下示例使用本机免密服务。Redis 需要 ACL 用户名时，添加 `--redis-user`。需要密码时，使用向导或通过 `--redis-password-stdin` 从标准输入读取。

```sh
pear-admin-laravel init cache-admin --minimal --db-driver sqlite \
  --redis --redis-host 127.0.0.1 --redis-port 6379 --redis-db 0 --redis-cache-db 1
```

自动化创建时，密码按 **数据库、Redis、后台管理员** 的顺序从标准输入读取，每个启用的参数占一行，依次对应 `--db-password-stdin`、`--redis-password-stdin` 和 `--admin-password-stdin`。管理员密码参数需配合 `--admin-user`。请勿把明文密码写进命令行参数。无终端且未传管理员参数时仍可生成源码，首次在交互式终端执行 `pear-admin-laravel start` 时再设置账号和密码。

启动时可用 `PEAR_PORT` 临时覆盖应用端口，`PEAR_PG_PORT` 仅覆盖 PostgreSQL 端口。更换正在运行的本机数据库端口前，请先[停止项目和专用数据库](#重启与停止)。

### 生成后增删功能

使用 v2.2.4 创建的项目（包括 `--minimal`）自带「系统管理 → 插件」。用同一版 CLI 启动项目，就能在后台上传 ZIP、安装、启用、停用、卸载和恢复插件。浏览需要「插件」权限，执行变更还需要「管理插件」权限和当前账号密码。请只安装可信来源的插件，安装会编译并运行原生代码。

「系统管理 → 应用市场」由独立插件 [appStore](https://pear.davidhsiang.top/store/plugins/appStore) 提供。当前仓库已安装启用。使用 v2.2.4 CLI 创建项目时，在向导第三步勾选已上架的「应用市场」即可随项目启用。已有「插件」管理功能的项目也可在「插件 → 上传安装」中选择该插件的 ZIP，核对信息并安装，再点「启用」。停用或卸载市场后，本地插件管理仍可使用。

市场按项目的数据库类型获取可安装的包。拥有「应用市场」权限时，打开或刷新「插件」页会自动检查更新。可逐个更新或选择「全部更新」。Pear 会核对版本和摘要、保留原启停状态，并在变更后重载服务。若重载失败，系统会尝试恢复源码和配置，已执行的数据库迁移需要另行处理。

在刚创建的 `basic-admin` 目录中执行以下命令。最后一条命令会重新编译并迁移数据库。

```sh
pear-admin-laravel plugin list
pear-admin-laravel plugin install log --enable
pear-admin-laravel plugin install realip
pear-admin-laravel plugin enable realip
pear-admin-laravel plugin make article
pear-admin-laravel start
```

安装内置插件时，脚手架会按项目的数据库类型生成对应代码。通过 `plugin install --path` 安装的自定义插件需自行适配该数据库。登录后可在系统管理菜单打开 `article` 页面。需要停用时执行 `pear-admin-laravel plugin disable article`，需要移除源码时执行 `pear-admin-laravel plugin uninstall article`，随后重启。查看[插件指南](docs/plugins.md)了解本地安装、开发、依赖和升级。

### 主题插件

v2.2.4 后台内置「系统管理 → 主题管理」。创建向导第三步可分别选择前台、后台或全站主题。默认前台保持原样，后台使用梨青。已有项目可从主题市场安装，或离线上传 ZIP 后预览。

[青林](examples/themes/theme-grove/) 只改变前台。[潮汐](examples/themes/theme-tide/) 可同时改变前后台，也能只用于其中一端。参见[创建和切换示例](docs/themes.md#选择适用范围)。

从本仓库根目录试用[海盐蓝](examples/themes/theme-sea/)或[暮紫](examples/themes/theme-dusk/)。以下命令构建本地脚手架，并在新建的 SQLite 项目中启用海盐蓝。

```sh
cargo build --locked --manifest-path tools/Cargo.toml
export PATH="$PWD/tools/target/debug:$PATH"
(cd examples/themes/theme-sea && pear-admin-laravel plugin build)
pear-admin-laravel init sea-admin --minimal --db-driver sqlite --no-marketplace \
  --theme examples/themes/theme-sea/dist/theme-sea-1.0.0.zip
cd sea-admin
pear-admin-laravel start
```

开发自己的主题可用 `pear-admin-laravel plugin init lagoon --kind theme`，在主题目录中运行 `pear-admin-laravel plugin dev --watch`。详见[主题创作、发布与运维](docs/themes.md)和[前后台主题实施计划](docs/theme-scopes.md)。

### 独立开发插件

从 v2.2.0 起，可以在后台项目之外创建独立插件。在已有工程中，仍可用 `plugin make` 创建插件。

```sh
pear-admin-laravel plugin init article
cd article
pear-admin-laravel plugin dev --watch
```

首次启动时设置开发管理员。服务就绪后会自动打开默认浏览器，登录后在「系统管理」打开 `article`。每次保存源码并重新构建成功后，浏览器会自动刷新。使用 `--watch --no-open` 可手动打开终端显示的地址。按 Ctrl+C 停止，再运行 `pear-admin-laravel plugin build`，得到 `dist/article-0.1.0.zip`。

在目标后台根目录选择一种方式安装，同一个插件只需安装一次。

```sh
pear-admin-laravel plugin install --path ../article/dist/article-0.1.0.zip --enable
```

也可从公开的 GitHub 仓库安装，替换下面的仓库名和标签。

```sh
pear-admin-laravel plugin install --git https://github.com/OWNER/article.git --rev v0.1.0 --enable
```

安装后执行 `pear-admin-laravel start`。请只安装已审查的源码，详见[独立开发与分发](docs/plugins.md#独立开发与分发)。

## 插件市场

### 安装独立图库

v2.2.4 已将图库拆到独立项目 `pear-gallery`，保留插件 ID `photo`。内置插件、离线目录和 `--all` 均不包含图库。以下命令适用于支持统一账号和 `Hooks::frontend_link` 的新版宿主及脚手架。

新建项目时，连接官方市场，在向导中选择 PostgreSQL 或 SQLite，再勾选「图库管理」。MySQL 暂无适配包。

```sh
pear-admin-laravel init my-admin --marketplace-url https://pear.davidhsiang.top/marketplace/
```

已有兼容项目可在根目录安装并启用，重启后在 `/system/file/` 管理图片和相册。访客图库 `/photos` 默认关闭。

```sh
pear-admin-laravel plugin install photo --market --enable
pear-admin-laravel start
```

`--market` 按项目数据库类型下载并校验公开免费包。可用 `--marketplace-url` 或 `PEAR_MARKETPLACE_URL` 指定可信市场。未找到适配包或已安装同名插件时，命令会停止，不会覆盖文件。

已安装的旧版 `photo` 可继续使用。升级脚手架不会更新已有项目源码。迁移前请备份数据库、`storage/app/pear-photos/` 和插件源码，先在项目副本中确认宿主兼容和新包可用，再用 `pear-admin-laravel plugin uninstall photo` 移除旧版并按上面的步骤安装。按需运行 `pear-admin-laravel artisan admin init` 补齐新增权限，再向相应角色授权。

### 发布自己的插件

从 v2.2.1 起，可以直接向[插件市场](https://pear.davidhsiang.top/store)送审。先用已验证邮箱的[开发者账号](https://pear.davidhsiang.top/register)登录，再在包含 `plugin.toml` 的插件目录执行发布。

```sh
pear-admin-laravel login
pear-admin-laravel plugin publish
```

从 v2.2.2 起，`login` 默认记住登录。切换插件项目后可直接执行 `plugin publish`，再次运行 `login` 也能复用同一市场的有效会话。用 `login --force` 切换账号，`logout` 清除本机登录。

公开发布会重新打包源码、上传、等待校验并提交人工审核。默认提交 SQLite 包。若同一份源码已在多个数据库上验证，可使用 `--driver sqlite,postgres,mysql`。审核通过后才会上架，可在[开发者工作台](https://pear.davidhsiang.top/developer)查看进度。详见[登录与送审](docs/plugins.md#登录与送审)。

只想在本地留存插件时，执行 `pear-admin-laravel plugin build` 即可在 `dist/` 生成源码包，无需登录或上传。普通开发者可向市场发布免费插件。

从 v2.2.3 起，已验证的官方账号可在新插件目录执行 `pear-admin-laravel plugin publish --access private`。校验通过后插件直接存入[个人插件库](https://pear.davidhsiang.top/developer/library)，仅官方作者本人可见和下载。首次发布省略 `--access` 会创建公开免费插件，创建后不能更改发布方式。

官方账号也可提交付费商品审核，暂未开放购买。详见[私有插件下载和付费商品送审](docs/plugins.md#个人插件库和官方付费商品)。

### 创建项目时勾选

使用 v2.2.4 运行 `pear-admin-laravel init` 时会读取官网目录。若要切换到本机已启动的演示市场，可执行以下命令。

```sh
pear-admin-laravel init my-admin --marketplace-url http://127.0.0.1:18082/marketplace/index.html
```

也可以在终端设置 `PEAR_MARKETPLACE_URL` 后直接运行 `pear-admin-laravel init`。命令行参数优先。只使用可信的市场，远程地址须为 HTTPS。`--no-marketplace` 可跳过市场，仅使用内置插件。

v2.2.4 支持独立的 Pear Admin Marketplace v1.0。维护者可在编译时指定默认 HTTPS 市场。新插件审核发布后，重新打开向导即可看到。后台入口与向导可分别配置和回退。v2.2.3 原发行版的创建向导默认使用内置插件，详见[配置与回退](marketplace/README.md#独立市场接入与回退)。

### 独立站与管理后台

要独立部署静态插件目录，可下载 [v2.2.4 静态市场 ZIP](https://github.com/DavidHSiang/pear-admin-laravel/releases/download/v2.2.4/pear-plugin-marketplace-2.2.4.zip) 和 [SHA-256 校验文件](https://github.com/DavidHSiang/pear-admin-laravel/releases/download/v2.2.4/pear-plugin-marketplace-2.2.4.zip.sha256)。解压后将目录中的网页、资源和 `packages/` 一起部署到静态网站。静态目录提供浏览和下载。登录和送审需要连接完整的插件市场服务。

下图展示旧版 `marketplace` 网页入口。当前仓库默认停用该入口，在线安装和更新请使用[应用市场](#生成后增删功能)。如需预览本地静态市场，可在仓库根目录执行 `node marketplace/build.mjs` 后运行 `./pear-admin-laravel start`。

| [独立市场](http://localhost:18082/marketplace/index.html) | [管理后台](http://localhost:18082/) → 系统管理 → 插件市场 |
| :---: | :---: |
| [![独立市场，可搜索和筛选插件](docs/marketplace.png)](docs/marketplace.png) | [![后台市场，自动匹配项目数据库](docs/marketplace-admin.png)](docs/marketplace-admin.png) |

独立市场无需登录。选择 PostgreSQL、SQLite 或 MySQL，点击插件名称即可查看依赖、校验值和安装命令。后台入口会自动匹配当前项目的数据库。下载 ZIP 后，由项目维护者检查源码、安装并重启。

如需沿用网页入口，可在静态市场顶部点击「接入后台」，下载入口插件并按页面说明安装。独立部署或更新插件目录请看[插件市场部署说明](marketplace/README.md)。

## 快速开始

### 准备环境

请在 macOS 或 Linux 终端中以普通用户身份进入项目根目录。使用脚手架创建项目后，进入生成的目录即可。要运行仓库里的完整后台，请下载或克隆本仓库并进入仓库根目录。

| 依赖 | 版本及用途 |
| --- | --- |
| Rust 和 Cargo | Rust 1.99 或更高版本，编译后端 |
| Node.js 和 npm | 支持 Node.js 22.x（≥ 22.18）、24.x（≥ 24.11）或 26 及以上，详见 [package.json](package.json) |
| PostgreSQL | 仓库演示和 PostgreSQL 工程使用。本机模式需要完整服务端，包含 `postgres`、`initdb`、`pg_ctl`、`psql` 和 `createdb`。外接时可直接启动，`db` 检查需要 `psql` 客户端 |
| SQLite 或 MySQL | SQLite 工程无需单独安装数据库服务。MySQL 工程需要可访问的 MySQL 8.0 或更高版本。这两类工程均无需安装 PostgreSQL |
| Redis | 只有启用时才需要，服务由使用者自行准备 |

### 启动并登录

在项目根目录执行以下命令。源码仓库可直接运行 `tools/pear-local start`。v2.1 生成的项目也保留此入口，调用 PATH 中的原生命令，或用 `PEAR_ADMIN_CLI` 指定其绝对路径。

```sh
pear-admin-laravel start
```

首次启动时，脚本会生成应用密钥、安装前端依赖、构建前后端并执行数据库迁移。仓库演示默认使用本机独立 PostgreSQL 数据库 `pear_app`，生成的项目使用向导中选择的数据库。仓库完整版本首次迁移会写入 5 个部门、2 个角色和 3 个账号，权限项随安装的插件变化，无需手动执行 `admin init`。

打开终端显示的后台地址，默认为 [http://localhost:18082/](http://localhost:18082/)。直接运行本仓库的演示后台时，使用账号 `admin` 和初始密码 `123456`，填入图片验证码后登录。建议首次登录后点击右上角的用户图标，选择「基本资料 → 更改密码」。使用三步向导创建的工程请用自己设置的管理员凭据。

> 默认配置用于受信任的本机环境。请勿将带有初始账号和密码的实例直接暴露到公网。

**本机 PostgreSQL 查找顺序** 为项目的 `target/reference-tools/`、`PATH` 和常见的系统安装目录。脚本会跳过只有客户端工具的 `libpq`，已有数据目录会按 `PG_VERSION` 匹配主版本。

可以用 `PEAR_PG_BIN` 显式指定完整服务端的 `bin` 目录。例如，使用 Homebrew 安装了 PostgreSQL 14 时，执行以下命令。

```sh
PEAR_PG_BIN="$(brew --prefix postgresql@14)/bin" pear-admin-laravel start
```

如果此前设置的 `PEAR_PG_BIN` 指向 `libpq`，请先取消该环境变量再重试自动查找。

### 重启与停止

在项目根目录执行以下命令。脚手架 2.0.4 新增 `db`、`stop` 和 `stop --all`，原有的 `tools/pear-local` 命令仍可使用。

| 脚手架命令 | 项目脚本 | 效果 |
| --- | --- | --- |
| `pear-admin-laravel start` | `tools/pear-local start` | 构建并启动或重启后台，保留已有数据 |
| `pear-admin-laravel db` | `tools/pear-local db` | 启动本机专用 PostgreSQL 或用 `psql` 检查外接 PostgreSQL。SQLite 和 MySQL 查询迁移状态，均不执行迁移 |
| `pear-admin-laravel stop` | `tools/pear-local stop` | 停止应用和插件服务，保持数据库的运行状态 |
| `pear-admin-laravel stop --all` | `tools/pear-local stop --all` | 同时停止项目专用 PostgreSQL，保留数据。外接数据库和 Redis 继续运行 |

要临时更换网页端口，可运行 `PEAR_PORT=18083 pear-admin-laravel start`，然后访问 [localhost:18083](http://localhost:18083/)。

> 2.0.0 和 2.0.1 生成的项目脚本会忽略 `--all`。请升级脚手架后使用 `pear-admin-laravel stop --all` 停止这些项目的专用数据库，无需重新生成项目。

### 删除生成的项目

在项目的父目录执行以下命令。以 `my-admin` 为例，第一条只预览，第二条会要求输入 `my-admin` 确认。

```sh
pear-admin-laravel destroy my-admin --dry-run
pear-admin-laravel destroy my-admin
```

**删除不可撤销。** 确认后，命令会先停止项目服务，再删除整个项目目录，包括未提交的代码、上传文件、本机专用 PostgreSQL 数据目录和 SQLite 文件。需要保留的内容请先备份到目录外。外接 PostgreSQL、MySQL 和 Redis 的数据不受影响。自动化脚本可用 `--yes` 跳过输入目录名，仍会校验项目和进程归属。

`destroy` 从脚手架 2.0.2 起提供，也能处理 2.0.0 和 2.0.1 生成的项目。

## 内置功能

管理员可在系统管理中配置主题及业务菜单。个人中心和工作台工具可从顶部导航栏打开。

前后台共用一个本站账号。新用户默认只能访问前台。管理员可在「系统管理 → 账号与后台访问」为指定用户开通后台、调整角色或撤销访问。旧管理员若已有会员账号，请先用会员账号登录，在 `/account/security` 认领旧后台身份。升级前请阅读[统一账号迁移与验收说明](docs/unified-accounts.md)。

| 模块 | 功能 |
| --- | --- |
| 登录与工作台 | 图片验证码、自动登录、注销、菜单搜索、多页签、主题切换和消息查看 |
| 主题管理 | 主题市场、ZIP 安装、隔离预览、明暗模式、侧栏或顶部导航、应用和回退 |
| 账号与后台访问 | 查询前台和后台用户、授予或撤销后台角色、停用或恢复账号、查看授权记录 |
| 用户管理、部门管理 | 维护后台档案、部门归属和部门层级 |
| 权限管理、角色管理 | 配置菜单和按钮权限，通过权限树向角色授权 |
| 数据字典 | 维护字典分类及分类下的字典项 |
| 邮件管理 | 向一个或多个收件人发送邮件，按收件人、主题或正文查询记录 |
| 日志管理 | 查询登录日志和操作日志，查看成功与失败记录 |
| 系统监控 | 查看本机 CPU、内存、磁盘分区和运行环境。「关闭程序」沿用原版的提示行为，服务继续运行 |
| 个人中心 | 查看登录记录、修改个人资料和密码 |

## 界面预览

以下截图来自 Rust 版的浏览器验收。点击图片可查看原图。

| 验证码登录 | 个人中心 |
| :---: | :---: |
| [![验证码登录页](docs/reference/guest/desktop-rust.png)](docs/reference/guest/desktop-rust.png) | [![工作台中的基本资料页](docs/reference/journeys/personal-rust.png)](docs/reference/journeys/personal-rust.png) |
| **用户管理** | **兑换码管理（可选插件）** |
| [![用户管理列表](docs/reference/authenticated/desktop-user-rust.png)](docs/reference/authenticated/desktop-user-rust.png) | [![兑换码管理列表](docs/reference/plugins/desktop-gift-list-rust.png)](docs/reference/plugins/desktop-gift-list-rust.png) |

## 可选插件

以下四个插件在全选工程中默认关闭。可以用 `pear-admin-laravel plugin enable <id>` 持久启用已安装的插件，或在启动命令前设置 `PEAR_PLUGINS`，多个名称用英文逗号分隔，注意大小写。

| 插件 | 启用后的入口或效果 |
| --- | --- |
| `helloworld` | 访客可以打开 [示例页](http://localhost:18082/hello_world/) |
| `replacePage` | 将根路径 `/` 替换为示例主页 |
| `realip` | 通过本机可信反向代理访问时，在操作日志中记录转发的来源 IP |
| `giftManager` | 初始化后，管理员可在「兑换码管理」中新增、查询、编辑、启停和删除兑换码 |

首次体验兑换码管理时，先完成一次默认启动，再执行下面两条命令。第一条创建菜单、权限和两条示例数据，第二条同时启用兑换码管理和示例页。

```sh
PEAR_PLUGINS=giftManager pear-admin-laravel artisan gift init
PEAR_PLUGINS=giftManager,helloworld pear-admin-laravel start
```

刷新工作台即可查看新菜单。执行 `PEAR_PLUGINS="" pear-admin-laravel start` 可恢复工程保存的启用列表。使用 `PEAR_DISABLED_PLUGINS` 可在启动时优先停用对应插件，依赖它的插件也会停用。

## 邮件与本机存储

默认情况下，邮件管理将邮件投递到本机 SMTP 收件箱 `127.0.0.1:11026`。端口已占用时会建议并使用其他可用端口，也可以设置 `PEAR_SMTP_PORT` 指定端口。在页面中发送一封测试邮件后，打开 `storage/pear-local/mailbox/new/` 即可查看原文。

需要对外发信时，在运行启动脚本的终端中设置 `MAIL_HOST`、`MAIL_PORT`、`MAIL_FROM_ADDRESS` 和 `MAIL_ENCRYPTION`，按需提供 `MAIL_USERNAME` 和 `MAIL_PASSWORD`，再重新启动。STARTTLS 使用 `starttls`，隐式 TLS 使用 `smtps`。仅在 `.env` 中填写 `MAIL_HOST` 时，启动脚本仍会使用本机邮箱。

| 路径 | 内容 |
| --- | --- |
| `storage/pear-local/` | 本机配置、实例密钥、项目专用 PostgreSQL 数据目录或 SQLite 文件及日志（`application.log`、`database.log`、`plugin-mail-smtp.log`） |
| `storage/app/pear-photos/` | 独立图库的图片原件，备份时与数据库一同保留 |
| `storage/app/pear-photo-previews/` | 独立图库可重新生成的缩略图和展示图 |
| `storage/app/pear-data/` | 基础数据导出的 JSON 文件 |

## 管理命令

完成首次启动后，通过 `pear-admin-laravel artisan` 执行命令，使用与本机后台相同的数据库。

| 命令 | 用途 |
| --- | --- |
| `pear-admin-laravel artisan check auth` | 查看路由的登录要求和权限标识 |
| `pear-admin-laravel artisan admin init` | 从内置初始数据补入基础记录 |
| `pear-admin-laravel artisan admin export --name backup` | 导出部门、权限、角色、用户及授权关系到 `storage/app/pear-data/backup.json` |
| `pear-admin-laravel artisan admin import --file backup.json` | 从导出目录读取文件并导入基础数据 |

导出的 JSON 含密码散列，请妥善保管。图片、邮件和日志需另行备份。

> **导入前请先备份。** `admin init` 增量补入核心数据和已安装插件的新菜单，保留已有角色的授权调整。`admin import` 会按文件里的非空关系重新授权。**这两条管理命令的 `--force` 会清空基础数据、授权关系和自动登录记录。** 日常安装插件或补菜单时请使用普通的 `admin init`。

## 项目结构

```text
pear-admin-laravel/
├── pear-admin-laravel          脚手架安装与创建命令
├── marketplace/                插件市场网页、打包脚本与测试
├── plugins/                    插件源码、启用列表与生成的注册表
├── pear-project.json           受管文件校验值
├── src/
│   ├── app.rs                  应用启动、路由、中间件与命令注册
│   ├── plugins.rs              核心扩展接口
│   ├── routes/                 Web、API 和频道路由
│   ├── http/                   请求处理与中间件
│   ├── config/                 应用配置与插件开关
│   └── console/                数据管理、鉴权检查与插件命令
├── database/                   数据库迁移、表结构和初始数据导入
├── resources/
│   ├── js/pages/               Inertia 页面与 React 登录页
│   ├── views/system/           工作台、业务页面与弹窗模板
│   └── pear/                   初始数据、认证资源和上游许可证
├── public/static/              Layui、Pear 组件和静态资源
├── tests/                      Rust 功能测试
├── tools/cargo/                Rust 原生命令、工程生成、插件管理与本机服务
├── tools/pear-local            兼容命令入口
├── tools/scaffold/             模板校验清单、模块选择页与集成测试夹具
├── tools/reference/            原版启动、页面采集和对照工具
└── docs/reference/             Flask 与 Rust 的对照验收记录
```

## 测试与验收

在完成首次构建后运行以下命令。`pear-admin-laravel test` 使用隔离数据库，不连接 Redis。

- **PostgreSQL** 使用本机独立的 `pear_test_*` 测试库，需要完整 PostgreSQL 服务端。业务库外接时可用 `PEAR_TEST_PG_PORT` 指定本机测试端口。
- **SQLite** 在 `storage/pear-local/` 下使用独立的 `pear_test_*.sqlite` 文件。
- **MySQL** 请先在已配置的 MySQL 服务上创建专用测试库 `pear_test_cli`，并在同一终端执行 `export PEAR_TEST_MYSQL_DATABASE=pear_test_cli`。库名必须以 `pear_test_` 开头，账号还需有权限创建 `pear_test_cli_1` 等带编号的测试库副本。

```sh
pear-admin-laravel test -- --test-threads=1
npm run types:check
npm run build
```

在完整仓库中，原生脚手架测试会遍历 1,024 种组合。带 `--include-ignored` 的测试还需要本机回环端口和完整 PostgreSQL 服务端，会实际创建工程、编译并检查插件生命周期。浏览器验收使用 Playwright 和 Chromium。

```sh
cargo test --locked --manifest-path tools/Cargo.toml
cargo test --locked --manifest-path tools/Cargo.toml -- --include-ignored
npm ci --prefix tools/reference
node tools/reference/node_modules/playwright-core/cli.js install chromium
node --test tools/scaffold.test.mjs
```

只有重放原版 Flask 或运行历史升级对照脚本时才需要单独准备 Python，相关工具位于 `tools/reference/`，不会进入原生脚手架发行包或新工程。

`v1.0` 的 40 项需求、12 条端到端流程和 7 项人工验收均已通过。

- 查看验收结果，参见[需求索引](docs/reference/requirements.md)、[验收记录](docs/reference/acceptance.md)和[插件实测](docs/reference/plugins.md)。
- 运行 Flask 原版进行对照，参见[基线环境](docs/reference/README.md)、[功能清单](docs/reference/inventory.md)和[页面重放说明](docs/reference/pages.md)。

## 许可与致谢

感谢 [Pear Admin Flask](https://gitee.com/lunarlanding/pear-admin-flask) 和 Pear Admin Layui。项目采用 [MIT 许可证](LICENSE.md)，复用的 Pear 模板、静态资源和初始数据保留[上游 MIT 许可证](resources/pear/LICENSE)。其他第三方组件保留各自的版权声明。
