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

from . import catalog, lifecycle, project, source


def _message(err: BaseException) -> str:
    return "\n".join([str(err), *getattr(err, "__notes__", ())])


def instructions(dest: Path) -> str:
    directory = dest.name if dest.parent == Path.cwd() else str(dest)
    return f"cd {shlex.quote(directory)}\ntools/pear-local start"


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
            if not 0 < size <= 4096:
                return self._reply(413, {})
            form = json.loads(self.rfile.read(size))
            if not isinstance(form, dict) or not isinstance(form.get("name"), str):
                raise ValueError("请输入项目名称。")
            project_dir = project.create(self.server.parent, form["name"], parse_modules(form.get("modules")), self.server.available)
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


def main() -> int:
    parser = argparse.ArgumentParser(prog=source.COMMAND, description="创建独立的 Pear Admin · Laravel for Rust 项目")
    parser.add_argument("--version", action="version", version=f"{source.COMMAND} {source.VERSION}")
    commands = parser.add_subparsers(dest="action", required=True)
    init = commands.add_parser("init", help="打开本机选配页面，或指定模块直接创建项目")
    init.add_argument("directory", nargs="?", type=Path, help="新项目目录，默认在当前路径下创建")
    options = init.add_mutually_exclusive_group()
    options.add_argument("--no-open", action="store_true", help="仅打印选择页地址")
    options.add_argument("--all", action="store_true", help="生成全部模块和插件")
    options.add_argument("--minimal", action="store_true", help="仅生成核心后台")
    options.add_argument("--modules", "--plugins", help="用逗号分隔插件 ID，通过 plugin list 查看可用插件")
    lifecycle.add_parser(commands)
    install = commands.add_parser("install", help="安装包含核心与插件源码的独立命令")
    install.add_argument("--bin-dir", type=Path, default=Path.home() / ".local/bin", help="安装目录")
    install.add_argument("--upgrade", action="store_true", help="备份并升级已安装的 Pear 脚手架")
    args = parser.parse_args()
    try:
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
                dest = project.create(parent, path.name, modules, available)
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
