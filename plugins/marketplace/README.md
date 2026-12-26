# 插件市场入口

安装并启用此插件后，执行 `pear-admin-laravel start`。管理员从「系统管理 → 插件市场」进入。普通用户需要角色权限 `system:marketplace:main`。插件只负责打开市场，安装和启用下载的插件仍由项目维护者操作。

1.1.0 依次使用后台专用地址 `PEAR_ADMIN_MARKETPLACE_URL`、与创建向导共用的 `PEAR_MARKETPLACE_URL`、编译后台时指定的 `PEAR_DEFAULT_MARKETPLACE_URL`，最后使用本站 `/marketplace/index.html`。只在编译脚手架时指定默认地址不会改变现有后台。1.0.0 仍只读取共享地址。

请使用可信市场的完整 HTTPS 首页地址。构建默认地址必须以 `/index.html` 结尾，启动时显式指定的地址还允许本机回环 HTTP 调试。地址不能带账号、密码、查询参数或片段，错误配置会阻止跳转。独立市场需允许后台来源通过 iframe 加载。入口只传递数据库类型和内嵌显示选项。

```sh
PEAR_ADMIN_MARKETPLACE_URL=https://example.org/marketplace/index.html pear-admin-laravel start
```

要单独切回本地，请先将核验过的静态市场和安装包放入 `public/marketplace/`，然后运行 `PEAR_ADMIN_MARKETPLACE_URL=local pear-admin-laravel start`。创建向导仍沿用原先的配置。

停用入口可运行 `pear-admin-laravel plugin disable marketplace` 并重启。公开网站仍可独立访问。
