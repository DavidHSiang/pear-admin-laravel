# 按页重放 Pear Admin

原版固定在 `97eda740fee635740f145757a6ced9488f9e6174`。浏览器为 Chromium 148.0.7778.96，桌面使用 1440 × 900，窄屏使用 390 × 844。2026-12-13 的默认系统归档包含 56 对页面和操作画面，每项均保存两端原图、浏览器响应、DOM 字段与页面错误。56 对的主页面状态和已检查 DOM 字段一致，31 对全图像素相同。验证码、时间、日志、主机指标和动画的数值会随采集改变。[默认系统逐例结果](authenticated-results.json) · [采集条件与差异](authenticated-pages.md)

## 页面索引

表中用例可在默认配置下的 `desktop` 和 `narrow` 目录索引中分别定位。已登录浏览器使用隔离库中由两端测试框架创建的管理员、受限账号和无角色账号会话，再访问实际网页和接口。访客流程实际获取、刷新验证码图片，并提交错误答案；登录成功、成功后的记住我和退出有独立认证测试。2026-12-16 用户在 Rust 交付实例完成验证码登录、重开浏览器、注销与整体签收。磁盘、邮件及分页按钮的后续调整见[验收记录](acceptance.md)，原始采集与像素统计保留不变。[访客实测](guest/comparison.json) · [认证用例](../../tests/pear_auth.rs)

| 原版页面或操作 | 默认浏览器用例 | 原版与 Rust 的观察点 |
|---|---|---|
| 访客登录 | `guest-login` | 根地址跳转、输入框、密码显示、验证码刷新及失败提示。[桌面原图](key/guest-desktop.png) |
| 工作台与分析页 | `admin-shell`、`welcome`、`shell-user-tab` | 九个菜单入口、嵌入首页、恢复页签。独立流程点击通知、搜索、刷新、侧栏、全屏、主题、关闭及恢复页签。[窄屏工作台](key/workbench-narrow.png) · [操作结果](journeys/journeys.json) |
| 用户 | `user`、`user-filter`、`user-add-modal` | 三条种子账户按 admin 过滤成一条，可打开新增弹窗。[窄屏弹窗](authenticated/narrow-user-add-modal-flask.png) |
| 权限 | `power` | 权限树与工具栏，受限账号的访问结果另见权限用例。[数据及授权验证](../../tests/pear_access.rs) |
| 角色 | `role`、`role-create-refresh-delete` | 从新增取得“添加角色成功”，刷新仍可见，删除后刷新剩余数为 0；两次独立采集与两个视口都复验。 |
| 部门 | `dept` | 组织树与部门操作，用户关联与删除结果另由业务接口测试覆盖。 |
| 数据字典 | `dict` | 类型与数据表格、筛选、选中类型。HTTP 验证表单令牌、新增、编辑、启停、删除及批选错误后的保留状态。[业务测试](../../tests/pear_operations.rs) |
| 图片 | `file` | 图片表格、上传入口。HTTP 实际上传 PNG、SVG 和头像裁剪器的 PNG 内容加 JPG 文件名，检查可公开预览与删除后 404。[业务测试](../../tests/pear_operations.rs) |
| 登录和操作日志 | `log` | 两种数据接口按登录路径分流。失败 SMTP 条目、部门访问记录含状态、账号、地址。[受控代理插件](plugin-cases.json) |
| 主机监控 | `monitor`、`monitor-two-polls` | 实际等两次轮询，读取核心、内存、磁盘和运行时间；关闭提示后可再轮询。macOS 对照了系统实际挂载目录。 |
| 邮件 | `mail` | 搜索、表格及写信入口。隔离回环 SMTP 收到同一信件的两个收件人，断线后提示失败、没有新增发送记录，单删与批删可复验。[投递测试](../../tests/pear_operations.rs) |
| 个人中心与密码 | `profile`、`change-password` | 打开个人中心入口和修改密码表单。独立操作验证选图、裁剪、上传、旧更新地址返回 404、重新打开后原头像仍在。[刷新结果](key/profile-after-refresh.png) · [操作记录](journeys/journeys.json) |
| 普通与无角色账号 | `role-shell`、`role-user-access`、`no-role-shell`、`no-role-denied` | 按自己可见菜单打开或取得权限错误。保留原版无角色菜单请求的真实状态。[角色实测](authenticated-results.json) |
| 缺失页、错误方法、限频 | `plugin-default-hello`、`plugin-default-gift` 及 HTTP 套件 | 源码声明、方法、数字参数和真实错误页逐项对照；第 61 次请求核验原版限频消息。[路由结果](routes-parity.md) |
| 四个插件及恢复默认 | `hello`、`replacement`、`proxy-operation-log`、`gift-lifecycle`、默认菜单和恢复用例 | 独立启停、页面替换、受控代理源地址、礼品码新增编辑启停、刷新查询删除；礼品流程在两个独立实例复现。[插件场景](plugin-cases.json) · [礼品码原图](key/plugin-result.png) |

## 取回原图与记录

当前基线批次为 `20261212T204225Z-97eda740-001`。原始证据存放在私有根目录下同名子目录。默认系统首次和重复采集分别在 `authenticated-01/default` 与 `authenticated-final/default`，均由新启动的服务、数据库和浏览器上下文产生；礼品插件另有独立重复采集。九个采集组的观察时间、实际目录、文件 SHA-256，以及公开摘要的 SHA-256 均在[校验清单](replay-manifest.json)。提供给其他验收环境时应保留目录名和文件名。

```sh
batch=20261212T204225Z-97eda740-001
base="tools/reference/.local/archive/$batch"
python3 tools/reference/verify_replay.py check --batch-dir "$base"
python3 tools/reference/verify_replay.py resolve --batch-dir "$base" --run default-repeat --case narrow/admin-shell
python3 tools/reference/verify_replay.py resolve --batch-dir "$base" --run gift-repeat --case desktop/gift-lifecycle
python3 tools/reference/verify_replay.py migration-test --batch-dir "$base"
```

将资料复制到验收人员可读取的新目录可用下面的命令。`copy` 逐文件复制清单中的证据，再从新根目录核验。目标批次目录需要尚未存在。已有归档可直接使用 `check`。没有私有资料时可按[夹具说明](README.md)、[浏览器采集命令](authenticated-pages.md)和[路由复验命令](routes-parity.md)重新采集；新原图的动态区域会产生新的散列。

```sh
python3 tools/reference/verify_replay.py copy --batch-dir "$base" --to /path/to/new/archive
python3 tools/reference/verify_replay.py check --batch-dir "/path/to/new/archive/$batch"
```

`migration-test` 在临时目录完成复制后先核验全部证据，再分别移除一张 PNG、修改一份 HTTP 记录，确认两项都能被检出。修复临时副本后重新核验。截图来自原版隔离夹具；工作台和礼品页只展示种子数据，头像页使用临时测试档案。四张公开图保留所查原图字节。

## 补充的浏览器业务操作

邮件写信表单在两个视口、两套服务均实际投递至独立回环 SMTP 收件箱。停用收件端后，浏览器记录失败提示、查询无新增邮件以及操作日志；原始结果位于同批 `mail/default/mail.json`，12 张原图均可逐一核对。该轮有单独的完整性检查，与上方封存清单分别复验。[表单操作与失败提示原图](mail.md) · [邮件记录校验程序](../../tools/reference/parity_mail_check.py)

图片管理与两级字典在相同两种视口完成浏览器写操作、取消、确认、刷新与存储复查。分类删除保留下属值，以及两端删除请求使用相同记录编号的情况都有原始证据。[写操作与刷新对照](authenticated-pages.md#写操作补充验收) · [实际响应、URL 和截图散列](authenticated-operations.json)
