# Pear Admin · Laravel for Rust

通过浏览器向导选择数据字典、图片上传、邮件管理、日志管理、系统监控等插件，配置 PostgreSQL 和应用端口，生成独立后台。未选插件的源码不会写入项目。

```sh
cargo install pear-admin-laravel --locked
pear-admin-laravel init my-admin
cd my-admin
pear-admin-laravel start
```

v2.1 的脚手架和本机测试邮箱均使用 Rust，无需安装 Python 或 curl。支持 macOS 和 Linux。Cargo 发行包首次创建项目或读取内置插件库时，从 GitHub 下载固定提交快照，逐个校验模板的 SHA-256 后缓存。后续可离线复用。

使用 `pear-admin-laravel init my-admin --minimal` 可跳过向导，仅生成核心功能。运行后台需要 Rust 1.99+、Node.js、npm 和 PostgreSQL。执行 `pear-admin-laravel stop --all` 可停止项目服务和专用数据库，保留数据。

用 `pear-admin-laravel update --check` 检查 GitHub 正式版。Cargo 用户也可以重新运行安装命令升级。详见[项目文档](https://github.com/DavidHSiang/pear-admin-laravel#项目脚手架)。
