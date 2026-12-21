"""Source plugin commands. Only topology changes need a rebuild."""

from contextlib import contextmanager
import fcntl
import json
import os
from pathlib import Path
import shutil
import tempfile
import zlib

from . import catalog


def add_parser(commands):
    plugin = commands.add_parser("plugin", help="查看和管理源码插件")
    actions = plugin.add_subparsers(dest="plugin_action", required=True)
    listing = actions.add_parser("list", help="查看内置插件和当前项目的安装、启用状态")
    listing.add_argument("--json", action="store_true", help="以 JSON 数组输出")
    install = actions.add_parser("install", help="安装插件源码，安装后按需启用")
    install.add_argument("id", nargs="?", help="内置插件 ID")
    install.add_argument("--path", type=Path, help="受信任的本地插件目录，目录名与插件 ID 相同")
    install.add_argument("--enable", action="store_true", help="安装时同时启用，可补齐已启用插件新增的依赖")
    for action, help_text in (
        ("enable", "启用已安装插件"),
        ("disable", "禁用插件并保留源码与数据"),
        ("make", "创建并启用带菜单、视图和路由的示例插件"),
        ("uninstall", "备份后移除插件源码，保留数据库中的表和数据"),
    ):
        sub = actions.add_parser(action, help=help_text)
        sub.add_argument("id", help="插件 ID")
        if action == "uninstall":
            sub.add_argument("--backup-dir", type=Path, default=Path.home() / ".local/share/pear-admin-laravel/backups",
                             help="项目外的备份目录，默认 %(default)s")
    actions.add_parser("sync", help="根据已安装的插件重新生成注册、资源和依赖")


@contextmanager
def _locked(folder: Path):
    # The directory survives atomic replacements of both configuration files.
    fd = os.open(folder, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as err:
            raise RuntimeError("当前项目正在处理其他插件操作，请稍后重试。") from err
        yield
    finally:
        os.close(fd)


def _replace(path: Path, content: bytes):
    fd, temp = tempfile.mkstemp(dir=path.parent)
    try:
        with os.fdopen(fd, "wb") as writer:
            writer.write(content)
            if path.exists():
                os.fchmod(fd, path.stat().st_mode & 0o777)
        os.replace(temp, path)
    finally:
        Path(temp).unlink(missing_ok=True)


def _save(folder, plugins, active):
    catalog.validate(plugins, active)
    content = json.dumps(sorted(active)) + "\n"
    _replace(folder / "enabled.json", content.encode())


def _required_by_active(key, installed, active):
    return any(key in plugin.required for name, plugin in installed.items() if name in active)


def _list(installed, active, available, as_json):
    records = []
    for key, plugin in sorted((available | installed).items()):
        records.append(dict(id=key, name=plugin.name, version=plugin.version, category=plugin.category,
                            description=plugin.description, default_enabled=plugin.default_enabled,
                            installed=key in installed, enabled=key in active, available=key in available,
                            required=plugin.required, optional=plugin.optional))
    if as_json:
        print(json.dumps(records, ensure_ascii=False, indent=2))
        return
    for record in records:
        state = "已启用" if record["enabled"] else ("已禁用" if record["installed"] else "未安装")
        deps = "  依赖 " + ", ".join(record["required"]) if record["required"] else ""
        print(f"{state}  {record['id']}  {record['version']}  {record['name']}{deps}")


def _check_sample_route(root, installed, name):
    menus = [root / "resources/pear/seed.json"]
    menus.extend(package.path / "permissions/menu.json" for package in installed.values())
    for menu in menus:
        if not menu.is_file():
            continue
        contents = json.loads(menu.read_text(encoding="utf-8"))
        if not isinstance(contents, dict) or not isinstance(contents.get("powers"), list):
            raise ValueError(f"权限数据格式无效 {menu}")
        for power in contents["powers"]:
            if not isinstance(power, dict):
                raise ValueError(f"权限数据格式无效 {menu}")
            url = str(power.get("url") or "").rstrip("/")
            if url == f"/system/{name}" or power.get("code") == f"system:{name}:main":
                raise ValueError(f"已有同名路由或权限，无法创建插件 {name}。")


def _make(path: Path):
    name = catalog.check_id(path.name)
    for folder in ("src", "permissions", f"resources/views/plugins/{name}"):
        (path / folder).mkdir(parents=True)
    (path / "plugin.toml").write_text(f'''[plugin]
id = "{name}"
name = "{name}"
version = "0.1.0"
category = "business"
description = "{name} 示例页面"
default_enabled = true

[dependencies]
required = []
optional = []
''', encoding="utf-8")
    (path / "src/mod.rs").write_text('''use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::pear::{Policy, render};
use crate::plugins::Hooks;

const URL: &str = "/system/__ID__/";
const TEMPLATE: &str = "plugins/__ID__/index";

pub const HOOKS: Hooks = Hooks {
    routes: Some(routes),
    policies: &[(
        "GET",
        URL,
        Policy {
            login: true,
            permission: Some("system:__ID__:main"),
            audit: false,
            limit: None,
        },
    )],
    ..Hooks::EMPTY
};

fn routes(route: &mut Router) {
    route.get(URL, index);
}

async fn index(req: Request) -> laravel::Result<Response> {
    render(&req, TEMPLATE, json!({})).await
}
'''.replace("__ID__", name), encoding="utf-8")
    menu = dict(id=1000 + zlib.crc32(name.encode()) % 8000, name=name, type="1", code=f"system:{name}:main",
                url=f"/system/{name}/", parent_id=1, open_type="_iframe", icon="layui-icon layui-icon-list",
                sort=20, enable=1)
    (path / "permissions/menu.json").write_text(json.dumps({"powers": [menu]}, indent=2) + "\n", encoding="utf-8")
    (path / f"resources/views/plugins/{name}/index.html").write_text(f'''<!doctype html>
<html lang="zh-CN">
<head>
    <meta charset="utf-8">
    <title>{name}</title>
</head>
<body class="pear-container">
    <div class="layui-card">
        <div class="layui-card-header">{name}</div>
        <div class="layui-card-body">编辑 plugins/{name}/resources/views/plugins/{name}/index.html 自定义此页面。</div>
    </div>
</body>
</html>
''', encoding="utf-8")


def _source(args, available):
    if args.path is not None:
        plugin = catalog.read(args.path.expanduser().absolute())
        if args.id and args.id != plugin.id:
            raise ValueError("指定的 ID 与本地插件清单不一致。")
        return plugin
    if not args.id:
        raise ValueError("请指定插件 ID 或 --path 本地插件目录。")
    source = catalog.discover(available).get(catalog.check_id(args.id))
    if not source:
        raise ValueError(f"找不到内置插件 {args.id}，可使用 --path 安装本地插件。")
    return source


def _backup(root, path, directory):
    base = directory.expanduser().resolve()
    if base.is_relative_to(root):
        raise ValueError("请指定项目以外的备份目录。")
    base.mkdir(mode=0o700, parents=True, exist_ok=True)
    backup = Path(tempfile.mkdtemp(dir=base, prefix=f"{path.name}-")) / path.name
    try:
        shutil.copytree(path, backup, symlinks=True)
    except BaseException:
        shutil.rmtree(backup.parent)
        raise
    return backup


def _change(args, root, available, installed):
    from . import project

    action = args.plugin_action
    folder = root / "plugins"
    state = folder / "enabled.json"
    active = catalog.configured(folder)
    before = state.read_bytes() if state.exists() else None
    source = _source(args, available) if action == "install" else None
    key = source.id if source else catalog.check_id(args.id)
    target = folder / key
    removing = action == "uninstall"
    with tempfile.TemporaryDirectory(prefix=".pear-plugin-", dir=root) as temporary:
        staged = Path(temporary) / key
        if removing:
            if key not in installed:
                raise ValueError(f"插件 {key} 尚未安装。")
            remaining = {name: plugin for name, plugin in installed.items() if name != key}
            catalog.order(remaining)
            if active is None:
                active = catalog.defaults(remaining)
            active = active - {key}
            catalog.validate(remaining, active)
            backup = _backup(root, target, args.backup_dir)
            target.rename(staged)
        else:
            if key in installed or target.exists() or target.is_symlink():
                raise FileExistsError(f"插件 {key} 已存在，未覆盖任何文件。")
            if source:
                if root.is_relative_to(source.path.resolve()):
                    raise ValueError("不能把当前项目或其父目录作为插件安装。")
                shutil.copytree(source.path, staged, symlinks=True,
                                ignore=lambda _, names: [n for n in names if catalog.excluded(Path(n))])
            else:
                _check_sample_route(root, installed, key)
                _make(staged)
            plugin = catalog.read(staged)
            if not (staged / "src/mod.rs").is_file():
                raise ValueError(f"插件 {key} 缺少 src/mod.rs。")
            proposed = installed | {key: plugin}
            catalog.order(proposed)
            if active is None:
                active = catalog.defaults(proposed) - {key}
            if not source or args.enable:
                active = active | {key}
            elif key in active or _required_by_active(key, installed, active):
                raise ValueError(f"当前启用配置需要 {key}。请在安装命令后加 --enable，同时安装并启用该插件。")
            catalog.validate(proposed, active)
            target.mkdir()
            try:
                staged.replace(target)
            except BaseException:
                target.rmdir()
                raise
        try:
            _save(folder, catalog.discover(folder), active)
            project.sync(root)
        except BaseException as error:
            try:
                if removing:
                    staged.rename(target)
                else:
                    target.rename(staged)
            except OSError as restore_error:
                hint = f"。源码备份保存于 {backup}" if removing else ""
                error.add_note(f"恢复 {target} 失败 {restore_error}{hint}")
            try:
                if before is None:
                    state.unlink(missing_ok=True)
                elif not state.exists() or state.read_bytes() != before:
                    _replace(state, before)
            except OSError as restore_error:
                error.add_note(f"恢复 {state} 失败 {restore_error}")
            raise
    if removing:
        print(f"已卸载 {key}，数据库中的表和数据保留。源码备份保存于 {backup}")
    elif source and key in active:
        print(f"已安装并启用 {key}。")
    elif source:
        print(f"已安装 {key}。运行 pear-admin-laravel plugin enable {key} 启用。")
    else:
        print(f"已创建并启用 {key}。启动后使用管理员账号访问 /system/{key}/。")
    print("请运行 tools/pear-local start 重新构建、迁移并启动项目。")


def run(args, root: Path, available: Path) -> int:
    from . import project

    action = args.plugin_action
    root = root.resolve(strict=True)
    marker = root / "pear-project.json"
    if action == "list" and not marker.exists():
        _list({}, set(), catalog.discover(available), args.json)
        return 0
    if marker.is_symlink() or not marker.is_file():
        raise ValueError("请在含 pear-project.json 的 Pear Admin v2 项目根目录中运行。")
    metadata = json.loads(marker.read_text(encoding="utf-8"))
    if (not isinstance(metadata, dict) or metadata.get("format") != 2
            or not isinstance(metadata.get("files", {}), dict)):
        raise ValueError("项目的插件格式不兼容，请使用对应版本的脚手架。")
    folder = root / "plugins"
    with _locked(folder):
        if action in ("install", "uninstall", "make"):
            _change(args, root, available, catalog.scan(folder))
            return 0
        installed = catalog.discover(folder)
        if action == "list":
            _list(installed, catalog.enabled(folder, installed), catalog.discover(available), args.json)
        elif action in ("enable", "disable"):
            key = catalog.check_id(args.id)
            if key not in installed:
                raise ValueError(f"插件 {key} 尚未安装。")
            active = catalog.configured(folder)
            if active is None:
                active = catalog.defaults(installed)
            repairing = key not in active and _required_by_active(key, installed, active)
            active = active | {key} if action == "enable" else active - {key}
            _save(folder, installed, active)
            if repairing:
                print(f"已启用 {key}。如已修改 plugin.toml，请运行 pear-admin-laravel plugin sync 后重新构建并启动应用。")
            else:
                print(f"已{'启用' if action == 'enable' else '禁用'} {key}，重启应用后生效。")
        else:
            project.sync(root)
            print("已同步插件。请运行 tools/pear-local start 重新构建、迁移并启动项目。")
            print("已迁移的插件若新增了菜单或权限，请再运行 tools/pear-local artisan admin init 补齐新增项，保留已有授权。")
    return 0
