# 40 项需求的核对入口

本表按实施阶段列出 v1.0 的 40 项需求。改权、改密及数据回导后的登录结果见[自动化补验](acceptance.md#2026-12-16-自动化补验)。交互体验和已接受的差异见[7 项人工验收](acceptance.md#2026-12-16-用户签收与复验)。

| 需求 | 阶段 | 记录 | 状态 |
| --- | --- | --- | --- |
| BASE-01 | 01 | [原版与资源](inventory.md)、[画面索引](pages.md) | 已实现，有自动化证据 |
| BASE-02 | 01 | [原版与资源](inventory.md)、[逐项清单](inventory.json)、[画面索引](pages.md) | 覆盖 95 条核心声明、2 个框架入口、9 个菜单和 6 种配置 |
| BASE-03 | 01 | [原版与资源](inventory.md)、[画面索引](pages.md) | 已采集双端基线，交付实例验证码由用户复核 |
| AUTH-01 | 02 | [初始数据](../../resources/pear/seed.json)、[初始化迁移](../../database/migrations/2026_12_13_000000_create_pear_admin.rs)、[登录会话](../../tests/pear_auth.rs) | 原种子管理员可登录 |
| AUTH-02 | 02 | [登录浏览器记录](guest/comparison.json)、[登录会话](../../tests/pear_auth.rs) | 两种视口核对登录界面及验证码刷新 |
| AUTH-03 | 02 | [登录会话](../../tests/pear_auth.rs)、[登录浏览器记录](guest/comparison.json)、[拒绝分支补验](acceptance.md#隔离回归) | 用户已确认实际验证码登录，自动化另验停用账号和换图后旧码均被拒 |
| AUTH-04 | 02 | [登录会话](../../tests/pear_auth.rs)、[登录浏览器记录](guest/comparison.json) | HTTP 测试通过，用户已确认浏览器重开与注销 |
| AUTH-05 | 04 | [身份对照](authenticated-pages.md)、[登录会话](../../tests/pear_auth.rs)、[F06](acceptance.md#f06)、[改权矩阵](relogin.json) | 三种身份及角色、权限启停前后的菜单、按钮和直接请求均已核对 |
| SHELL-01 | 03 | [工作台交互](journeys/journeys.json)、[界面比对](authenticated-pages.md)、[路由边界](routes-parity.md) | 已实现，有自动化证据 |
| SHELL-02 | 03 | [工作台交互](journeys/journeys.json)、[界面比对](authenticated-pages.md)、[路由边界](routes-parity.md) | [双端工作台实测](../../tools/reference/parity_journeys.mjs)，第 31 个页签被拒绝并显示上限提示 |
| SHELL-03 | 03 | [工作台交互](journeys/journeys.json)、[界面比对](authenticated-pages.md)、[路由边界](routes-parity.md) | 已实现，有自动化证据 |
| SHELL-04 | 03 | [工作台交互](journeys/journeys.json)、[界面比对](authenticated-pages.md)、[路由边界](routes-parity.md) | 已实现，有自动化证据 |
| SHELL-05 | 03 | [工作台交互](journeys/journeys.json)、[界面比对](authenticated-pages.md)、[路由边界](routes-parity.md) | 已实现，有自动化证据 |
| ORG-01 | 04 | [组织写入与读回](journeys/organization.json)、[关系测试](../../tests/pear_access.rs) | 已实现，有自动化证据 |
| ORG-02 | 04 | [组织写入与读回](journeys/organization.json)、[关系测试](../../tests/pear_access.rs) | 已实现，有自动化证据 |
| RBAC-01 | 04 | [组织写入与授权](journeys/organization.json)、[界面身份](authenticated-pages.md) | 已实现，有自动化证据 |
| RBAC-02 | 04 | [组织写入与授权](journeys/organization.json)、[界面身份](authenticated-pages.md) | 已实现，有自动化证据 |
| RBAC-03 | 04 | [组织写入与授权](journeys/organization.json)、[授权树与提交](../../tests/pear_access.rs)、[F06](acceptance.md#f06)、[改权矩阵](relogin.json) | 两端各 25 次提交，12 次写入，13 次拒绝且无新增 |
| DICT-01 | 05 | [字典浏览器回放](authenticated-operations.json)、[数据库与表单](../../tests/pear_operations.rs) | 已实现，有自动化证据 |
| DICT-02 | 05 | [字典浏览器回放](authenticated-operations.json)、[数据库与表单](../../tests/pear_operations.rs) | 已实现，有自动化证据 |
| FILE-01 | 05 | [图片浏览器回放](authenticated-operations.json)、[文件读回与删除](../../tests/pear_operations.rs) | 已实现，有自动化证据 |
| FILE-02 | 05 | [图片浏览器回放](authenticated-operations.json)、[文件读回与删除](../../tests/pear_operations.rs) | 已实现，有自动化证据 |
| SELF-01 | 05 | [资料与头像实测](journeys/journeys.json)、[资料回读](../../tests/pear_access.rs)、[F08](acceptance.md#f08) | 刷新及重登后姓名、备注保留 |
| SELF-02 | 05 | [资料与头像实测](journeys/journeys.json)、[上传与读取](../../tests/pear_operations.rs) | 两端上传成功，旧保存地址返回 404，刷新后仍为原头像 |
| SELF-03 | 05 | [改密校验](../../tests/pear_access.rs)、[重登测试](../../tests/pear_auth.rs)、[F08](acceptance.md#f08) | 改密并注销后，旧密码被拒，新密码登录成功 |
| MAIL-01 | 06 | [真实表单与邮箱](mail.md)、[SMTP 与记录](../../tests/pear_operations.rs)、[单收件人补验](acceptance.md#隔离回归) | 单人和双人投递实收，断开邮箱后核对提示、列表及日志 |
| MAIL-02 | 06 | [真实表单与邮箱](mail.md)、[SMTP 与记录](../../tests/pear_operations.rs) | 已实现，有自动化证据 |
| LOG-01 | 06 | [审计](../../tests/pear_auth.rs)、[双类日志](../../tests/pear_operations.rs) | 已实现，有自动化证据 |
| LOG-02 | 06 | [审计](../../tests/pear_auth.rs)、[双类日志](../../tests/pear_operations.rs) | 已实现，有自动化证据 |
| MON-01 | 06 | [轮询与按钮](authenticated-pages.md)、[采样](../../tests/pear_operations.rs) | 已实现，有自动化证据 |
| MON-02 | 06 | [轮询与按钮](authenticated-pages.md)、[采样](../../tests/pear_operations.rs) | 已实现，有自动化证据 |
| OPS-01 | 07 | [数据交换与鉴权](../../tests/pear_cli.rs)、[运行登记](routes-parity.md)、[F11](acceptance.md#f11) | 用户接受回导及失败回滚行为，自动化另验回滚及恢复后重登的读写权限 |
| OPS-02 | 07 | [数据交换与鉴权](../../tests/pear_cli.rs)、[运行登记](routes-parity.md) | 已实现，有自动化证据 |
| PLUG-01 | 07 | [四插件浏览器实测](plugins.md)、[命令测试](../../tests/pear_cli.rs) | 已实现，有自动化证据 |
| PLUG-02 | 07 | [四插件浏览器实测](plugins.md)、[命令测试](../../tests/pear_cli.rs) | 已实现，有自动化证据 |
| PLUG-03 | 07 | [四插件浏览器实测](plugins.md)、[命令测试](../../tests/pear_cli.rs) | 已实现，有自动化证据 |
| PLUG-04 | 07 | [四插件浏览器实测](plugins.md)、[命令测试](../../tests/pear_cli.rs) | 兑换码流程已测，用户接受重复初始化行为 |
| UAT-01 | 08 | [验收记录](acceptance.md)、[归档校验与重放](pages.md) | 双端自动化已核对，用户已复验布局并签收 |
| UAT-02 | 08 | [验收记录](acceptance.md)、[归档校验与重放](pages.md) | 访客入口全覆盖，授权写操作按业务场景验证 |
| UAT-03 | 08 | [验收记录](acceptance.md)、[归档校验与重放](pages.md) | 7 项人工验收通过，两次反馈均已解决 |
