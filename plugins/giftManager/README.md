# 兑换码管理

该插件默认关闭。首次使用时，在工程根目录执行下列命令，创建权限、菜单与两条示例记录。

```sh
pear-admin-laravel plugin enable giftManager
tools/pear-local start
tools/pear-local artisan gift init
```

以管理员身份重新加载后台，即可管理兑换码。重复初始化保留已有记录。如果只想临时启用，请在启动和初始化时都设置环境变量 `PEAR_PLUGINS=giftManager`。
