# 插件市场

独立网站、后台「系统管理 → 插件市场」与创建向导可以共用 Pear Admin Marketplace v1.0 发布的目录，也可以连接静态站点。两种方式都使用 format 1 目录和同源 ZIP。安装插件会编译 Rust 代码，还可能执行数据库迁移，请先核对来源、检查源码并备份数据。

## 独立市场接入与回退

先启动独立的 `pear-admin-marketplace`，按其 `docs/OPERATIONS.md` 核验初始目录、31 份 ZIP 和嵌入权限。上新前核对后端实际可达的地址。v2.2.4 创建向导默认使用 Pear 官网，旧版后台入口默认使用内置资源。v2.2.4 的[登录与送审](../docs/plugins.md#登录与送审)默认使用 [Pear 官网](https://pear.davidhsiang.top/store)。下例地址仅用于演示，请换成已验证的完整首页地址。

| 入口 | 地址优先级，从高到低 | 单独回退 |
| --- | --- | --- |
| 创建向导和 `--plugins` | `--marketplace-url`、进程环境 `PEAR_MARKETPLACE_URL`、编译脚手架时的 `PEAR_DEFAULT_MARKETPLACE_URL` | 单次指定旧站，或用 `--no-marketplace` 只使用内置插件 |
| `login` 和 `plugin publish` | 与创建向导相同，均未指定时使用 `https://pear.davidhsiang.top` | 切换站点后重新登录，静态目录不提供开发者接口 |
| 后台入口插件 1.1.0 | `PEAR_ADMIN_MARKETPLACE_URL`、`PEAR_MARKETPLACE_URL`、编译后台时的 `PEAR_DEFAULT_MARKETPLACE_URL`、本地静态页 | 单独设置 `PEAR_ADMIN_MARKETPLACE_URL=local` 或指定已验证的旧站首页，重启后台 |
| 已发布的 CLI v2.2.0 和入口插件 1.0.0 | 继续使用 `PEAR_MARKETPLACE_URL`，CLI 可用 `--marketplace-url` 覆盖 | 只为相应进程指定旧站，或撤销变量并恢复原有本地资源 |

构建方分别设置默认值。仅设置运行时变量 `PEAR_DEFAULT_MARKETPLACE_URL` 不会改变已编译的程序。已有项目不会自动更新入口插件或写入地址。

```sh
PEAR_DEFAULT_MARKETPLACE_URL=https://plugins.example.org/marketplace/index.html \
  cargo build --locked --release --manifest-path tools/Cargo.toml
tools/target/release/pear-admin-laravel init

# 在已启用 1.1.0 入口插件的后台工程中
PEAR_DEFAULT_MARKETPLACE_URL=https://plugins.example.org/marketplace/index.html \
  pear-admin-laravel start
```

为后台设置远程入口时，将后台实际来源加入独立市场的 `MARKET_FRAME_ANCESTORS`。后台只在已授权用户打开菜单时重定向。启用本地入口前，准备好项目的 `public/marketplace/index.html` 和同目录资源。后台的两个运行时变量可写在项目 `.env` 中，同名进程变量优先。

仅切换地址时，保留原插件并重启。需要更换入口版本时先备份工程和数据库，在测试工程中验证。独立市场初始归档提供 1.0.0。本分支可运行 `node marketplace/build.mjs` 生成 `public/marketplace/packages/marketplace-1.1.0.zip`。同 ID 不支持覆盖安装，先核验新旧 ZIP 并停止测试后台，再从测试工程目录执行以下命令。回退时将安装路径换成保留的 1.0.0 ZIP，并使用对应的地址配置。

```sh
pear-admin-laravel plugin uninstall marketplace
pear-admin-laravel plugin install --path "$HOME/Downloads/marketplace-1.1.0.zip" --enable
pear-admin-laravel plugin list
pear-admin-laravel start
```

验收时分别检查未登录、无权和已授权账号。只有已授权账号应进入市场并锁定当前项目的数据库。

默认市场不可达时，向导会让用户明确选择是否改用内置插件。批量创建会失败并给出离线命令。指定的私有源失败时请修正地址或主动换源。已经选中的远端插件无法下载时，当前向导保留选项，允许重试。若版本已撤回，请退出后重新打开向导，选择仍可用的版本。

回切前先检查旧站的禁用记录。发生撤回后不能直接复用早期归档。按独立市场的 `docs/RECOVERY.md` 生成并提供受最新禁用记录保护的静态副本。先验证公开页、对应数据库的嵌入页和实际取包，再分别切换入口。需要回退客户端时沿用已保存的 v2.2.0 可执行文件与 1.0.0 入口包，并向两个进程分别传入已核验的首页地址。

## 构建与更新

在[准备好环境](../README.md#准备环境)的源码仓库根目录运行以下命令。

```sh
node marketplace/build.mjs
```

构建脚本从本仓库的脚手架读取插件清单，在临时目录生成三种数据库的工程，逐个打包并计算 SHA-256。构建无需启动数据库。生成的 `public/marketplace/` 包含网页、`catalog.json`、各数据库的 ZIP 以及通用的后台接入包。页面内嵌同一份目录，解压后也可直接打开 `index.html`。

仅当启用了旧版 `marketplace` 入口并使用本地市场时，`./pear-admin-laravel start` 才会在缺少市场首页时自动构建。修改插件或网页后，请重新运行构建命令。构建会整体替换生成目录，手动维护的文件请放在别处。

## 部署独立网站

将 `public/marketplace/` 中的网页、静态资源、`catalog.json` 和 `packages/` 一起发布到静态网站，保留相对路径。只需发布这些文件，无需公开后台、数据库或项目配置。更新时整批替换，以免旧目录指向新版本的文件。

如需跨站嵌入，请使用 HTTPS 并在市场站点允许对应的后台域名通过 iframe 加载。后台启动前设置市场首页的完整地址，网址不带查询参数或片段。

```sh
export PEAR_MARKETPLACE_URL=https://plugins.example.org/index.html
pear-admin-laravel start
```

同站部署可直接将静态文件放在后台项目的 `public/marketplace/`，省略环境变量。后台入口仅在网址中附加数据库类型和内嵌标记，例如 `?db=sqlite&embed=1`。

## 从创建向导访问

从 v2.2.0 起，`pear-admin-laravel init` 在第三步展示插件市场。连接市场后，向导启动时只读取一次 `catalog.json`，不会把项目配置、数据库或管理员凭据传给市场。创建项目时由本机脚手架按数据库类型获取所选 ZIP，并核对大小、SHA-256 和插件清单。校验失败时不会留下目标目录，可以在向导内重试。如果市场已换版，请重开向导刷新目录。

可在终端设置可信的市场地址，或通过 `--marketplace-url` 为单次创建指定市场。下面的地址请替换为实际的部署地址。

```sh
export PEAR_MARKETPLACE_URL=https://plugins.example.org/index.html
pear-admin-laravel init
pear-admin-laravel init sales-admin --db-driver sqlite --plugins dict,mail
```

地址可指向市场目录、`index.html` 或 `catalog.json`。与后台共用变量时请使用完整首页地址。本机调试允许 `http://127.0.0.1` 和 `http://localhost`，其他站点要求 HTTPS，下载地址须与目录同站且不经过跳转。

- 未指定市场也未配置编译默认地址时，v2.2.4 交互向导读取 `https://pear.davidhsiang.top/marketplace/`。非交互的 `--plugins` 仍只使用内置插件，安装在线插件时需要指定市场地址。`--no-marketplace` 可手动跳过市场。首次使用 Cargo 发行包仍可能需要联网准备核心模板和依赖。
- 市场和内置插件同名时，以市场中的 ID 和版本为准。不支持当前数据库的插件不可选。清单中的 `default_enabled` 决定安装后是否默认启用，旧目录中的同名内置插件沿用原启用规则。
- 无界面创建时，`--plugins` 在指定市场地址后会按需下载。`--all` 和 `--minimal` 始终沿用原有模板生成逻辑。后台接入插件仍可在项目建成后单独安装。

## 接入已有项目

v2.2.4 的仓库演示后台使用独立插件 [应用市场](https://pear.davidhsiang.top/store/plugins/appStore)，从 Pear 官网获取安装包。创建新项目时，在第三步勾选「应用市场」即可随项目启用。静态 ZIP 保留旧版网页入口 `marketplace`。如需该入口，请从独立站的「接入后台」下载通用入口插件。在目标工程根目录运行以下命令，文件名和路径按实际下载结果调整。

```sh
pear-admin-laravel plugin install --path "$HOME/Downloads/marketplace-1.0.0.zip" --enable
```

配置好市场地址后启动项目。管理员可以直接进入，普通账号需要角色权限 `system:marketplace:main`。如需隐藏入口，运行 `pear-admin-laravel plugin disable marketplace` 并重启后台，独立网站仍可继续使用。

插件详情页列出各版本的安装命令。v2.2.0 起可直接安装 ZIP。使用 v2.1.3 时，先解压，再将 `--path` 指向解压后的插件目录。请先安装并启用必需的依赖。插件作者可按[独立开发与分发](../docs/plugins.md#独立开发与分发)打包，再到独立市场提交审核。

## 验证

```sh
node --test marketplace/build.test.mjs
node --test marketplace/init.test.mjs
node --test marketplace/site.test.mjs
MARKET_TEST_URL=http://localhost:18082/marketplace/index.html node --test marketplace/site.test.mjs
```

第一项会重新生成市场，校验所有压缩包，并在临时工程中安装。浏览器测试使用 `tools/reference` 的 Playwright 和 Chromium，分别检查离线文件和运行中的静态站点。

跨仓 HTTPS 演练需要 Node.js 24+、OpenSSL 和同级目录的市场 v1.0 源码。按市场的运行手册准备前端产物、Chromium 和允许建库的独立测试 PostgreSQL。设置 `DATABASE_URL`、`PEAR_ADMIN_CLI`（未修改的原版 v2.2.0）和 `PEAR_MARKET_ARCHIVE`（原版市场 ZIP 绝对路径）。仓库不在同级目录时使用 `PEAR_MARKET_PROJECT` 指定市场路径。

```sh
node --test marketplace/verify-candidate.mjs
```

测试需要本机已有生成项目所需的 Cargo 依赖缓存。候选 CLI 使用完整模板，创建子进程设置 `CARGO_NET_OFFLINE=true`。测试记录两个市场收到的请求，验证三种离线创建均未访问市场。测试还用一次性 CA 和回环代理，在同一二进制上验证默认地址、正确及错误证书、私有覆盖、发布、重试和快照回退。仅开启 `marketplace-test-ca` 的调试构建对 HTTPS 回环地址读取 `PEAR_MARKETPLACE_TEST_CA_FILE`。测试不会更改系统信任库、已安装的 CLI 或远程站点。
