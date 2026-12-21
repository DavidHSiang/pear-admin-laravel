# HTTP 与命令入口对照

2026-12-13 以固定提交 `97eda740fee635740f145757a6ced9488f9e6174` 生成原版夹具，按六种配置分别启动 Rust 服务。2,732 次访客 HTTP 对照全部相符。971 个已分发的静态文件逐一匹配上游 Git blob。用例、源码行、菜单和框架入口见[原版清单](inventory.json)。

| 配置 | Flask 登记的规则 | Rust 对应业务方法 | 实际 HTTP 对照 |
|---|---:|---:|---:|
| 默认 | 97 | 97 | 447 |
| helloworld | 99 | 98 | 456 |
| replacePage | 97 | 97 | 447 |
| realip | 97 | 97 | 447 |
| giftManager | 106 | 106 | 488 |
| 恢复默认 | 97 | 97 | 447 |

原版默认有 95 条业务声明，另有静态文件与上传集合两条框架规则。两条图片删除声明各支持 GET 和 POST。比较程序从真正执行的 `route:list --json` 读取原生业务方法，从 HTTP 的 `Allow` 核对 OPTIONS，并逐个发送 HEAD。原版的 `<int:_id>`、`<int:id>` 和 Rust 的 `{id}` 对应相同地址位置。静态由框架读取，公开上传集合仅有 `photos`。helloworld 声明的静态子目录在上游没有文件，启用时 OPTIONS 可用，读取缺失文件显示原版 404 页面。Laravel 的 `/api/version`、健康检查及框架回调单独保留。

每个受保护的业务方法都以访客身份真实调用，检查状态、跳转目标与查询参数。脚本还验证错误方法、缺少或多余的尾斜杠、无效数字参数、未启用插件、公共验证码的图片类型、静态 CSS 内容和错误页。得到 621 次 HTTP 200、857 次 302、56 次 308 及 1,198 次 404。固定版本将方法错误转换为 404，并在超限时返回 HTTP 200 和“请求频率超限，请稍后再试。”。独立的已登录测试发出同一用户的第 61 次请求核验后者。[路由边界测试](../../tests/pear_routes.rs)

六种配置均真正执行了鉴权检查与命令帮助，核对每个声明的登录和权限标识，以及 `admin init/export/import`、`check auth`、`gift init` 的配置条件。部署迁移由 Laravel `migrate` 执行。隔离库中的导入导出、事务回滚，以及实际业务变更和 SMTP 交付另有测试。[CLI 数据核验](../../tests/pear_cli.rs) · [图片、字典、邮件、日志及监控](../../tests/pear_operations.rs)

## 复验

完成[基线首次运行](README.md)后，在仓库根目录执行。将下面的批次与代数换成待验证的夹具，`--seed-db` 指向该批运行登记生成的原版种子快照。每种配置使用独立的 Flask 源副本、会话和随机回环 HTTP 端口。Rust 使用专用路由测试数据库。

```sh
batch=20261212T204225Z-97eda740-001
run_dir="tools/reference/.local/runs/$batch"
out="tools/reference/.local/archive/$batch/parity/routes.json"
cargo build --locked
python3 tools/reference/parity_routes.py \
  --upstream "$run_dir/upstream.git" \
  --flask-python "$(pwd -P)/$run_dir/flask-4/venv/bin/python" \
  --seed-db "$run_dir/inventory-register-3mcv4n0m/pristine.sqlite3" \
  --output "$out"
tools/pear-local test pear_routes -- --test-threads=1
tools/pear-local test pear_operations -- --test-threads=1
tools/pear-local test pear_cli -- --test-threads=1
```

本次逐行记录的相对路径为 `parity/routes.json`，SHA-256 为 `a76c9bb757e19928dec3bf6321281058a5b28db1e276dc6a538933fdd58371dc`。记录保留每个方法、路径、身份边界的原版与 Rust 结果。浏览器登录后页面对照与交互结果见[逐页索引](pages.md)。
