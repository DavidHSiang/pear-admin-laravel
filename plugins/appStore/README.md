# Pear 应用市场

独立 Pear 插件 `appStore`，面向带有原生「系统管理 → 插件」及 `plugin console` 命令的 Pear 宿主。支持 PostgreSQL、MySQL 和 SQLite。项目无需额外的 Python 服务。

- 新项目运行 `pear-admin-laravel init`，在「插件市场」勾选「应用市场」。创建项目后，在后台「系统管理 → 应用市场」打开。未勾选时不安装。
- 已有项目可在项目根目录执行 `pear-admin-laravel plugin install appStore --market --enable`，然后用 `pear-admin-laravel start` 重启。
- 离线安装可在插件源码目录执行 `pear-admin-laravel plugin build`，将生成的 ZIP 通过「插件 → 上传安装」安装并启用。
- 仅浏览需授予「应用市场」。安装和更新还需「插件」「管理插件」权限与当前账号密码。停用后市场入口和更新接口关闭，核心管理可继续使用。

市场只从 [Pear 公开目录](https://pear.davidhsiang.top/marketplace/catalog.json) 获取当前数据库的包。安装时校验大小、SHA-256 和清单。访问插件页时自动按 ID、语义化版本比对，正式版不会推荐预发布版本。批量升级会重新核对版本与摘要，保留原启用状态并统一重载。仅安装可信源码，已执行的数据库迁移不会自动撤销。
