"""Package a clean core plus a separate library of source plugins."""
from contextlib import contextmanager
from importlib.resources import files
import io
import os
from pathlib import Path
import shutil
import tempfile
import zipfile

from . import catalog, registration

PACKAGE = Path(__file__).resolve().parent
ROOT = PACKAGE.parents[1]
COMMAND = "pear-admin-laravel"
ARCHIVE = getattr(__loader__, "archive", None)
VERSION = "2.0.4"


def _core() -> bytes:
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as out:
        for key in (PACKAGE / "core-files.txt").read_text().splitlines():
            path = ROOT / key
            if path.resolve() != path or not path.is_relative_to(ROOT) or not path.is_file():
                raise ValueError(f"核心模板文件无效 {key}")
            if key == "Cargo.toml":
                out.writestr(key, registration.manifest(path.read_text(), {}))
            else:
                out.write(path, key)
        out.write(PACKAGE / "README.template.md", "README.md")
    return data.getvalue()


def unpack(root: Path) -> None:
    data = files(__package__).joinpath("core.zip").read_bytes() if ARCHIVE else _core()
    with zipfile.ZipFile(io.BytesIO(data)) as release:
        release.extractall(root)
    (root / "tools/pear-local").chmod(0o755)


@contextmanager
def available():
    if not ARCHIVE:
        yield ROOT / "plugins"
        return
    with tempfile.TemporaryDirectory(prefix="pear-library-") as folder:
        with zipfile.ZipFile(ARCHIVE) as archive:
            for name in archive.namelist():
                if name.startswith("plugins/"):
                    archive.extract(name, folder)
        path = Path(folder) / "plugins"
        path.mkdir(exist_ok=True)
        yield path


def _bundle(output: Path) -> None:
    if ARCHIVE:
        shutil.copyfile(ARCHIVE, output)
        return
    output.write_bytes(b"#!/usr/bin/env python3\n")
    with zipfile.ZipFile(output, "a", compression=zipfile.ZIP_DEFLATED) as bundle:
        entry = (ROOT / COMMAND).read_text().split('sys.path.insert(')[0]
        bundle.writestr("__main__.py", entry + "from scaffold.cli import main\nraise SystemExit(main())\n")
        for module in ("pear_settings.py", "pear_services.py"):
            bundle.write(ROOT / "tools" / module, module)
        for name in ("__init__.py", "cli.py", "project.py", "source.py", "catalog.py",
                     "registration.py", "lifecycle.py", "destroy.py", "wizard.html"):
            bundle.write(PACKAGE / name, "scaffold/" + name)
        bundle.writestr("scaffold/core.zip", _core())
        for plugin in catalog.discover(ROOT / "plugins").values():
            for path in sorted(plugin.path.rglob("*")):
                if path.is_file() and not catalog.excluded(path.relative_to(plugin.path)):
                    bundle.write(path, path.relative_to(ROOT))


def install(directory: Path, upgrade=False) -> Path:
    dest = directory.expanduser().resolve() / COMMAND
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.is_symlink() or dest.exists() and not upgrade:
        raise FileExistsError(f"{dest} 已存在，请指定其他目录或使用 --upgrade。")
    with tempfile.TemporaryDirectory(dir=dest.parent) as temp:
        output = Path(temp) / COMMAND
        _bundle(output)
        output.chmod(0o755)
        if dest.exists():
            if not zipfile.is_zipfile(dest):
                raise ValueError("已有文件并非 Pear Admin 脚手架，请选择其他目录。")
            with zipfile.ZipFile(dest) as previous:
                if not {"scaffold/cli.py","scaffold/wizard.html"} <= set(previous.namelist()):
                    raise ValueError("拒绝覆盖其他应用。")
            backup = Path(tempfile.mkdtemp(prefix=".pear-backup-", dir=dest.parent)) / COMMAND
            os.link(dest, backup)
            output.replace(dest)
            print(f"旧命令备份于 {backup}")
        else:
            os.link(output, dest)
    return dest
