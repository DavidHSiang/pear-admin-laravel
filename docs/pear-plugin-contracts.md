# Pear 独立插件联调约定 v1

适用 Pear CLI 2.2.0、Laravel for Rust 0.3.0、PostgreSQL。同一套安装包可单独运行，也能装到同一 Pear 工程里协作。各插件随包提供接口的副本或说明。下文的视图、函数、路由均为开发契约，需以实装验收证明。

| 市场插件 | 项目路径 | 独立价值 | optional | 管理权限 ID |
| --- | --- | --- | --- | --- |
| `membership` | `~/Code/pear-membership` | 观众用户中心、通用权益、套餐、收款、订单、额度、退款、运营 | 无 | 781000–781999 |
| `cinema` | `~/Code/pear-cinema` | 影视目录、Emby 条目跳转、求片、人工补片和到片通知 | `membership` | 782000–782999 |
| `downloadCenter` | `~/Code/pear-download-center` | 授权来源检索、候选比较、审批、下载与文件交付 | `cinema` | 783000–783999 |

三者均 `standalone = true`、`required = []`、`default_enabled = false`。注册菜单使用各自独占 ID，迁移文件名带插件前缀且保证时间戳不重名。独立项目不能改宿主。所有资源使用插件子目录，依赖声明需兼容宿主、mail 和彼此。所有可选接口调用都先检查 `crate::plugins::active()`、显式配置及接口存在性，不因停用后残留的表或视图放行。跨包依赖只在运行时查询，禁止创建引用别包的永久对象。任务、调度、命令、路由均须尊重启停，任务显式命名。

## 会员与影视站

前台身份复用宿主的 `users` 和 Laravel 会话，后台使用 Pear RBAC。仅会员插件注册前台登录、找回、验证与套餐页面。前台跳转使用 `GET /membership/login?return_to=...`、`GET /membership/plans?return_to=...`，参数为 URL 编码的站内相对路径，只允许单斜杠开头的本站安全路径。拒绝外站、控制字符、反斜杠及编码绕过。登录与付款成功保留原目标，GET 不能代提交求片。

影视站管理者显式选择免费或付费。独立免费站无须会员插件，允许观看入口和经邮箱验证的求片。付费站决不因会员组件停用、接口缺失或错误回退成免费。游客点播放或求片先去登录，有账号无有效权益的去套餐，已求片的显示禁用按钮，额度用尽时明确告知。播放为 `GET /cinema/emby/{id}` 校验后 302 到目标电影或单集的 Emby Web 页面，无站内播放器、无令牌直链。Emby 自有登录与本站会籍分开，影视站管理受限账号授权同步和失效重试。

会员插件提供下列数据库接口。对其他消费方同样开放，业务代码无需硬编码电影语义。

- 视图 `membership_entitlements_v1(user_id bigint, benefit_code text, valid_from timestamptz, valid_until timestamptz, quota_limit bigint, used bigint)`。只暴露已授予、未撤销、未冻结的当期有效权益。每用户每权益最多一行，时间左闭右开，永久有效的截止为 NULL。无记录即无权。额度 NULL 表示不限，0 表示无可用次数，used 为当前自然月消耗（UTC）。有效期与配额重置分开。影视播放查 `cinema.play`，求片查 `cinema.request`。支持其他自定义权益。提供配置这两项权益的可复现步骤。
- 函数 `membership_consume_v1(bigint, text, text, text, bigint)` 返回单个 boolean。按位置传用户 ID、权益码、消费方、幂等键、正整数数量。锁定会员权益，按数据库当前时间复核并原子扣次。消费方与幂等键唯一，相同请求重放沿用成功结果，不同用户、权益、数量冲突拒绝。无权或额度不足返回 false。影视站消费方 `cinema`，键 `follow:{case_id}:{user_id}`，单次 1。仅新关注调用，重复点击不重复扣。求片单、关注和扣次在同一事务中完成，拒绝或异常须回滚全部。播放只读，不扣次。

## 影视站与下载中心

开启联动由双方管理员配置。下载中心独立新建任务不需要以下视图，手工任务不得伪装成联动任务。会员、邮箱、站点凭据、下载 URL、本机绝对路径均不得通过联动传递。以下视图的提供方在自己的迁移里定义，可增加字段，不得更改现有字段含义。时间统一 timestamptz，ID 为正 bigint，指纹、复核 ID、交付标识为不透明 text。

影视站提供 `cinema_download_needs_v1`，一行代表一轮求片。仅导出已进入联动的需求。关闭、撤回或已入库时更新状态并保留原轮次。所有非空字段应可供消费者直接使用。

```sql
case_id bigint, need_version bigint, unit_key text, kind text,
title text, original_title text, release_year integer, external_ids jsonb,
season integer, episode integer, follower_count bigint, still_needed boolean,
check_id text, task_id bigint, task_version bigint, candidate_fingerprint text,
approved_for_download boolean, checked_until timestamptz
```

`kind` 为 `movie` 或 `episode`，剧集季集使用实际编号，外部 ID 对象键小写、值字符串，例如 `{"tmdb":"42"}`，剧集用剧 ID。原名、年份、电影的季集及未复核的末六列可为 NULL。新增关注者只改变关注数，不触发换版。需求实质变化要增加 need_version 并清空复核。

下载中心提供只含联动任务的追加式 `download_center_events_v1`。一条事件对应一个求片轮次。组合包逐集报告实际交付结果。

```sql
event_id bigint, task_id bigint, task_version bigint, case_id bigint,
need_version bigint, event_type text, check_id text, candidate_fingerprint text,
delivery_ref text, reason_code text, created_at timestamptz
```

事件类型为 `searching`、`waiting_source`、`pending_approval`、`recheck_requested`、`downloading`、`downloaded`、`delivered`、`rejected`、`failed`、`cancelled`。复核请求必须含 check_id 与候选指纹，交付必须含 delivery_ref，其他事件无关字段可为 NULL。按事件 ID 去重，补扫迟到记录，过期版本不得覆盖更新的状态。终态「已可播」优先。

1. 按 case_id 领取仍需要的需求，保留版本。站内审批以前禁止向下载器提交任何任务。审批绑定具体候选及目标集合，换包或范围变化须重新审批。
2. 审批成功写入 `recheck_requested`，每次复核使用新 check_id。影视站重查库存和内容许可，原样回填请求中的 check_id、task_id、task_version、candidate_fingerprint，明确 allowed 结果写至 approved_for_download，有效期写至 checked_until。有效期建议 5 分钟。未确认、已过期、需求变化或任一字段不匹配，下载中心暂停。提交前再次核对，所有目标都通过才允许发送。重试先查外部状态。
3. 实际下载且校验通过发 `downloaded`，影视站逐人通知并标注「正在入库」。在约定共享库目录完成文件交付后发 `delivered`，影视站触发 Emby 刷新并检查真实单元，确认可用再显示「播放」。交付失败可独立重试。另一插件不可用时暂停未提交的联动任务，保留历史，人工补片和手工下载仍可用。

## 验收

分别在纯净 PG 最小工程单装各 ZIP，再在同一宿主依次验证会员付费、影视跳转、按集求片、并发额度、批准前零提交、批准后复核、交付和逐人通知，停用后检查受限动作与独立功能。外部服务使用隔离的协议测试端点或官方沙箱，不实际收费、公开部署、上传市场或使用真实 PT 账户。管理端按 Pear 的字体、控件、层级与间距，借鉴 Halo 文章与页面管理中的筛选和列表，文字最小化、视觉优先。桌面与窄屏实测关键操作，提交可复查结果。
