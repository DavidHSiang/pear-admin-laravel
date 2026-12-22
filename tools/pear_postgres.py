"""Locate the PostgreSQL server tools for a project-local cluster."""

import os
from pathlib import Path
import re
import subprocess


TOOLS = ("postgres", "initdb", "pg_ctl", "psql", "createdb")
SYSTEM_LOCATIONS = (
    "/opt/homebrew/opt/postgresql*/bin",
    "/usr/local/opt/postgresql*/bin",
    "/Applications/Postgres.app/Contents/Versions/*/bin",
    "/Library/PostgreSQL/*/bin",
    "/usr/lib/postgresql/*/bin",
    "/usr/pgsql-*/bin",
    "/usr/local/pgsql/bin",
)


def _newest_first(paths):
    return sorted(paths, key=lambda path: tuple(map(int, re.findall(r"\d+", path.parent.name))), reverse=True)


def _locations(root):
    yield from _newest_first((root / "target/reference-tools").glob("postgresql-*/bin"))
    for entry in os.get_exec_path():
        if entry:
            yield Path(entry)
    for pattern in SYSTEM_LOCATIONS:
        yield from _newest_first(Path("/").glob(pattern.lstrip("/")))


def _major(directory):
    try:
        version = subprocess.check_output(
            [directory / "postgres", "--version"], stderr=subprocess.DEVNULL, text=True, timeout=5
        )
    except (OSError, subprocess.SubprocessError, UnicodeError):
        return None
    match = re.search(r"PostgreSQL\) (\d+)(?:\.(\d+))?", version)
    if not match:
        return None
    major, minor = match.groups()
    return major if int(major) >= 10 else f"{major}.{minor}"


def discover(root: Path, data: Path) -> Path:
    """Return one complete installation compatible with the cluster, without modifying it."""
    marker = data / "PG_VERSION"
    expected = marker.read_text().strip() if marker.is_file() else None
    if expected is not None and not re.fullmatch(r"\d+(?:\.\d+)?", expected):
        raise ValueError(f"无法识别已有数据库版本，请检查 {marker}。")
    override = os.environ.get("PEAR_PG_BIN")
    candidates = [Path(override).expanduser()] if override else _locations(root)
    seen, versions = set(), set()
    for candidate in candidates:
        # Homebrew links individual commands. Use the server's own sibling tools, not libpq's.
        try:
            directory = (candidate / "postgres").resolve(strict=True).parent
        except (OSError, RuntimeError):
            directory = candidate
        if directory in seen:
            continue
        seen.add(directory)
        missing = [name for name in TOOLS
                   if not (directory / name).is_file() or not os.access(directory / name, os.X_OK)]
        if missing:
            if override:
                raise ValueError(f"PEAR_PG_BIN={override} 缺少可执行的 {', '.join(missing)}。"
                                 "请指定完整 PostgreSQL 服务端的 bin 目录，或取消该变量以自动查找。")
            continue
        major = _major(directory)
        if major and (expected is None or expected == major):
            return directory
        if major:
            versions.add(major)
    source = f"PEAR_PG_BIN={override} 中" if override else ""
    target = f" {expected}" if expected else ""
    others = f"检测到的其他主版本为 {', '.join(sorted(versions))}。" if versions else ""
    raise ValueError(f"{source}找不到可用的 PostgreSQL{target} 服务端。{others}"
                     "请安装完整服务端（仅有 libpq 不够），或设置 PEAR_PG_BIN 指向其 bin 目录。")
