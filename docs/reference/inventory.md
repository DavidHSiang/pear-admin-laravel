# 固定版本的入口与运行登记

参照提交为 `97eda740fee635740f145757a6ced9488f9e6174`，批次为 `20261212T204225Z-97eda740-001`。逐条声明的位置、源码链接、HTTP 方法、模板、访问控制和默认运行登记均可按 `routes[].id` 查找。[机器可读清单](inventory.json)

| 默认菜单 | 浏览器地址 |
| --- | --- |
| 用户管理 | /system/user/ |
| 权限管理 | /system/power/ |
| 角色管理 | /system/role/ |
| 部门管理 | /system/dept/ |
| 日志管理 | /system/log/ |
| 系统监控 | /system/monitor/ |
| 图片上传 | /system/file/ |
| 数据字典 | /system/dict/ |
| 邮件管理 | /system/mail/ |

清单包含 95 条核心路由声明、36 个核心模板、5 个插件模板及 971 个静态文件。框架的静态资源和上传访问入口列在 `framework_routes`。登录、分析、个人中心、弹层与错误页可通过 `routes`、`resources` 的路径和引用关系检索。`observations` 指向实际流量，`source-candidate` 表示仅从固定源码找到。旧版登录模板带有单独的历史依据。

| Flask 配置 | 注册路由数 | 实测登记 |
| --- | ---: | --- |
| 默认 | 97 | 核心、静态与上传 |
| helloworld | 99 | 示例页及蓝图静态入口 |
| replacePage | 97 | 根地址的绑定切换到替换页 |
| realip | 97 | 代理来源处理 |
| giftManager | 106 | 兑换码路由及 gift init |
| 恢复默认 | 97 | 路由、视图绑定、菜单和应用命令与首次默认相同 |

每项配置均记录实际工厂启动、全部方法、鉴权检查、命令帮助及输出摘要。插件工厂重复初始化时捕获的上游异常有类型和源码位置。初次迁移、初始化、导出、普通及强制导入的前后计数、关系摘要及命令结果保存在 `cli_roundtrip`。固定 Flask 在强制回导自己的导出文件时可能已经写入部分数据，然后报告时间字段错误。

在仓库根目录复核本次归档：

```sh
export REF_ARCHIVE_ROOT="$PWD/tools/reference/.local/archive"
export REF_BATCH=20261212T204225Z-97eda740-001
python3 tools/reference/inventory.py check-inventory "$REF_BATCH"
python3 tools/reference/verify.py part "$REF_BATCH" tracer
python3 -m unittest discover -s tools/reference
```
