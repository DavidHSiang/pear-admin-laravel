"""One-shot loopback wizard and non-interactive CLI."""

import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
from importlib.resources import files
import json
import os
from pathlib import Path
import secrets
import shlex
import subprocess
import sys
import threading
import time
import webbrowser

from . import catalog, destroy, lifecycle, project, source

if __package__ == "tools.scaffold":
    from .. import pear_services
else:
    import pear_services


def _message(err: BaseException) -> str:
    return "\n".join([str(err), *getattr(err, "__notes__", ())])


def instructions(dest: Path) -> str:
    directory = dest.name if dest.parent == Path.cwd() else str(dest)
    return f"cd {shlex.quote(directory)}\n{source.COMMAND} start"


def run_local(action: str, *, stop_all: bool = False) -> int:
    root = Path.cwd()
    project.require_root(root)
    launcher = root / "tools/pear-local"
    if not launcher.is_file() or launcher.resolve() != launcher:
        raise ValueError("请检查项目内的 tools/pear-local 启动脚本是否缺失或为符号链接。")
    argv = [sys.executable, str(launcher), action]
    if stop_all:
        # Launchers before 2.0.2 silently ignored --all and lacked pear_services.
        if not launcher.with_name("pear_services.py").is_file():
            with pear_services.project_lock(root):
                pear_services.stop_all(root)
            print("项目服务和本机专用数据库已停止，数据已保留。")
            return 0
        argv.append("--all")
    os.execv(sys.executable, argv)


def parse_modules(names) -> frozenset[str]:
    if not isinstance(names, list) or not all(isinstance(s, str) for s in names):
        raise ValueError("请选择有效模块。")
    return frozenset(names)


def _wizard_config(parent: Path, name: str, packages: dict[str, catalog.Plugin]) -> dict:
    active = catalog.defaults(packages)
    config = {"parent": str(parent), "name": name, "features": {}, "plugins": {}, "required": {}}
    for key, plugin in packages.items():
        group = "features" if key in active else "plugins"
        description = plugin.description
        if plugin.default_enabled and key not in active:
            description += "（需先启用依赖）"
        config[group][key] = [plugin.name, description]
        config["required"][key] = plugin.required
    return config


class Wizard(HTTPServer):
    def __init__(self, parent: Path, name: str, available: Path):
        config = _wizard_config(parent, name, catalog.discover(available))
        config["dbPort"] = project.pear_settings.available_port(15433)
        config["httpPort"] = project.pear_settings.available_port(18082)
        super().__init__(("127.0.0.1", 0), Handler)
        self.timeout = 1
        self.available = available
        self.parent = parent
        self.created = None
        self.origin = f"http://127.0.0.1:{self.server_port}"
        self.path = "/" + secrets.token_urlsafe(24) + "/"
        # Treat directory names as data, even inside a script element.
        payload = json.dumps(config, ensure_ascii=True).replace("<", r"\u003c")
        html = files(__package__).joinpath("wizard.html").read_text(encoding="utf-8")
        self.html = html.replace("__CONFIG__", payload).encode()

    def get_request(self):
        sock, addr = super().get_request()
        sock.settimeout(5)
        return sock, addr


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def _allowed(self):
        return (self.path == self.server.path and
                self.headers.get("Host") == f"127.0.0.1:{self.server.server_port}")

    def _reply(self, status, value):
        html = isinstance(value, bytes)
        body = value if html else json.dumps(value, ensure_ascii=False).encode()
        self.send_response(status)
        self.send_header("Content-Type", ("text/html" if html else "application/json") + "; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("Content-Security-Policy",
                         "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; "
                         "connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if not self._allowed():
            return self._reply(404, {})
        self._reply(200, self.server.html)

    def do_POST(self):
        if not self._allowed() or self.headers.get("Origin") != self.server.origin:
            return self._reply(403, {})
        if self.headers.get_content_type() != "application/json":
            return self._reply(415, {})
        try:
            size = int(self.headers.get("Content-Length", 0))
            if not 0 < size <= 8192:
                return self._reply(413, {})
            form = json.loads(self.rfile.read(size))
            if not isinstance(form, dict) or not isinstance(form.get("name"), str):
                raise ValueError("请输入项目名称。")
            project_dir = project.create(self.server.parent, form["name"], parse_modules(form.get("modules")),
                                         self.server.available, settings=form.get("settings"))
        except (ValueError, OSError, RuntimeError, subprocess.TimeoutExpired) as err:
            return self._reply(400, {"error": _message(err)})
        self.server.created = project_dir
        self._reply(201, {"directory": str(project_dir), "commands": instructions(project_dir)})


def wizard(parent: Path, name: str, launch_browser: bool, available: Path) -> Path:
    with Wizard(parent, name, available) as server:
        url = server.origin + server.path
        print(f"请在本机打开以下地址选择模块（15 分钟内有效，Ctrl+C 取消）\n{url}", flush=True)
        if launch_browser:
            threading.Thread(target=webbrowser.open, args=(url,), daemon=True).start()
        deadline = time.monotonic() + 900
        while not server.created:
            if time.monotonic() >= deadline:
                raise RuntimeError("页面已过期，请重新运行 init。")
            server.handle_request()
        return server.created


def database_options(args, parser):
    config = {key: getattr(args, key) for key in ("mode", "host", "db_port", "database", "username", "http_port")
              if getattr(args, key) is not None}
    if not config and not args.db_password_stdin:
        return None
    if not args.all and not args.minimal and args.modules is None:
        parser.error("命令行配置数据库时请同时指定 --minimal、--all 或 --plugins。也可直接运行 init 在浏览器中配置。")
    if args.db_password_stdin:
        line = sys.stdin.readline(514)
        if not line:
            raise ValueError("没有读到数据库密码。")
        config["password"] = line.removesuffix("\n")
    elif args.mode == "external":
        if not sys.stdin.isatty():
            raise ValueError("请用 --db-password-stdin 从标准输入读取数据库密码。")
        import getpass
        config["password"] = getpass.getpass("数据库密码：")
    return config


def main() -> int:
    parser = argparse.ArgumentParser(prog=source.COMMAND, description="创建和管理 Pear Admin · Laravel for Rust 项目")
    parser.add_argument("--version", action="version", version=f"{source.COMMAND} {source.VERSION}")
    commands = parser.add_subparsers(dest="action", required=True)
    init = commands.add_parser("init", help="打开本机选配页面，或指定模块直接创建项目")
    init.add_argument("directory", nargs="?", type=Path, help="新项目目录，默认在当前路径下创建")
    options = init.add_mutually_exclusive_group()
    options.add_argument("--no-open", action="store_true", help="仅打印选择页地址")
    options.add_argument("--all", action="store_true", help="生成全部模块和插件")
    options.add_argument("--minimal", action="store_true", help="仅生成核心后台")
    options.add_argument("--modules", "--plugins", help="用逗号分隔插件 ID，通过 plugin list 查看可用插件")
    db = init.add_argument_group("数据库和网页端口（非交互式创建）")
    db.add_argument("--db-mode", dest="mode", choices=("local", "external"), help="本机独立实例或已有 PostgreSQL")
    db.add_argument("--db-host", dest="host", help="PostgreSQL 主机名或 IP，默认 127.0.0.1")
    db.add_argument("--db-port", help="数据库端口，本机默认 15433，已有实例默认 5432")
    db.add_argument("--db-name", dest="database", help="专用数据库名，默认 pear_app")
    db.add_argument("--db-user", dest="username", help="数据库用户名，默认 pear_local")
    db.add_argument("--db-password-stdin", action="store_true", help="从标准输入读取一行密码，本机默认自动生成")
    db.add_argument("--port", dest="http_port", help="网页端口，默认 18082")
    commands.add_parser("start", help="在当前项目根目录构建、迁移并启动后台",
                        description="请在包含 pear-project.json 的项目根目录运行，使用该项目的本机启动配置。")
    stop = commands.add_parser("stop", allow_abbrev=False, help="停止当前项目的应用和插件服务",
                               description="在项目根目录停止应用和插件服务。默认保持数据库运行状态不变。")
    stop.add_argument("--all", action="store_true", help="同时停止项目专用 PostgreSQL，保留数据，不停止外接数据库")
    commands.add_parser("db", help="启动项目专用 PostgreSQL 或检查已有数据库连接",
                        description="在项目根目录启动本机专用数据库，或通过 psql 验证外接数据库连接，不执行应用迁移。")
    remove = commands.add_parser("destroy", allow_abbrev=False, help="停止服务并永久删除生成的项目")
    remove.add_argument("directory", type=Path, help="要删除的工程目录，请在项目外执行")
    confirmation = remove.add_mutually_exclusive_group()
    confirmation.add_argument("--dry-run", action="store_true", help="只预览目录和删除范围，不停止服务")
    confirmation.add_argument("--yes", action="store_true", help="跳过输入目录名确认，仍会校验目标与服务归属")
    lifecycle.add_parser(commands)
    install = commands.add_parser("install", help="安装包含核心与插件源码的独立命令")
    install.add_argument("--bin-dir", type=Path, default=Path.home() / ".local/bin", help="安装目录")
    install.add_argument("--upgrade", action="store_true", help="备份并升级已安装的 Pear 脚手架")
    args = parser.parse_args()
    try:
        if args.action in ("start", "stop", "db"):
            return run_local(args.action, stop_all=args.action == "stop" and args.all)
        if args.action == "destroy":
            return destroy.run(args.directory, yes=args.yes, dry_run=args.dry_run)
        if args.action == "install":
            dest = source.install(args.bin_dir, args.upgrade)
            print(f"已安装到 {dest}")
            if str(dest.parent) not in os.get_exec_path():
                print("请运行以下命令将安装目录加入 PATH。")
                print(f'export PATH={shlex.quote(str(dest.parent))}:"$PATH"')
            return 0
        with source.available() as available:
            if args.action == "plugin":
                return lifecycle.run(args, Path.cwd(), available)
            settings = database_options(args, parser)
            path = (args.directory or Path("my-admin")).expanduser()
            if not path.name or path.name == "..":
                raise ValueError("请指定一个新的项目目录。")
            parent = path.parent.resolve(strict=True)
            if args.all or args.minimal or args.modules is not None:
                if not args.directory:
                    parser.error("非交互模式需指定项目目录。")
                modules = frozenset(catalog.discover(available)) if args.all else frozenset()
                if args.modules is not None:
                    modules = parse_modules([key.strip() for key in args.modules.split(",")])
                dest = project.create(parent, path.name, modules, available, settings=settings)
            else:
                dest = wizard(parent, path.name, not args.no_open, available)
        print(f"项目已创建于 {dest}\n\n{instructions(dest)}")
        return 0
    except KeyboardInterrupt as err:
        print(f"\n已取消。{_message(err)}", file=sys.stderr)
        return 130
    except (ValueError, OSError, RuntimeError, subprocess.TimeoutExpired) as err:
        print(f"操作失败。{_message(err)}", file=sys.stderr)
        return 1
