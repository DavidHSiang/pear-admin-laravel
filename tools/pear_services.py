"""Stop only processes owned by one generated project, without running its code."""
from contextlib import contextmanager
import fcntl
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import time


@contextmanager
def project_lock(root):
    fd = os.open(root, os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW)
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise RuntimeError("项目正在启动、停止或执行其他管理命令，请稍后重试。") from None
        yield
    finally:
        os.close(fd)


def private_directory(root):
    private = root / "storage/pear-local"
    for path in (root / "storage", private):
        if path.is_symlink() or (path.exists() and not path.is_dir()):
            raise ValueError(f"无法确认项目数据目录 {path}。")
    if private.exists() and private.stat().st_uid != os.getuid():
        raise ValueError("项目运行目录不属于当前用户。")
    return private


def _running(pid):
    if type(pid) is not int or pid <= 1 or pid in (os.getpid(), os.getppid()) or pid > 2**31 - 1:
        raise ValueError("运行记录中的进程号无效。")
    try:
        os.kill(pid, 0)
        if sys.platform == "linux":
            # A container's PID 1 may not immediately reap orphaned services.
            return Path(f"/proc/{pid}/stat").read_bytes().rsplit(b") ", 1)[1][:1] != b"Z"
    except (ProcessLookupError, FileNotFoundError):
        return False
    return True


def process_field(pid, column):
    p = subprocess.run(["ps", "-ww", "-p", str(pid), "-o", column + "="],
                       text=True, capture_output=True, timeout=5)
    if p.returncode or not p.stdout.strip():
        raise RuntimeError(f"无法核对进程 {pid}，请检查后重试。")
    return p.stdout.strip()


def _check_directory(pid, expected):
    if sys.platform == "darwin":
        result = subprocess.run(["/usr/sbin/lsof", "-nP", "-a", "-p", str(pid), "-d", "cwd", "-Fn"],
                                text=True, capture_output=True, timeout=10)
        matches = result.returncode == 0 and any(
            row.startswith("n/") and expected.samefile(row[1:]) for row in result.stdout.splitlines())
    else:
        matches = Path(f"/proc/{pid}/cwd").resolve(strict=True) == expected
    if not matches:
        raise ValueError(f"无法确认进程 {pid} 的工作目录属于本项目，已中止。")


def managed_pid(root, name):
    path = private_directory(root) / (name + ".json")
    if path.is_symlink() or (path.exists() and not path.is_file()):
        raise ValueError(f"无效的进程记录 {path}。")
    if not path.exists():
        return None
    record = json.loads(path.read_bytes())
    if not isinstance(record, dict):
        raise ValueError(f"无法识别进程记录 {path}。")
    pid = record.get("pid")
    if not _running(pid):
        return None
    if (process_field(pid, "lstart") != record.get("started") or process_field(pid, "command") != record.get("command")
            or os.getsid(pid) != pid):
        raise ValueError(f"{name} 的进程身份不匹配，已中止。请检查 {path}。")
    _check_directory(pid, root)
    return pid


def helper_names(root):
    for marker in private_directory(root).glob("*.json"):
        if marker.stem in {"application", "instance", "settings"}:
            continue
        if marker.stem.startswith("plugin-"):
            yield marker.stem
        elif not marker.is_symlink() and marker.is_file():
            # v1 stored helper records under unprefixed names.
            try:
                record = json.loads(marker.read_bytes())
            except ValueError:
                continue
            if (isinstance(record, dict) and {"pid", "started", "command"} <= record.keys()
                    and f"{root}/tools/" in str(record["command"])):
                yield marker.stem


def stop_service(root, name):
    pid = managed_pid(root, name)
    if pid is None:
        return
    try:
        os.kill(pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    for _ in range(80):
        if not _running(pid):
            (private_directory(root) / (name + ".json")).unlink(missing_ok=True)
            return
        time.sleep(.1)
    raise RuntimeError(f"{name} 未能停止，请检查本机日志。")


def _database_pid(root):
    data = private_directory(root) / "pgdata"
    marker = data / "postmaster.pid"
    if data.is_symlink() or marker.is_symlink() or (data / "PG_VERSION").is_symlink():
        raise ValueError("不能通过符号链接停止数据库。")
    if not marker.exists():
        return None
    if not marker.is_file() or not (data / "PG_VERSION").is_file():
        raise ValueError(f"无法识别 PostgreSQL 数据目录 {data}。")
    lines = marker.read_text().splitlines()
    if (len(lines) < 2 or not lines[0].isdigit() or not Path(lines[1]).is_absolute()
            or not Path(lines[1]).is_dir() or not data.samefile(lines[1])):
        raise ValueError(f"数据库 PID 文件与项目目录不匹配，请检查 {marker}。")
    pid = int(lines[0])
    if not _running(pid):
        return None
    if Path(process_field(pid, "comm")).name != "postgres":
        raise ValueError(f"进程 {pid} 不是 PostgreSQL 服务端，已中止。")
    _check_directory(pid, data)
    return pid


def stop_all(root):
    # Verify all running services before changing anything, then recheck at signal time.
    names = ["application", *helper_names(root)]
    for name in names:
        managed_pid(root, name)
    _database_pid(root)
    for name in names:
        stop_service(root, name)
    pid = _database_pid(root)
    if pid is None:
        return
    # SIGINT requests PostgreSQL's fast shutdown, including rollback and checkpoint.
    marker = private_directory(root) / "pgdata/postmaster.pid"
    os.kill(pid, signal.SIGINT)
    for _ in range(600):
        if not _running(pid):
            if marker.exists():
                raise RuntimeError(f"数据库退出后仍有 {marker}，请先检查。")
            return
        time.sleep(.1)
    raise RuntimeError("项目数据库未能在 60 秒内停止，请检查 storage/pear-local/database.log。")
