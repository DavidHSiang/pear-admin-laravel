# 真实邮件表单与 SMTP 对照

固定 Flask 原版及 Laravel for Rust 各自连接独立的回环 SMTP 收件箱。批次 `20261212T204225Z-97eda740-001` 使用桌面 1440 × 900 和窄屏 390 × 844，两端合计四次浏览器流程，均通过。操作身份是通过各自框架私有测试会话建立的种子管理员。[机器可读观测](mail/mail.json)

| 操作 | 原版与 Rust 的实测结果 |
| --- | --- |
| 打开邮件管理，点“新增”，填入两个收件人、中文主题和正文，点“提交” | 提示“增加成功”，弹窗关闭。独立收件箱各收到一封 HTML 邮件，其主题、正文和两个信封收件人均吻合。 |
| 在列表按主题查询，删除并刷新再查 | 查询到一行，收件人和正文与发送表单一致。确认删除返回“删除成功”，刷新后查询为零。 |
| 停掉该服务自己的 SMTP 收件箱，打开新增弹窗再次发送 | 响应为 HTTP 200，JSON 的 `success` 为 `true`，界面显示“发送失败，请检查日志。”，随后关闭弹窗。新主题查不到记录，原收件箱仍为一封，操作日志出现失败记录。 |

桌面的查询结果见[原版截图](mail/desktop-flask-sent.png)和[Rust 截图](mail/desktop-rust-sent.png)。失败提示刚出现时的原图见[原版弹窗](mail/desktop-flask-refusal-feedback.png)和[Rust 弹窗](mail/desktop-rust-refusal-feedback.png)。完整的 12 张截图位于本批 `mail/default/`，包含窄屏及失败后返回列表的状态。

## 重放

在仓库根目录准备好参考批次后执行。第二条命令会为两端分配新数据库和回环端口，并临时启动与关闭两个收件箱。[夹具准备说明](README.md)

```sh
export REF_BATCH=20261212T204225Z-97eda740-001
python3 tools/reference/parity_authenticated.py --mail --batch "$REF_BATCH" --profiles default --output "tools/reference/.local/mail-replay-$(date +%s)"
python3 tools/reference/parity_mail_check.py "tools/reference/.local/archive/$REF_BATCH/mail/default"
```
