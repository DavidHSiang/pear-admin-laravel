# 插件市场入口

安装并启用此插件后，执行 `pear-admin-laravel start`。管理员从「系统管理 → 插件市场」进入。普通用户需要角色权限 `system:marketplace:main`。插件只负责打开市场，安装和启用下载的插件仍由项目维护者操作。

默认从本站 `/marketplace/index.html` 加载。将静态市场发布到 `public/marketplace/`，或在启动后台前将进程环境变量 `PEAR_MARKETPLACE_URL` 设为独立市场的完整 HTTPS 入口地址。网址不应包含查询参数或片段。独立站点需允许后台域名通过 iframe 加载。入口只传递数据库类型和内嵌显示选项。

```sh
export PEAR_MARKETPLACE_URL=https://example.org/marketplace/index.html
pear-admin-laravel start
```

停用入口可运行 `pear-admin-laravel plugin disable marketplace` 并重启。公开网站仍可独立访问。
