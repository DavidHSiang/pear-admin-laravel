"""Remove a generated application after identifying it and stopping its private services."""
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tempfile
import tomllib

from . import lifecycle, project

if __package__ == "tools.scaffold":
    from .. import pear_services
else:
    import pear_services


def _target(path: Path):
    path = path.expanduser()
    if not path.name or path.name == ".." or path.is_symlink():
        raise ValueError("请指定生成的项目目录，不能使用根目录、当前目录或符号链接。")
    root = path.resolve(strict=True)
    if not root.is_dir() or root.is_mount() or root.stat().st_uid != os.getuid():
        raise ValueError("请指定当前用户拥有的项目目录，不能删除挂载点。")
    for protected in (Path.cwd(), Path.home(), Path(__file__)):
        # On a case-insensitive filesystem a directory can have multiple spellings.
        protected = protected.resolve()
        if any(item.is_dir() and root.samefile(item) for item in (protected, *protected.parents)):
            raise ValueError("不能删除当前目录、主目录、脚手架或其上级目录。请先切换到项目的父目录。")
    if any(os.path.lexists(root / name) for name in ("pear-admin-laravel", "tools/scaffold", "tools/reference")):
        raise ValueError("目标包含脚手架源码，拒绝删除。")
    return root


def _verify(root):
    required = ("pear-project.json", "Cargo.toml", "tools/pear-local", "plugins/mod.rs", "src/app.rs")
    for name in required:
        path = root / name
        if path.resolve() != path or not path.is_file():
            raise ValueError(f"无法确认是 Pear 生成的项目，请检查 {name}。")
    state = json.loads((root / "pear-project.json").read_bytes())
    if not isinstance(state, dict) or state.get("format") != 2 or not isinstance(state.get("files"), dict):
        raise ValueError("项目标记无效，拒绝删除。")
    digests = [state.get("dependencies_sha256"), state["files"].get("plugins/mod.rs"),
               state["files"].get("tests/pear_packages.rs")]
    if not all(isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value) for value in digests):
        raise ValueError("项目标记无效，拒绝删除。")
    cargo = tomllib.loads((root / "Cargo.toml").read_text())
    package = cargo.get("package")
    if not isinstance(package, dict) or not isinstance(package.get("name"), str):
        raise ValueError("无法确认 Cargo 项目名称。")
    project.validate(package["name"])
    private = pear_services.private_directory(root)
    if (private / "pgdata").is_symlink():
        raise ValueError("数据库目录不能是符号链接。")
    return package["name"]


def _check_mounts(root):
    if sys.platform == "linux":
        # Path.is_mount() cannot detect same-filesystem bind mounts.
        for line in Path("/proc/self/mountinfo").read_text(errors="surrogateescape").splitlines():
            path = Path(re.sub(r"\\([0-7]{3})", lambda m: chr(int(m[1], 8)), line.split()[4]))
            if path.is_relative_to(root):
                raise ValueError(f"项目内包含挂载点，请先卸载 {path}。")
        return

    def fail(error):
        raise error

    for folder, dirs, _ in os.walk(root, onerror=fail):
        for name in dirs:
            path = Path(folder) / name
            if not path.is_symlink() and path.is_mount():
                raise ValueError(f"项目内包含挂载点，请先卸载 {path}。")


def _remove(root, identity):
    # Move to a private sibling first. Only remove the exact directory that was confirmed.
    staging = Path(tempfile.mkdtemp(prefix=".pear-destroy-", dir=root.parent))
    target = staging / root.name
    try:
        root.rename(target)
        if not os.path.samestat(target.lstat(), identity):
            raise ValueError("确认后项目目录已经被替换。")
        shutil.rmtree(target)
    except BaseException as error:
        if os.path.lexists(target):
            if not os.path.lexists(root):
                target.rename(root)
            else:
                error.add_note(f"请检查保留的目录 {target}。")
        raise
    finally:
        if not os.path.lexists(target):
            staging.rmdir()


def run(path: Path, *, yes=False, dry_run=False):
    root = _target(path)
    identity = root.stat()
    name = _verify(root)
    print(f"项目 {name}\n目标目录 {root}")
    print("将停止此项目的应用、插件服务及专用 PostgreSQL，永久删除整个目录。")
    print("包括源码、未提交的修改、上传文件和本机数据库。外接数据库及目录外的备份不受影响。")
    if dry_run:
        print("仅预览，未停止服务或删除文件。")
        return 0
    if not yes:
        try:
            answer = input(f"请输入目录名 {root.name} 确认删除，按回车取消。\n> ")
        except EOFError:
            answer = ""
        if answer != root.name:
            print("已取消，项目及服务保持原状。")
            return 1
    if not shutil.rmtree.avoids_symlink_attacks:
        raise RuntimeError("当前 Python 环境不支持安全删除目录。")
    if not os.path.samestat(root.lstat(), identity) or _target(root) != root or _verify(root) != name:
        raise ValueError("确认后目标目录已改变，请重新核对。")
    with pear_services.project_lock(root), lifecycle._locked(root / "plugins"):
        _check_mounts(root)
        if not os.path.samestat(root.lstat(), identity):
            raise ValueError("检查期间项目目录已改变。")
        pear_services.stop_all(root)
        _remove(root, identity)
    print(f"已删除 {root}")
    return 0
