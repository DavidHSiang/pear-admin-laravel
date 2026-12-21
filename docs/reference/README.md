# 本地原版与 Rust 对照环境

只运行 Pear Admin 请看[项目启动说明](../../README.md#快速开始)。本页用于创建独立的对照环境。Rust Welcome 示例取自本仓库的[初始骨架](../../tools/reference/rust_fixture.py)，提交为 `0c7debce4926e1ec4cd58d30be25faed07342938`。请使用完整的 Git 克隆。浅克隆可先执行 `git fetch --unshallow`。

从仓库根目录运行以下命令。每个批次拥有独立的 Flask/SQLite、SMTP、PostgreSQL 应用库与测试库。首次启动需要 CPython 3.11、Git、Node/npm、项目要求的 Rust 工具链、可用的 Docker 和能打开有窗口 Chromium 的桌面。

```sh
npm ci --prefix tools/reference
node tools/reference/node_modules/playwright-core/cli.js install --no-shell chromium
export REF_BATCH="$(tools/reference/baseline new-batch)"
tools/reference/baseline up "$REF_BATCH"
tools/reference/baseline tracer "$REF_BATCH"
tools/reference/baseline check-seed "$REF_BATCH"
tools/reference/baseline prove-resets "$REF_BATCH"
```

记下第一条批次命令返回的 ID。重开终端后使用 `export REF_BATCH='已记录的批次 ID'`。默认归档目录是 `${XDG_DATA_HOME:-$HOME/.local/share}/pear-admin-reference/archive`，同级 `runs` 目录保存私有实例。要改址，在创建批次之前将 `REF_ARCHIVE_ROOT` 设为专属的绝对规范路径。项目内可用 `export REF_ARCHIVE_ROOT="$(pwd -P)/tools/reference/.local/archive"`。该目录已被 Git 忽略。工具会创建权限为 0700 的目录，并在后续调用中核对所有者标记。

## 首次准备

工具从[固定的 Gitee 提交](https://gitee.com/lunarlanding/pear-admin-flask/commit/97eda740fee635740f145757a6ced9488f9e6174)获取源码，用 `git archive` 展开。已有检出可通过 `REF_SOURCE_CACHE` 指定。该检出的 origin 与 HEAD 必须匹配。可以用 `REF_PYTHON` 指定 CPython 3.11 可执行文件，用 `REF_WHEELHOUSE` 指定已缓存的发行文件目录。每次新建 Flask 夹具都创建独立虚拟环境，按 `requirements.lock` 校验发行物哈希，再运行 `pip check` 及原版 `db init`、`db migrate`、`db upgrade`、`admin init`。

Rust 使用仓库的 Cargo 和 npm 锁构建。默认通过 Docker 启动 `postgres:18-alpine`，只映射回环端口。Docker 无法使用时，可在**创建实例前**设置 `REF_PG_BIN` 为含 `initdb`、`pg_ctl`、`postgres` 和 `psql` 的 PostgreSQL 18 安装目录。两种后端都会核对数据库名称、用户和批次标记。Docker 另外记录镜像 digest，原生后端记录服务端程序 SHA-256。

本次实测使用原生 PostgreSQL 18.6。其官方 `postgresql-18.6.tar.bz2` 的 SHA-256 是 `555610c24d53e4316da5b7d3fc25c279d96856d5e0e23ee308c328c5fa881d9f`。在解压目录执行 `./configure --prefix="$prefix" --without-readline --without-zlib --without-icu`、`make`、`make install`，然后设置 `REF_PG_BIN="$prefix/bin"`。首次启动时该路径会存入本批私有运行目录。[PostgreSQL 18.6 发布文件](https://ftp.postgresql.org/pub/source/v18.6/)

## 访问与复位

| 入口 | 首批实测地址 | 正常结果 |
| --- | --- | --- |
| Flask 原版 | `http://127.0.0.1:15050/` | 访客跳转到登录页，显示账号、密码和验证码控件 |
| Rust 骨架 | `http://localhost:18081/` | Welcome 页显示 “Let's get started” |
| 框架版本 | `http://localhost:18081/api/version` | JSON 的 `laravel` 值为 `0.3.0` |
| 专用 PostgreSQL / SMTP | `127.0.0.1:15432` / `127.0.0.1:11025` | 分别服务于 Rust 数据库与原版本机收件箱 |

端口冲突时工具会为新批次分配空闲端口，`up` 输出两个实际网页地址。归档内 `environment.json` 的 `ports` 和 `urls` 记录全部入口。管理员默认账号和初始密码见[固定版 README 第 232–234 行](https://gitee.com/lunarlanding/pear-admin-flask/blob/97eda740fee635740f145757a6ced9488f9e6174/README.md#L232)。种子账号的关系为 admin → [1]、test → [2]、wind → []。后两者的原始密码未知。需要验证相应角色时，在派生夹具中通过管理页面新建同角色的合成账号，并在用例中注明替代关系。

```sh
tools/reference/baseline reset-flask "$REF_BATCH"
tools/reference/baseline reset-rust "$REF_BATCH"
tools/reference/baseline test-rust "$REF_BATCH"
tools/reference/baseline stop "$REF_BATCH"
tools/reference/baseline up "$REF_BATCH"
```

复位前先对两端运行 `up`。每次复位会在对端专属库写入本批唯一标记，并在复位后核验标记、数据摘要和访问入口。Flask 使用新源码副本、新虚拟环境、SQLite、会话目录和 SMTP 收件箱，旧一代保存在本批 `quarantine`。Rust 重建本批应用库。两个骨架测试使用另一个专用测试库。停机后批次与归档可再次使用。

## 按批次取回证据

仓库提供[验收结果](acceptance.md)、[逐项索引](requirements.md)和代表截图。完整的浏览器记录、临时数据库和私有运行目录保留在采集机器上。以下示例使用首批数据。复查自行采集的结果时，请沿用创建批次时的 `REF_BATCH` 和 `REF_ARCHIVE_ROOT`。

首批 ID 是 `20261212T204225Z-97eda740-001`，其归档根为本机 `tools/reference/.local/archive`。CPython 3.11.9、macOS arm64、Chromium 148.0.7778.96（revision 1223）参与了首批观测。访客图为 1440 × 900、DPR 1、缩放 100%，语言为 zh-CN，时区为 Asia/Shanghai。字体、实际 UA、依赖和数据库版本都在清单的 `environment` 内。

```sh
export REF_ARCHIVE_ROOT="$(pwd -P)/tools/reference/.local/archive"
export REF_BATCH=20261212T204225Z-97eda740-001
ls "$REF_ARCHIVE_ROOT/$REF_BATCH/tracer"
cat "$REF_ARCHIVE_ROOT/$REF_BATCH/tracer/manifest.json"
cat "$REF_ARCHIVE_ROOT/$REF_BATCH/reset-proof.json"
```

`tracer/manifest.json` 按用例关联原图与 HTTP 摘要的相对路径和 SHA-256。`tracer` 会用新的浏览器上下文再次访问两端，并核验已归档的首条观测。`reset-proof.json` 保存最近一组双向复位和测试结果，单次复位另有带 UTC 时间的记录。原图和测试环境的完整数据保存在受限目录，仓库内的运行说明可直接分享。

继续使用上面的批次变量，可离线核验一次实际访客访问，再从该记录派生临时损坏样本运行回归测试。

```sh
python3 tools/reference/verify.py part "$REF_BATCH" tracer
python3 -m unittest discover -s tools/reference -p test_verify.py
```

将最后一个分区参数换成 `inventory`、`default`、`plugins` 或 `replay` 可核验对应分区。命令会检查批次、固定提交、文件路径和 SHA-256，浏览器记录还会核对真实 HTTP 和原图尺寸。

Welcome 夹具构建与测试复用仓库 `target` 中已编译的依赖，并把最终可执行文件写入该批私有目录的 `cargo-target`。
