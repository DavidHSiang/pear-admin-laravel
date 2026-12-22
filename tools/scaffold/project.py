"""Build a standalone project, or synchronize one without touching application edits."""

import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from . import catalog, registration

if __package__ == "tools.scaffold":
    from .. import pear_settings
else:
    import pear_settings


def require_root(root: Path) -> None:
    marker = root / "pear-project.json"
    if marker.is_symlink() or not marker.is_file():
        raise ValueError("请在含 pear-project.json 的 Pear Admin v2 项目根目录中运行。")
    metadata = json.loads(marker.read_text(encoding="utf-8"))
    if (not isinstance(metadata, dict) or metadata.get("format") != 2
            or not isinstance(metadata.get("files", {}), dict)):
        raise ValueError("项目格式不兼容，请使用对应版本的脚手架。")


def validate(name: str) -> None:
    if not re.fullmatch(r"[a-z][a-z0-9_-]{0,63}", name):
        raise ValueError("项目名须以小写字母开头，最多 64 位，可用小写字母、数字、短横线和下划线。")
    if name in {"deps", "examples", "build", "incremental", "test", "proc-macro"}:
        raise ValueError("项目名与 Cargo 保留名称冲突。")


def _target(root, key):
    if not isinstance(key, str) or Path(key).as_posix() != key:
        raise ValueError("无效的插件文件名。")
    path = root / key
    if (Path(key).is_absolute()
            or path.resolve() != path or ".." in Path(key).parts or path.is_symlink()
            or not (key.startswith(("resources/views/", "public/static/", "database/migrations/"))
                    or key in {"plugins/mod.rs", "tests/pear_packages.rs", "Cargo.lock", "Cargo.toml", "pear-project.json"})):
        raise ValueError(f"禁止写入不受管理的路径 {key}")
    if path.exists() and not path.is_file():
        raise ValueError(f"目标不是普通文件 {key}")
    for folder in path.parents:
        if folder == root:
            break
        if folder.is_symlink() or folder.exists() and not folder.is_dir():
            raise ValueError(f"插件目录被占用 {folder}")
    return path


def _digest(content):
    return hashlib.sha256(content).hexdigest()


def _lock(root):
    command = ["cargo", "update", "--workspace", "--quiet"]
    result = subprocess.run([*command, "--offline"], cwd=root, capture_output=True, text=True, timeout=60)
    if result.returncode and "offline" in result.stderr:
        result = subprocess.run(command, cwd=root, capture_output=True, text=True, timeout=120)
    if result.returncode:
        raise RuntimeError("Cargo 无法生成锁文件。请检查工具链和依赖缓存。\n" + result.stderr[:500])


def _put(path, value):
    if value is None:
        path.unlink(missing_ok=True)
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        temporary = Path(f.name)
        try:
            f.write(value)
            f.flush()
            temporary.chmod(path.stat().st_mode & 0o777 if path.exists() else 0o644)
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)


def sync(root: Path, *, resolve=True) -> None:
    """Only replace files that still match their last published copy."""
    root = root.resolve()
    plugins = catalog.discover(root / "plugins")
    catalog.enabled(root / "plugins", plugins)
    marker = _target(root, "pear-project.json")
    state = json.loads(marker.read_text())
    previous = state.get("files", {})
    outputs = registration.render(plugins)
    targets = {}
    for key in sorted(previous.keys() | outputs.keys()):
        if key in {"Cargo.lock", "Cargo.toml", "pear-project.json"}:
            raise ValueError(f"无效的插件资源路径 {key}")
        path = _target(root, key)
        desired = outputs.get(key)
        if path.exists():
            existing = path.read_bytes()
            if existing == desired and key in previous:
                continue
            if _digest(existing) != previous.get(key):
                raise ValueError(f"保留已有文件 {key}。请将修改移至对应插件，恢复原发布副本再同步。")
        targets[path] = desired
    state["files"] = {k: _digest(v) for k, v in sorted(outputs.items())}
    manifest = _target(root, "Cargo.toml")
    current = manifest.read_text()
    dependencies = registration.managed_dependencies(current)
    if _digest(json.dumps(dependencies, sort_keys=True).encode()) != state.get("dependencies_sha256", _digest(b"{}")):
        raise ValueError("Cargo.toml 的插件依赖区已修改。请将自定义依赖移到标记区之外，恢复原依赖后重试。")
    updated = registration.manifest(current, plugins)
    state["dependencies_sha256"] = _digest(json.dumps(registration.managed_dependencies(updated), sort_keys=True).encode())
    targets[manifest] = updated.encode()
    targets[marker] = (json.dumps(state, indent=4, ensure_ascii=False) + "\n").encode()
    lock = _target(root, "Cargo.lock")
    saved = {}
    try:
        for path, desired in targets.items():
            old = path.read_bytes() if path.exists() else None
            if old != desired:
                _put(path, desired)
                saved[path] = old
        if resolve:
            saved[lock] = lock.read_bytes() if lock.exists() else None
            _lock(root)
    except BaseException as error:
        for path, before in reversed(saved.items()):
            try:
                _put(path, before)
            except OSError as restore_error:
                error.add_note(f"恢复 {path} 失败 {restore_error}")
        raise
    finally:
        for file in targets:
            if not file.exists():
                for folder in file.parents:
                    if folder == root or folder == root / "resources/views" or folder == root / "public/static":
                        break
                    try:
                        folder.rmdir()
                    except OSError:
                        break


def create(parent: Path, name: str, modules: frozenset[str], available: Path, *, settings=None) -> Path:
    from . import source

    validate(name)
    configuration = pear_settings.Settings.parse(settings) if settings is not None else None
    parent = parent.resolve(strict=True)
    dest = parent / name
    if dest.exists() or dest.is_symlink():
        raise FileExistsError(f"{name} 已存在，请换一个项目名。")
    packages = catalog.discover(available)
    catalog.validate(packages, modules)
    active = sorted(catalog.defaults({key: packages[key] for key in modules}))
    with tempfile.TemporaryDirectory(prefix=".pear-init-", dir=parent) as tmp:
        root = Path(tmp) / name
        root.mkdir()
        source.unpack(root)
        (root / "plugins").mkdir()
        for key in sorted(modules):
            shutil.copytree(packages[key].path, root / "plugins" / key,
                            ignore=lambda _, names: [n for n in names if catalog.excluded(Path(n))])
        (root / "plugins/enabled.json").write_text(json.dumps(active) + "\n")
        (root / "pear-project.json").write_text('{"format":2}\n')
        for file in ("Cargo.toml", "package-lock.json"):
            path = root / file
            path.write_text(path.read_text().replace('"pear-admin-laravel"', json.dumps(name), 1))
        sync(root)
        if configuration is not None:
            configuration.save(root)
        readme = root / "README.md"
        readme.write_text(readme.read_text().replace("__PROJECT__", name))
        dest.mkdir()
        try:
            root.replace(dest)
        except OSError:
            dest.rmdir()
            raise
    return dest
