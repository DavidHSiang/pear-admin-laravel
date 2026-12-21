# 可选插件验收

批次 `20261212T204225Z-97eda740-001` 用 Chromium 148.0.7778.96 对照固定 Flask 提交 `97eda740` 和 Laravel for Rust。六种配置各自启动独立实例。桌面为 1440 × 900，窄屏为 390 × 844。40 对页面共 80 张原始截图均已通过尺寸与 SHA-256 校验，40 对浏览器记录均无未捕获的 JavaScript 异常。[用例清单](plugin-cases.json) · [原版路由和命令登记](inventory.md)

| 配置 | 浏览器和副作用 | 代表截图 |
| --- | --- | --- |
| 默认关闭 | 根页进入登录页。两个插件入口均返回 404。管理员菜单显示默认九项。回环转发后的部门操作日志显示 127.0.0.1。 | 全图保存在本批 `plugins/default/` |
| helloworld | 访客可直接打开 `/hello_world/`，两端标题和导航链接一致。根页仍进入登录。桌面图完全同像素，窄屏有一个像素出现低幅颜色差异。 | [原版桌面](plugins/desktop-hello-flask.png) · [Rust 桌面](plugins/desktop-hello-rust.png) |
| replacePage | 访客根页显示“主页被我替换了哈哈哈！”。前后端链接均可见；桌面和窄屏各自逐像素相同。 | [原版窄屏](plugins/narrow-replacement-flask.png) · [Rust 窄屏](plugins/narrow-replacement-rust.png) |
| realip | 使用固定回环转发器发起一次部门访问，按请求标记查回操作日志，两端都记录测试来源 192.0.2.24。 | [原版日志](plugins/desktop-proxy-operation-log-flask.png) · [Rust 日志](plugins/desktop-proxy-operation-log-rust.png) |
| giftManager | 两端各执行 `gift init`。管理员看见菜单、按钮和两条示例码，受限账号得到 403。桌面与窄屏均实际使用弹窗新增、筛选、编辑、禁用、启用，刷新后核对内容，再删除并确认查询结果为零。 | [原版兑换码表](plugins/desktop-gift-list-flask.png) · [Rust 兑换码表](plugins/desktop-gift-list-rust.png) |
| 恢复默认 | 重新启动独立进程，访客根页、两项 404、管理员菜单、代理日志字段及原版命令和路由均恢复。 | 全图保存在本批 `plugins/restored/` |

上游在插件初始化期间重复调用了部分事件。helloworld 和 giftManager 分别记录蓝图重复注册的 `ValueError`，replacePage 记录 `KeyError`。上述配置均可启动并访问相应页面。注册报告内有调用次序和异常源位置。另从空 SQLite 使用原版 CLI 依次执行 `db init`、`db migrate`、`db upgrade`、`admin init`、`gift init`，五个进程均以 0 退出，直接查询得到一个兑换码菜单、三个子权限与两条示例记录。

登录后的浏览器对照使用 Flask 和 Laravel 测试框架提供的私有身份夹具。代理对照核实的是同一个部门访问在操作日志中留下的来源地址。动态验证码、当前时间和首页计数动画会影响部分截图的像素值。

## 复查与重放

在仓库根目录执行。初次运行需要已准备该批次的固定源码、Python 环境、注册清单、桌面 Chromium 和 PostgreSQL 18。[基础夹具说明](README.md)

```sh
export REF_ARCHIVE_ROOT="$PWD/tools/reference/.local/archive"
export REF_BATCH=20261212T204225Z-97eda740-001
node tools/reference/plugins.mjs check-plugins "$REF_BATCH"
node tools/reference/plugins.mjs replay "$REF_BATCH" giftManager
```

`hello` 采集默认和 helloworld，`assisted` 采集所有缺失配置并核对恢复，`replay` 在同一批次下创建独立重放目录。完整归档位于 `$REF_ARCHIVE_ROOT/$REF_BATCH/plugins/`。每种配置的 `observations.json` 记录身份、视口、路径、状态码、DOM、截图名、散列、操作回读和逐像素比较。空库迁移记录位于 `gift-migration.json`。

Rust 已在单独数据库启动 helloworld，实测先报告插件加载和初始化前回调，然后注册视图，最后执行初始化完成及数据库上下文回调。中文消息输出到标准错误，路由命令的 JSON 可独立解析。
