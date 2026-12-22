# 邮件管理

该插件提供邮件发送、记录查询及本机测试收件箱。默认启用时，`tools/pear-local start` 会按 `plugin.toml` 的 `[local]` 声明启动脚手架内置的 Rust SMTP 服务。邮件原文保存在 `storage/pear-local/mailbox/new/`。默认端口 11026 已被占用时，会改用其他可用端口。可用 `PEAR_SMTP_PORT` 显式指定端口。

需要外发时，在启动脚本的终端设置 `MAIL_HOST`、`MAIL_PORT`、`MAIL_FROM_ADDRESS` 和 `MAIL_ENCRYPTION`，按需设置 `MAIL_USERNAME` 和 `MAIL_PASSWORD`。STARTTLS 使用 `starttls`，隐式 TLS 使用 `smtps`。脚本检测到终端中的 `MAIL_HOST` 后会跳过本机收件箱。配置示例见 [.env.example](.env.example)。请勿提交发信凭据。
