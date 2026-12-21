# 默认后台的双端浏览器对照

基准是 Pear Admin Flask 的 `97eda740fee635740f145757a6ced9488f9e6174`。同一台机器的 Chromium 148.0.7778.96 分别打开 Flask/SQLite 和 Rust/PostgreSQL，DPR 为 1，语言为 zh-CN，时区为 Asia/Shanghai。28 个场景各在 1440 × 900 与 390 × 844 测量一次。每次均有一对原始截图、页面状态码、DOM、浏览器异常和本地请求记录。[逐例结果](authenticated-results.json)

## 页面与交互

| 身份或场景 | 两版浏览器观察 |
| --- | --- |
| 访客 | 打开根地址跳到登录，看到用户名、密码、验证码及登录按钮。验证码按次随机绘制。 |
| admin | 打开工作台、分析面板及用户、角色、权限、部门、字典、监控、日志、邮件、图片九个菜单页面。分别记录按钮、表头、行数和动态请求。 |
| test | 看到已授权菜单，可打开用户表。 |
| wind | 壳页返回 200，菜单请求返回 500。直接打开用户管理，两版均返回原版 403 页面。 |
| 菜单、页签与筛选 | 从侧栏点击用户菜单，窄屏先用浮动侧栏开关。用户页签可查询 admin，刷新整个窗口后恢复此页签。独立的用户筛选记录从三行变为一行。 |
| 弹层与个人中心 | 用户表点击新增打开 iframe 表单。另测个人中心与修改密码页。 |
| 角色写入 | 点击新增，在弹层填写合成角色并提交。两版均提示“添加角色成功”。刷新后检查画面并通过列表接口重读该行，再从表格点击删除并确认，复查列表中该角色为零条。 |
| 监控 | 连续读取两轮轮询并检查字段。点击关闭程序后两版都显示“关闭命令已发送，请修改代码以生效。” |
| 默认插件状态 | 示例页及兑换码页返回 404。根地址仍为登录流程。通过回环代理访问部门管理时，审计日志记录回环地址。 |

桌面用户表可直接比较两幅截图。[Flask](authenticated/desktop-user-flask.png) · [Rust](authenticated/desktop-user-rust.png)

窄屏下的新增弹层也保留了未经处理的原图。[Flask](authenticated/narrow-user-add-modal-flask.png) · [Rust](authenticated/narrow-user-add-modal-rust.png)

## 阅读结果

`different_dom_fields` 比较页面标题、可见按钮、输入项、菜单、表头与行数、iframe 和视口。每对截图按 RGB 逐像素比较。`changed` 统计任意颜色变化的像素数，`changed_over_16` 统计至少一个通道差值超过 16 的像素数。HTTP 差集保留原版静态脚本与 Rust 端构建资产之间的请求差异。原图、哈希和时间可用于独立复核。

最终批次的 56 对页面主响应状态与上述 DOM 字段一致。31 对截图的所有 RGB 像素完全相同，包括管理员桌面工作台。另 25 对保留像素差异，每项记录都有数量和原图。修正 macOS 挂载卷枚举后，本机两版均显示 10 个卷详情按钮。

两端分别初始化角色和用户数据，创建或更新时钟会随初始化时间变化。验证码、仪表盘数字动画、CPU 与内存采样、磁盘容量和系统运行时版本也取各自的实际值。分析页面及个人中心沿用上游脚本顺序，直接打开时两侧的控制台均记录一次 `layui is not defined`。截图与浏览器记录保留了这些观察。

管理员、普通和无角色三个种子身份由 Flask `test_client.session_transaction` 和 Laravel `TestRequest::with_session` 在各自新建的本机测试库中建立。浏览器随后经过实际应用的正常路由、授权、CSRF、静态资源和数据接口。采集时阻止非本机网络请求。本轮身份夹具覆盖登录后的体验，人工识别当前验证码属于单独的验收项目。登录、真实 PNG、单次和并发重复提交、记住我和退出撤销的 HTTP 用例在 [认证测试](../../tests/pear_auth.rs)。

## 重放

先按[原版环境说明](README.md)准备固定源码、独立虚拟环境、依赖与 baseline 注册记录，并完成项目的生产前端构建。以下命令从仓库根目录运行。为每次重放选择一个新输出目录。原始记录只写入已忽略的 `tools/reference/.local`，发布的结果不包含 Cookie、会话值或应用密钥。

```sh
export REF_BATCH=20261212T204225Z-97eda740-001
export REF_ARCHIVE_ROOT="$(pwd -P)/tools/reference/.local/archive"
export REF_PG_BIN="$(pwd -P)/target/reference-tools/postgresql-18.6/bin"
export OUT="$REF_ARCHIVE_ROOT/$REF_BATCH/browser-replay-$(date +%Y%m%d%H%M%S)"
npm run build
python3 tools/reference/parity_authenticated.py --profiles default --batch "$REF_BATCH" --output "$OUT"
python3 tools/reference/parity_authenticated_report.py "$OUT/default"
tools/pear-local test pear_auth -- --test-threads=1
```

为每个配置重新启动的服务只监听回环地址。原版使用从固定 Git 提交展开的源代码与种子 SQLite 快照；Rust 使用独立 PostgreSQL 集群。临时应用密钥与会话文件在退出时销毁。当前批次的记录位置见 [authenticated-results.json](authenticated-results.json) 的 `raw` 字段。

## 写操作补充验收

图片管理和两级字典另用独立临时文件目录与数据库重放。原始业务请求、返回的中文消息、CSRF 请求头名称、刷新后的数据和截图哈希保存在[写操作对照表](authenticated-operations.json)。

| 业务 | 两端实测 |
| --- | --- |
| 图片管理 | 从原页面进入上传弹层，选择合成的 96 × 64 PNG，点击“开始上传”。刷新后从表格打开预览，并读回原地址验证字节散列。取消删除后文件仍可访问。确认删除后表格中为零条，旧文件地址返回 404。 |
| 字典分类和字典值 | 分别从弹层新增、编辑、启用，刷新整页后用“详情”重新进入子表，通过读取接口核对标签、值和状态。 |
| 分类删除 | 确认框显示“确定要删除该字典分类？字典值会一并删除！”。取消后分类与值均保留。确认后分类消失，相应字典值仍可按原编码读到。重新建立同编码分类时该值再次可见。 |
| 字典值删除 | 取消后原值保留。确认后刷新，按原编码重读子表，结果为零条。 |

字典分类和明细使用现存最大编号加一。删除最大编号再新增时，两版都可再次分配该编号。Rust 在事务内对对应字典表加锁，并发创建的项目取得不同编号。对照表保留两端实际请求 URL。Rust 浏览器发出的写请求均携带 `X-CSRF-TOKEN`，归档只记录头名称。

桌面预览展示了刚上传的合成图片。[Flask](authenticated/photo-preview-desktop-flask.png) · [Rust](authenticated/photo-preview-desktop-rust.png)

窄屏下重新进入子表后，编辑与启用状态仍然可见。[Flask](authenticated/dictionary-after-refresh-narrow-flask.png) · [Rust](authenticated/dictionary-after-refresh-narrow-rust.png)

```sh
export WRITE_OUT="$REF_ARCHIVE_ROOT/$REF_BATCH/writes-replay-$(date +%Y%m%d%H%M%S)"
python3 tools/reference/parity_authenticated.py --operations --profiles default --batch "$REF_BATCH" --output "$WRITE_OUT"
python3 tools/reference/parity_authenticated_report.py --operations "$WRITE_OUT/default"
```
