"""Shared database configuration for the installer and standalone applications."""

from dataclasses import asdict, dataclass, field
from ipaddress import ip_address
import json
import os
from pathlib import Path
import re
import socket
from urllib.parse import quote


def available_port(preferred, *, exclude=()):
    """Suggest a free loopback port without reserving it for the future application."""
    for port in range(preferred, min(preferred + 100, 65536)):
        if port in exclude:
            continue
        with socket.socket() as probe:
            try:
                probe.bind(("127.0.0.1", port))
            except OSError:
                continue
            return port
    raise ValueError(f"从 {preferred} 开始找不到可用端口。请指定其他本机端口。")


def _host(value):
    if not isinstance(value, str):
        raise ValueError("请填写 PostgreSQL 主机名或 IP 地址。")
    value = value.strip()
    if value.startswith("[") and value.endswith("]"):
        value = value[1:-1]
    try:
        if "%" not in value:
            return str(ip_address(value))
    except ValueError:
        pass
    if not 0 < len(value) <= 253 or not all(
        re.fullmatch(r"[a-zA-Z0-9_](?:[a-zA-Z0-9_-]{0,61}[a-zA-Z0-9_])?", label)
        for label in value.split(".")
    ):
        raise ValueError("请填写主机名或 IP 地址，端口请单独填写。")
    return value


def _port(value, label):
    if isinstance(value, str) and re.fullmatch(r"[0-9]{1,5}", value):
        value = int(value)
    if type(value) is not int or not 1 <= value <= 65535:
        raise ValueError(f"{label}必须是 1 到 65535 之间的整数。")
    return value


def _identifier(value, label):
    if not isinstance(value, str) or not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_-]{0,62}", value):
        raise ValueError(f"{label}须以字母或下划线开头，最多 63 位，可使用英文字母、数字、下划线和短横线。")
    return value


@dataclass(frozen=True)
class Settings:
    mode: str
    host: str
    db_port: int
    database: str
    username: str
    password: str = field(repr=False)
    http_port: int

    @classmethod
    def parse(cls, data):
        if not isinstance(data, dict) or data.keys() - cls.__annotations__.keys():
            raise ValueError("数据库配置格式无效。")
        mode = data.get("mode", "local")
        if mode not in ("local", "external"):
            raise ValueError("请选择本机独立数据库或已有 PostgreSQL。")
        host = _host(data.get("host", "127.0.0.1"))
        if mode == "local" and host != "127.0.0.1":
            raise ValueError("本机独立数据库仅支持 127.0.0.1，连接其他主机请选择已有 PostgreSQL。")
        db_port = _port(data.get("db_port", 15433 if mode == "local" else 5432), "数据库端口")
        http_port = _port(data.get("http_port", 18082), "网页端口")
        if host in ("127.0.0.1", "localhost", "::1") and db_port == http_port:
            raise ValueError("本机数据库和网页不能使用同一个端口。")
        database = _identifier(data.get("database", "pear_app"), "数据库名")
        username = _identifier(data.get("username", "pear_local"), "数据库用户名")
        if database.lower() in {"postgres", "template0", "template1"} or database.lower().startswith("pear_test_"):
            raise ValueError("请使用专用业务库，系统库和 pear_test_ 测试库不能用作业务库。")
        if username.lower().startswith("pg_"):
            raise ValueError("数据库用户名不能以 pg_ 开头。")
        password = data.get("password", "")
        if (not isinstance(password, str) or any(c in password for c in "\r\n\0")
                or len(password.encode("utf-8")) > 512):
            raise ValueError("请填写单行数据库密码，最多 512 字节。")
        if mode == "external" and not password:
            raise ValueError("连接已有 PostgreSQL 时请输入数据库密码。")
        return cls(mode, host, db_port, database, username, password, http_port)

    def save(self, root: Path):
        directory = root / "storage/pear-local"
        directory.mkdir(mode=0o700, parents=True)
        path = directory / "settings.json"
        with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w", encoding="utf-8") as f:
            json.dump(asdict(self), f, ensure_ascii=False, indent=2)
            f.write("\n")

    @classmethod
    def load(cls, directory: Path):
        path = directory / "settings.json"
        if path.is_symlink():
            raise ValueError("settings.json 不允许使用符号链接。")
        if path.exists():
            if not path.is_file() or path.stat().st_mode & 0o077:
                raise ValueError(f"请将数据库配置文件权限设为仅本人可读写。执行 chmod 600 {path}")
            data = json.loads(path.read_bytes())
            if not isinstance(data, dict):
                raise ValueError("settings.json 须为 JSON 对象。")
        else:
            data = {}
        for key, variable in (("db_port", "PEAR_PG_PORT"), ("http_port", "PEAR_PORT")):
            if variable in os.environ:
                data[key] = os.environ[variable]
        return cls.parse(data)

    def url(self, password):
        host = f"[{self.host}]" if ":" in self.host else self.host
        return f"postgres://{self.username}:{quote(password, safe='')}@{host}:{self.db_port}/{self.database}"
