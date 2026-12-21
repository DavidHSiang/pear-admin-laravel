<p align="center">
  <img src="public/static/system/admin/images/logo-vue.png" width="64" alt="Pear Admin">
</p>

<h1 align="center">Pear Admin · Laravel for Rust</h1>

<p align="center">
  <a href="#快速开始">快速开始</a> ·
  <a href="#内置功能">内置功能</a> ·
  <a href="#界面预览">界面预览</a> ·
  <a href="#可选插件">可选插件</a> ·
  <a href="docs/reference/acceptance.md">验收记录</a>
</p>

## 项目简介

Pear Admin 是一套基于 Rust 和 PostgreSQL 的后台管理系统，内置用户、部门、角色和权限管理，支持按角色分配菜单与按钮权限。

后端使用 Laravel for Rust 0.3.0，登录页使用 Inertia、React 和 TypeScript，工作台沿用 Pear Admin Layui 的多页签、主题和弹窗交互。运行本项目无需安装 Flask。

本仓库的主分支是 `main`。标签 `v1.0` 对应首个验收版本，功能和界面以 [Pear Admin Flask](https://gitee.com/lunarlanding/pear-admin-flask) 的 [`master@97eda740`](https://gitee.com/lunarlanding/pear-admin-flask/blob/97eda740fee635740f145757a6ced9488f9e6174/README.md) 为参照。

## 快速开始

### 准备环境

以下步骤使用 macOS 或 Linux 终端。下载或克隆本仓库后，请以普通用户身份进入项目根目录。

| 依赖 | 版本及用途 |
| --- | --- |
| Rust 和 Cargo | Rust 1.99 或更高版本，编译后端 |
| Node.js 和 npm | 支持 Node.js 22.x（≥ 22.18）、24.x（≥ 24.11）或 26 及以上，详见 [package.json](package.json) |
| PostgreSQL | 推荐 18，需提供 `initdb`、`pg_ctl`、`psql` 和 `createdb` |
| Python | 启动脚本使用 `python3`，内置测试邮箱使用 Python 3.11 的 `smtpd` |

### 启动并登录

```sh
tools/pear-local start
```

首次启动时，脚本会生成应用密钥，创建独立的 PostgreSQL 数据库 `pear_app`，安装前端依赖并构建前后端。数据库迁移会自动写入 5 个部门、31 项权限、2 个角色和 3 个账号，无需手动执行 `admin init`。

看到 `Pear Admin http://localhost:18082/` 后，打开 [本机后台](http://localhost:18082/)，使用账号 `admin` 和初始密码 `123456`，填入图片验证码后登录。建议首次登录后点击右上角的用户图标，选择「基本资料 → 更改密码」。

> 默认配置用于受信任的本机环境。请勿将带有初始账号和密码的实例直接暴露到公网。

**找不到 PostgreSQL 时**，可以用 `PEAR_PG_BIN` 指定安装目录下的 `bin`。如果对应版本的 `pg_config` 已在 `PATH` 中，可直接运行以下命令。

```sh
export PEAR_PG_BIN="$(pg_config --bindir)"
tools/pear-local start
```

未设置 `PEAR_PG_BIN` 时，脚本先在 `target/reference-tools/` 查找 PostgreSQL 18，再从 `PATH` 查找 `pg_ctl`。

### 重启与停止

| 操作 | 命令 | 效果 |
| --- | --- | --- |
| 启动或重启 | `tools/pear-local start` | 重新构建并启动后台，保留已有数据 |
| 更换网页端口 | `PEAR_PORT=18083 tools/pear-local start` | 通过 [localhost:18083](http://localhost:18083/) 访问 |
| 仅启动数据库 | `tools/pear-local db` | 启动本机专用 PostgreSQL，端口为 `15433` |
| 停止应用 | `tools/pear-local stop` | 停止 Web 服务和本机邮箱，PostgreSQL 继续运行 |

## 内置功能

管理员默认可见九个业务菜单。个人中心和工作台工具可从顶部导航栏打开。

| 模块 | 功能 |
| --- | --- |
| 登录与工作台 | 图片验证码、自动登录、注销、菜单搜索、多页签、主题切换和消息查看 |
| 用户管理、部门管理 | 按部门管理账号，分配角色，启停用户，维护部门层级 |
| 权限管理、角色管理 | 配置菜单和按钮权限，通过权限树向角色授权 |
| 数据字典 | 维护字典分类及分类下的字典项 |
| 图片上传 | 上传、预览和删除图片 |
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

四个内置插件默认关闭。在启动命令前设置 `PEAR_PLUGINS`，多个名称用英文逗号分隔，注意大小写。

| 插件 | 启用后的入口或效果 |
| --- | --- |
| `helloworld` | 访客可以打开 [示例页](http://localhost:18082/hello_world/) |
| `replacePage` | 将根路径 `/` 替换为示例主页 |
| `realip` | 通过本机可信反向代理访问时，在操作日志中记录转发的来源 IP |
| `giftManager` | 初始化后，管理员可在「兑换码管理」中新增、查询、编辑、启停和删除兑换码 |

首次体验兑换码管理时，先完成一次默认启动，再执行下面两条命令。第一条创建菜单、权限和两条示例数据，第二条同时启用兑换码管理和示例页。

```sh
PEAR_PLUGINS=giftManager tools/pear-local artisan gift init
PEAR_PLUGINS=giftManager,helloworld tools/pear-local start
```

刷新工作台即可查看新菜单。执行 `PEAR_PLUGINS="" tools/pear-local start` 可关闭所有插件，已写入的数据会保留。

## 邮件与本机存储

默认情况下，邮件管理将邮件投递到本机 SMTP 收件箱 `127.0.0.1:11026`。在页面中发送一封测试邮件后，打开 `storage/pear-local/mailbox/new/` 即可查看原文。

需要对外发信时，在运行启动脚本的终端中设置 `MAIL_HOST`、`MAIL_PORT`、`MAIL_FROM_ADDRESS` 和 `MAIL_ENCRYPTION`，按需提供 `MAIL_USERNAME` 和 `MAIL_PASSWORD`，再重新启动。STARTTLS 使用 `starttls`，隐式 TLS 使用 `smtps`。仅在 `.env` 中填写 `MAIL_HOST` 时，启动脚本仍会使用本机邮箱。

| 路径 | 内容 |
| --- | --- |
| `storage/pear-local/` | 实例密钥、数据库目录及日志（`application.log`、`database.log`、`smtp.log`） |
| `storage/app/pear-photos/` | 通过后台上传的图片 |
| `storage/app/pear-data/` | 基础数据导出的 JSON 文件 |

## 管理命令

完成首次启动后，通过 `tools/pear-local artisan` 执行命令，使用与本机后台相同的数据库。

| 命令 | 用途 |
| --- | --- |
| `tools/pear-local artisan check auth` | 查看路由的登录要求和权限标识 |
| `tools/pear-local artisan admin init` | 从内置初始数据补入基础记录 |
| `tools/pear-local artisan admin export --name backup` | 导出部门、权限、角色、用户及授权关系到 `storage/app/pear-data/backup.json` |
| `tools/pear-local artisan admin import --file backup.json` | 从导出目录读取文件并导入基础数据 |

导出的 JSON 含密码散列，请妥善保管。图片、邮件和日志需另行备份。

> **导入前请先备份。** 默认情况下，`admin init` 和 `admin import` 跳过已有 ID 的基础记录，但会按非空的角色或权限列表重新授权。加上 `--force` 后，命令会先清空上述基础数据、授权关系和自动登录记录，再写入新数据。

## 项目结构

```text
pear-admin-laravel/
├── src/
│   ├── app.rs                  应用启动、路由、中间件与命令注册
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
├── tools/pear-local            本机启动与管理脚本
├── tools/reference/            原版启动、页面采集和对照工具
└── docs/reference/             Flask 与 Rust 的对照验收记录
```

## 测试与验收

在完成首次构建后运行以下命令。启动脚本会为 Rust 测试创建独立的 `pear_test_*` 数据库。

```sh
tools/pear-local test -- --test-threads=1
npm run types:check
npm run build
```

`v1.0` 的 40 项需求、12 条端到端流程和 7 项人工验收均已通过。

- 查看验收结果，参见[需求索引](docs/reference/requirements.md)、[验收记录](docs/reference/acceptance.md)和[插件实测](docs/reference/plugins.md)。
- 运行 Flask 原版进行对照，参见[基线环境](docs/reference/README.md)、[功能清单](docs/reference/inventory.md)和[页面重放说明](docs/reference/pages.md)。

## 许可与致谢

感谢 [Pear Admin Flask](https://gitee.com/lunarlanding/pear-admin-flask) 和 Pear Admin Layui。项目采用 [MIT 许可证](LICENSE.md)，复用的 Pear 模板、静态资源和初始数据保留[上游 MIT 许可证](resources/pear/LICENSE)。其他第三方组件保留各自的版权声明。
