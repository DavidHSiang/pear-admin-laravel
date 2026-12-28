# 主题插件使用与升级

本文对应支持主题 API 1 的开发版。已发布的 v2.2.3 不包含主题功能。市场和官网也需要使用支持主题的版本。只试本地主题时，无需市场账号、数据库扩展或在线目录。

## 选择适用范围

进入「系统管理 → 主题管理」，先选「前台」或「后台」，再选择主题。安装与启用分开。全站包可以只启用其中一端，也可以确认后一次应用到两端。

| 清单中的 `target` | 生效页面 | 示例 |
| --- | --- | --- |
| `admin` | 管理登录页、工作台、菜单、同源业务页和弹窗 | [海盐蓝](../examples/themes/theme-sea/)、[暮紫](../examples/themes/theme-dusk/) |
| `frontend` | 公开首页、账号中心、找回密码以及适配的功能插件页面 | [青林](../examples/themes/theme-grove/) |
| `both` | 前台、后台各有一份配置，可单独切换 | [潮汐](../examples/themes/theme-tide/) |

默认前台**保持原样**，后台使用内置「梨青」。未安装自定义首页插件时，启用前台主题后 `/` 提供内置首页，管理入口为 `/system/dashboard`。已接管首页的内容插件仍决定根路径如何跳转。选择「恢复原页」可还原原始入口及外观。共享登录页 `/system/passport/login` 始终使用后台主题。项目名、Logo、验证码、菜单和权限仍由项目管理。网站所在域名之外的页面不参与换肤。

| 青林 · 前台分栏首页 | 潮汐 · 全站包的前台首页 |
| --- | --- |
| ![青林](../examples/themes/theme-grove/preview.png) | ![潮汐](../examples/themes/theme-tide/preview.png) |

在仓库根目录构建开发版 CLI 和示例。以下命令使用本地文件，创建时按提示设置管理员。

```sh
cargo build --locked --manifest-path tools/Cargo.toml
export PATH="$PWD/tools/target/debug:$PATH"
(cd examples/themes/theme-grove && pear-admin-laravel plugin build)
(cd examples/themes/theme-tide && pear-admin-laravel plugin build)
(cd examples/themes/theme-dusk && pear-admin-laravel plugin build)

# 同一个包同时应用到前台和后台
pear-admin-laravel init demo-site --minimal --db-driver sqlite --no-marketplace \
  --theme examples/themes/theme-tide/dist/theme-tide-1.0.0.zip

# 分开选，后台用暮紫，前台用青林
pear-admin-laravel init demo-split --minimal --db-driver sqlite --no-marketplace \
  --theme examples/themes/theme-dusk/dist/theme-dusk-1.0.0.zip \
  --frontend-theme examples/themes/theme-grove/dist/theme-grove-1.0.0.zip
```

单独传 `--theme` 时按包的适用范围启用。一起传 `--frontend-theme` 时，前者只设置后台，后者只设置前台。只传 `--frontend-theme` 会保留默认后台。初始化时传 `--frontend-theme pear` 表示前台保持原样。

已创建的项目可以在根目录直接切换。以下示例从上面的 `demo-site` 开始。

```sh
cd demo-site
pear-admin-laravel plugin install --path ../examples/themes/theme-grove/dist/theme-grove-1.0.0.zip
pear-admin-laravel theme use theme-grove --target frontend
pear-admin-laravel theme list --json
pear-admin-laravel theme rollback --target frontend
pear-admin-laravel theme use theme-tide --target both
pear-admin-laravel theme doctor --target both
pear-admin-laravel start
```

两端各保留自己的上一版和每个主题的偏好。全站操作要么同时成功，要么都保持原样。回退和放弃回退一次只操作一端。任一端正在使用或保留用于回退的版本都不能卸载。旧命令和旧请求省略范围时仍按后台处理。

- `theme reset --target frontend` 恢复原有前台。要显式启用梨青前台，使用 `theme use pear --target frontend`。
- `theme reset --target both` 清空内置主题的两端设置。原有 `theme reset` 仍会恢复梨青保存的后台设置。
- 只需临时停用主题时，可按端[强制回退](#临时回退与恢复)，保留原设置。

## 创建前台和全站主题

```sh
pear-admin-laravel plugin init grove --kind theme --target frontend
pear-admin-laravel plugin init tide --kind theme --target both
cd tide
pear-admin-laravel plugin dev --watch
```

保留 `[theme].api = 1`。后台沿用根级 `layout`、`light`、`dark` 和 `login`。前台包只提供 `frontend` 对象，全站包必须同时提供两部分。以下是一个完整的全站 `theme.json` 示例。

```json
{
  "layout": {"navigation": "side-light", "radius": 8},
  "login": {"layout": "center"},
  "frontend": {
    "layout": {
      "navigation": "top", "homepage": "split", "listing": "magazine",
      "detail": "aside", "footer": "center", "width": 1120,
      "radius": 14, "density": "comfortable"
    },
    "light": {"primary": "#19664F", "onPrimary": "#FFFFFF"},
    "dark": {"primary": "#9EE3B3", "onPrimary": "#102D21"}
  }
}
```

前台只组合宿主提供的布局。主题包无法上传任意模板、脚本、样式或数据库代码。两端的色板字段、图片限制和发布流程相同，登录插图只属于后台。

| 前台布局字段 | 可选值 | 默认值 |
| --- | --- | --- |
| navigation | top、center、minimal | top |
| homepage | hero、compact、split | hero |
| listing | grid、list、magazine | grid |
| detail | article、wide、aside | article |
| footer | simple、center、hidden | simple |
| width | 720 至 1600 的整数，单位为像素 | 1120 |
| radius | 0 至 24 的整数，单位为像素 | 8 |
| density | compact、normal、comfortable | normal |

## 接入功能插件

后台继续使用公共页头和既有 Pear 变量。独立图库等插件通过根元素的 `data-pear-page` 声明前台页面类型。宿主也兼容博客、文档、会员、OAuth2 账号与影厅的既有样式资源。插件控制内容和路由，页面有对应区域时才应用布局。前台配色随同源快照更新，前后台浏览器偏好分开保存。文档阅读器停用站点主题后会恢复原有模式偏好。

新插件在前台 GET 路由输出完整 HTML，用 `data-pear-page` 标记页面。已有业务脚本、表单和授权逻辑保留在插件里。

```html
<!doctype html>
<html lang="zh-CN" data-pear-page="list">
<head><meta charset="utf-8"><title>作品</title></head>
<body>
  <header data-pear-slot="navigation">作品集</header>
  <main data-pear-slot="listing">
    <article>第一件作品</article>
    <article>第二件作品</article>
  </main>
  <footer data-pear-slot="footer">作品集</footer>
</body>
</html>
```

首页区域用 `data-pear-slot="homepage"`，详情区用 `data-pear-slot="detail"`，其下可放置一个同级 `article` 和 `aside`。可为按钮加 `data-pear-mode-toggle hidden`。CSS 用 `var(--pear-primary, #13724e)`、`var(--pear-surface, white)` 和 `var(--pear-text, #213042)` 等带回退值的变量，旧宿主仍能显示。

宿主仅处理普通完整 HTML 响应，最大 8 MiB。脚本和样式均来自本站，插件应允许同源资源。下载、流、预压缩文件、API 响应和后台页面不会被当作普通前台页面处理。

### 主题快照

| 页面 | 首屏脚本 | 已打开页面的主题刷新 | 只读查询 |
| --- | --- | --- | --- |
| 前台 | `/frontend/theme/current.js` | 可见页面调用 `PearFrontend.refresh()` 再次加载同一脚本 | `/frontend/theme/current.json` |
| 后台及共享登录页 | `/system/theme/current.js` | 顶层页面调用 `PearTheme.refresh()` 请求 `/system/theme/current.json` | `/system/theme/current.json` |

同一身份下，脚本和 JSON 都只返回本端实际生效的外观。图库的严格 CSP 禁止 `fetch`，前台仍可通过同源脚本刷新，无需放宽策略。

前台主题停用时，已打开的插件页会在刷新快照后清除主题变量和布局属性，内置首页会重新加载。已接管 `/` 的插件始终优先。

## 试用海盐蓝和暮紫

在仓库根目录构建本地脚手架。以下命令适用于 macOS、Linux 和 WSL 的 Bash 或 Zsh。临时调整当前终端的 PATH 不会覆盖已安装的版本。

```sh
cargo build --locked --manifest-path tools/Cargo.toml
export PATH="$PWD/tools/target/debug:$PATH"
pear-admin-laravel theme doctor
(cd examples/themes/theme-sea && pear-admin-laravel plugin build)
(cd examples/themes/theme-dusk && pear-admin-laravel plugin build)
```

| [海盐蓝](../examples/themes/theme-sea/theme.json) · 浅色侧栏与分栏登录 | [暮紫](../examples/themes/theme-dusk/theme.json) · 顶部导航与居中登录 |
| --- | --- |
| ![海盐蓝浅色工作台](../examples/themes/theme-sea/preview.png) | ![暮紫深色工作台](../examples/themes/theme-dusk/preview.png) |

在已升级的后台打开「主题管理 → 上传 ZIP」，选择示例目录下 `dist/` 中的 ZIP。也可在目标项目根目录执行以下命令，示例路径相对本仓库。

```sh
pear-admin-laravel plugin install --path examples/themes/theme-sea/dist/theme-sea-1.0.0.zip
pear-admin-laravel plugin install --path examples/themes/theme-dusk/dist/theme-dusk-1.0.0.zip
pear-admin-laravel theme list
```

安装只新增候选版本。选中卡片，预览工作台、用户管理、登录页和弹窗，可切换浅色、深色和窄屏。预览运行在独立的 Shadow DOM 样例内，不提交凭据或操作真实业务数据。放弃草稿不会修改全站或个人偏好。

选择后台并确认应用。需要截图中的暮紫效果时将默认模式设为深色。个人模式允许时，用户在当前浏览器中的选择优先。同源页面同步外观，其他设备在重新访问或回到前台时更新，未保存表单保持打开。遇到修订冲突请重新加载候选版本再操作。

## 新项目

向导第三步可展开「选择主题」，默认保留原前台和梨青后台。仅主动打开时读取公开主题目录。使用旧版市场或离线时仍可选梨青。命令行可用本地 ZIP 或市场 ID。生成时选定的主题会随项目启用，安装失败不会留下半成品。

```sh
pear-admin-laravel init sea-admin --minimal --db-driver sqlite --no-marketplace \
  --theme examples/themes/theme-sea/dist/theme-sea-1.0.0.zip
cd sea-admin
pear-admin-laravel start
```

指定公开主题时，把 `--theme` 后面的路径换成目录里的 ID，并去掉 `--no-marketplace`。例如在终端临时设置 `PEAR_THEME_MARKETPLACE_URL=https://example.org/marketplace/`。生成项目部署时要一同迁移其私有的 `storage/themes/`，该目录默认不进入 Git。

## 运维

在项目根目录执行。在线后台和 CLI 共用同一个带锁的注册表。切换已安装的主题无需重复编译或迁移。

| 命令 | 结果 |
| --- | --- |
| `pear-admin-laravel theme doctor` | 检查当前配置和适用于该端的所有已安装包图片。默认检查后台（`--target admin`），用 `--target frontend` 检查前台，`--target both` 检查两端 |
| `pear-admin-laravel theme list --json` | 查看已保存的选择、上一版、候选版本、修订号及资源故障。CLI 不读取宿主的强制回退开关 |
| `pear-admin-laravel theme use theme-sea --version 1.0.0` | 启用指定版本，省略版本时使用已安装的最高版本 |
| `pear-admin-laravel theme rollback` | 恢复上一次生效的版本及设置，消费这条回退记录 |
| `pear-admin-laravel theme reset` | 切回内置梨青，保留已安装主题和配置 |
| `pear-admin-laravel theme forget-rollback --yes` | 放弃回退保护，保留安装文件及设置。仅在确认无需回退时执行 |
| `pear-admin-laravel theme uninstall theme-sea --version 1.0.0` | 移除已解除引用的版本，保留设置。删除最后一个版本时可加 `--purge --yes` 清除设置 |

当前版本和回退版本均受保护。如果切回梨青后要卸载之前的主题，请先核对上一版本，在管理页选中它并确认「放弃回退」，再单独确认卸载。更新时先安装新版本，预览后手动启用。

- **权限**。在角色管理中勾选主题管理菜单，再独立分配预览、安装、应用、卸载权限。回退使用应用权限，放弃回退同时要求应用与卸载。写请求重新读取当前授权。市场官方身份与本机系统权限独立。
- **持久化**。备份数据库时单独备份整个 `storage/themes/`。其中 `registry.json` 保存主题声明、配置和最近 500 条操作，`failures.jsonl` 记录本地事务失败。磁盘保留规范化的 PNG，原始 ZIP 请另存。多实例须共享支持文件锁、原子替换的持久卷。禁止通过 Web 直接映射此目录。
- **隐私**。匿名请求只取得生效的外观和登录图片。使用私有主题时，访客仍能看到登录页实际使用的图像与颜色。私有权限保护原包和目录。

### 临时回退与恢复

强制回退或资源校验失败时，主题管理页按端显示实际外观和原因。原主题卡片从「使用中」变为「已配置」。偏好和上一版仍保留，当前版本和上一版都不能卸载。

| 受影响的范围 | 管理页显示 | 公开快照 | 强制回退开关 |
| --- | --- | --- | --- |
| 前台 | 前台 · 保持原样（临时） | `enabled=false`，恢复原页 | `PEAR_FRONTEND_THEME_FORCE_DEFAULT=true` |
| 后台及共享登录页 | 后台 · 梨青（临时） | `id=pear`、`loginImage=null`，停用自定义登录图 | `PEAR_ADMIN_THEME_FORCE_DEFAULT=true` |

- **强制回退**可只设置一端的开关，或用 `PEAR_THEME_FORCE_DEFAULT=true` 同时回退两端。设置或撤销开关后都要重启宿主。开关不改注册表或登录权限。管理页优先提示强制回退，撤销后若仍显示临时状态，请检查资源。
- **图片损坏**时按端运行 `pear-admin-laravel theme doctor`。全站包的登录图只影响后台，共用的预览图损坏会影响两端。在管理页重新上传同一份原始 ZIP，或用 `pear-admin-laravel plugin install --path` 指定原包路径。同版本不同摘要会被拒绝。
- **注册表损坏**时管理列表可能无法打开。请从备份恢复整个 `storage/themes/`，运行 `pear-admin-laravel theme doctor --target both` 复验，再撤销应急开关并重启。

确认开关已关闭、资源已修复后，刷新页面即可恢复原配置。若要主动更改配置，可用 `theme rollback` 回到上一版，或用 `theme reset` 重置所选端。

## 创作与分发

```sh
pear-admin-laravel plugin init lagoon --kind theme
cd lagoon
pear-admin-laravel plugin dev --watch
```

编辑 `theme.json` 后本机预览自动刷新，错误时保留上一份有效预览。可加 `--no-open`。按 Ctrl+C 后替换实际预览图，调整清单中的名称、作者、版本和简介，运行 `pear-admin-laravel plugin build`。检验规则见[主题包解析器](../tools/cargo/theme_package.rs)。

- `plugin.toml` 使用 `[plugin].kind = "theme"`，`[theme]` 声明 `api = 1`、`target`（`admin`、`frontend` 或 `both`）、`entry = "theme.json"` 和 `preview`。ID 与功能插件共享，保留内置 ID `pear`。
- 后台根级 `layout` 提供 `navigation`（`side-dark`、`side-light`、`top`）、`density`（`compact`、`normal`、`comfortable`）和 0 到 16 的整数 `radius`。登录布局使用 `login.layout`（`split` 或 `center`），可用 `login.image` 指向 `assets/` 下的单张图片。
- `light`、`dark` 可提供 `primary`、`onPrimary`、`text`、`surface`、`background`、`border`、`muted`、`danger`、`success`、`warning`、`focus`、`selected`、`hover`、`disabled`、`chart1` 至 `chart3`。仅允许六位十六进制颜色。主色与其前景、正文与表面均需满足至少 4.5 的对比度。
- ZIP 和解压总量均不超过 8 MiB，最多 12 个条目，每份清单或 JSON 最多 32 KiB。图片支持 PNG、JPEG、WebP，单边不超过 3072 像素，总像素不超过 4194304。禁止脚本、模板、CSS、SQL、外部地址、符号链接和未声明文件。功能插件应使用公共头及 `--pear-primary`、`--pear-surface`、`--pear-text` 等变量，写死颜色的第三方页面需单独适配。

在支持主题的市场登录后执行 `pear-admin-laravel plugin publish`。每个版本只上传一个跨数据库通用包，省略 `--driver`。公开免费主题需人工审核。官方账号可首次选择 `--access private` 或 `--access paid --price 19.90`，付费购买暂时关闭。私有包仅官方作者本人可通过 `pear-admin-laravel plugin download lagoon` 下载，再用 `plugin install --path` 安装。

市场网页入口为 `/store/themes`。新版免费目录 `/marketplace/themes-v2.json` 标明适用范围，旧目录 `/marketplace/themes.json` 只提供后台主题。新版客户端仅在新版端点不存在时回退，校验失败会中止。功能插件继续使用 `catalog.json`。后台先读取 `PEAR_THEME_MARKETPLACE_URL`，再读取 `PEAR_MARKETPLACE_URL`、构建时的 `PEAR_DEFAULT_MARKETPLACE_URL` 和官方默认市场。建议配置以 `/marketplace/` 结尾的 HTTPS 目录。仅本机调试允许回环 HTTP。安装时重新读取目录，核对 ID、版本、内容摘要、尺寸和清单，不接受前端指定下载源。

## 升级旧工程

已有后台主题的工程升级后，原注册表和旧包按后台读取。前台默认不接管，已有页面继续工作。升级前备份 `storage/themes/`，同步切换所有写入该目录的 Web 实例和 CLI。旧程序写回注册表可能丢掉新增的前台字段。回到旧程序前请同时恢复升级前的目录。仅升级本机 CLI 无法为旧宿主增加页面渲染能力。


更新 CLI 不会覆盖已有项目。用 `theme doctor` 确认支持情况。旧工程请先提交业务改动并备份数据库和私有存储，在独立分支按下面的顺序合并。

1. 分别用原脚手架和新脚手架在两个空目录生成**同名、同显示名称、同数据库、同模块**的基线项目。使用 `--minimal` 或原来的 `--plugins` 参数，不引入主题包。对比两份基线，再以旧基线为共同起点将差异合并进业务项目。保留自定义代码、`.env`、`storage/`、管理员和数据库配置。不要用新项目覆盖原目录。
2. 对照新工程合并 Cargo 依赖、`src/theme_*.rs`、`src/http/handlers/frontend.rs`、`resources/views/frontend/`、`public/static/system/frontend/`、主题路由和守卫、控制台与权限种子、主题迁移、公共模板、前端样式与脚本、登录页及测试。使用生成工程中的相对路径。若自定义插件与宿主依赖同名且约束不同，先给插件依赖换名，例如 `legacy_sha2 = { package = "sha2", version = "0.10" }`，并修正对应 Rust 引用。
3. 检查旧插件、菜单和 `pear_plugin_powers` 是否占用 `/system/theme/`、`/frontend/theme/` 或 `system:theme:*`。解决冲突再执行 `pear-admin-laravel plugin sync`。迁移按权限编码定位，不覆盖同 ID 的业务数据。回导旧备份会补齐缺失菜单，冲突时整次回滚。
4. 在隔离测试库先执行 `cargo run -- migrate`、`npm ci`、`npm run build` 和 `cargo test --test themes`。工程测试会重建测试库，请使用专用 `DATABASE_URL`。检查验证码登录、授权、上传、回退和自定义插件。验证后再安排业务环境迁移和重启。
5. 升级失败时先停止新进程，恢复备份的数据库、项目版本和主题存储，再重启旧版。只遇到配色异常时可优先使用强制默认外观开关。
