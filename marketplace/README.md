# 插件市场

独立网站和后台「系统管理 → 插件市场」共用同一份静态目录。用户可以搜索、查看依赖并下载源码包。安装插件会编译 Rust 代码，还可能执行数据库迁移，请先核对来源、检查源码并备份数据。

## 构建与更新

在[准备好环境](../README.md#准备环境)的源码仓库根目录运行以下命令。

```sh
node marketplace/build.mjs
```

构建脚本从本仓库的脚手架读取插件清单，在临时目录生成三种数据库的工程，逐个打包并计算 SHA-256。构建无需启动数据库。生成的 `public/marketplace/` 包含网页、`catalog.json`、各数据库的 ZIP 以及通用的后台接入包。页面内嵌同一份目录，解压后也可直接打开 `index.html`。

运行 `./pear-admin-laravel start` 时，若本地市场首页不存在且未设置远程地址，源码仓库会自动构建一次。修改插件或网页后，请重新运行构建命令。构建会整体替换生成目录，手动维护的文件请放在别处。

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

- 未指定市场地址时，发行版使用内置插件。源码调试版向导会优先查找仓库已构建的市场。`--no-marketplace` 可手动跳过市场。首次使用 Cargo 发行包仍可能需要联网准备核心模板和依赖。
- 市场和内置插件同名时，以市场中的 ID 和版本为准。不支持当前数据库的插件不可选。清单中的 `default_enabled` 决定安装后是否默认启用，旧目录中的同名内置插件沿用原启用规则。
- 无界面创建时，`--plugins` 在指定市场地址后会按需下载。`--all` 和 `--minimal` 始终沿用原有模板生成逻辑。后台接入插件仍可在项目建成后单独安装。

## 接入已有项目

仓库演示后台已启用市场。其他项目从独立站的「接入后台」下载通用入口插件。在目标工程根目录运行以下命令，文件名和路径按实际下载结果调整。

```sh
pear-admin-laravel plugin install --path "$HOME/Downloads/marketplace-1.0.0.zip" --enable
```

配置好市场地址后启动项目。管理员可以直接进入，普通账号需要角色权限 `system:marketplace:main`。如需隐藏入口，运行 `pear-admin-laravel plugin disable marketplace` 并重启后台，独立网站仍可继续使用。

插件详情页列出各版本的安装命令。v2.2.0 起可直接安装 ZIP。使用 v2.1.3 时，先解压，再将 `--path` 指向解压后的插件目录。请先安装并启用必需的依赖。市场当前收录脚手架内置插件，第三方插件仍可通过[独立开发与分发](../docs/plugins.md#独立开发与分发)流程交付。

## 验证

```sh
node --test marketplace/build.test.mjs
node --test marketplace/init.test.mjs
node --test marketplace/site.test.mjs
MARKET_TEST_URL=http://localhost:18082/marketplace/index.html node --test marketplace/site.test.mjs
```

第一项会重新生成市场，校验所有压缩包，并在临时工程中安装。浏览器测试使用 `tools/reference` 的 Playwright 和 Chromium，分别检查离线文件和运行中的静态站点。
