# 主题插件实施计划

本文保留首期后台主题设计。当前实现已扩展到前台和全站，见[阶段 22–26](theme-scopes.md)和[使用与升级](themes.md)。

以 v2.2.3 为兼容基线，详见[主题插件设计](theme-plugins.md)。框架负责权限、行为和可选布局。主题只携带声明与图片。使用方式见[主题使用与升级](themes.md)。

## 17 · 主题包和发布状态

- **PKG-01** 校验声明式主题、图片和压缩包，拒绝越界和可执行内容。正常 ZIP、变造包、路径及图片案例验证，同版本冲突被拒绝。
- **PKG-02** 持久化版本和配置，保留默认与前一版，离线管理支持锁和修订号。两个写者不能互相覆盖。恢复、损坏回落、卸载保护、清除配置与审计记录可复现。

主要文件：`tools/cargo/theme_package.rs`、`tools/cargo/theme_store.rs`、`tests/themes.rs`。

## 18 · 后台主题管理和渲染

- **HOST-01** 菜单、分权、上传、只读快照及管理接口。管理端、登录页和只读用户边界隔离，匿名和无权请求不能写入。
- **HOST-02** 实现同源主题引擎、明暗模式、三种导航和登录布局。默认外观无回归，旧本地偏好不覆盖主题，表单、弹窗、图表及 iframe 继承样式。
- **HOST-03** 管理页面隔离预览、设置、启用、更新、卸载与恢复。用不同窗口检查未启用时的隔离和启用后刷新。窄屏可达，预览不发登录请求。

主要文件：`src/http/handlers/themes.rs`、`resources/views/system/theme/main.html`、`resources/js/pages/PearLogin.tsx`、`src/http/handlers/pear_policy.rs`。

## 19 · 脚手架开发工具与工程生成

- **CLI-01** 支持主题 init、热预览、build、安装与离线维护。在新建临时目录创建和启动主题，修改文件后预览刷新。列表和恢复与管理端共享。
- **CLI-02** 三库项目同步模板、向导及非交互选择，提供旧工程升级通道。检查源码和 crate 分发一致性，最小工程可直接运行。旧工程保护用户改动。

主要文件：`tools/cargo/plugins.rs`、`tools/cargo/init.rs`、`tools/cargo/templates.rs`、`tools/scaffold/wizard.html`。

## 20 · 在线市场与主题分发

- **STORE-01** 市场处理通用包、审核、截图和列表，独立目录兼容旧 CLI。公开目录只出现审核上架主题，旧格式不变；官方私有只归作者，付费入口关闭。
- **STORE-02** 集成 CLI 发布下载、后台市场与向导的在线安装。真实本机市场发布、授权、取包和安装，有效摘要、来源及权限检查。

主要文件：`../pear-admin-marketplace/src/release.rs`、`tools/cargo/plugins/publish.rs`、`tools/cargo/plugins/download.rs`。

## 21 · 跨端验收与运维说明

- **QA-01** 完成跨库、浏览器、真实市场和异常路径回归。实际从插件创建到回退，检查默认、空项目、无权限与损坏场景，保留可复现测试和记录。
- **QA-02** 提供可操作示例、升级说明及改动审查。文档命令和产物可用，源码范围与本地 GSD 隔离。

主要文件：`docs/theme-plugins.md`、`docs/plugins.md`、`README.md`。

## 复验方法

使用一次性测试项目和专用数据库。后台测试会重建测试数据，浏览器用例会切换全站外观并卸载测试主题。

| 验证对象 | 操作 | 通过条件 |
| --- | --- | --- |
| 后台与数据恢复 | 对 PostgreSQL、SQLite、MySQL 分别生成最小工程，在工程内执行 `cargo test --test themes` | 各 4 项通过。旧备份补齐权限，冲突时整次回滚 |
| 两种脚手架来源 | 在仓库根目录执行 `node tools/scaffold/theme-templates.mjs --check` 和 `cargo test --locked --manifest-path tools/Cargo.toml`，从本地打包的 crate 再生成相同配置的工程 | 模板摘要正确。两个工程的 src、resources 与 public 一致 |
| 创建向导 | 构建开发版 CLI，安装 Chrome 和测试依赖，运行 `PEAR_THEME_INIT=1 node --test tools/tests/theme_init.test.mjs` | 桌面、窄屏、默认选择、断网、摘要错误与重试均可操作 |
| 真实后台 | 按 `tools/tests/theme_ui.test.mjs` 的文件头配置本机应用和模拟目录，在终端执行 `node tools/tests/theme_ui.test.mjs` 并输入本机验证码 | 跨窗口切换保留未提交表单。旧草稿不能覆盖新设置。放弃回退后还需单独确认卸载 |
| 独立市场 | 按相邻市场仓库的兼容性测试配置本地 PostgreSQL、浏览器和 CLI，执行 `PEAR_THEME_CLI=1 node --test tools/tests/theme_market.test.mjs`，并在市场仓库运行 `node --test tests/compat/themes.test.mjs` | 登录、发布、审核、下载、安装和下架可复现。私有主题不公开，付费主题不开放购买 |
| 官网网关 | 在官网仓库执行 `npm run test:gateway` | 主题目录、预览图与 ZIP 可达，原插件目录继续工作 |

向导和后台用可控的本机目录模拟离线及篡改。市场联调用真实的本机服务和队列。线上启用前，先升级市场并迁移数据库，再更新官网网关和后台。旧工程参考[升级步骤](themes.md#升级旧工程)。
