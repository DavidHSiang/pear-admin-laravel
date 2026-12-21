"""Read installed and distributable plugin packages using the same contract."""

from dataclasses import dataclass
import json
from pathlib import Path
import re
import tomllib


@dataclass(frozen=True)
class Plugin:
    id: str
    name: str
    description: str
    version: str
    category: str
    default_enabled: bool
    required: tuple[str, ...]
    optional: tuple[str, ...]
    cargo: dict
    path: Path


def check_id(value: str) -> str:
    if not isinstance(value, str) or not re.fullmatch(r"[A-Za-z][A-Za-z0-9_-]{0,63}", value):
        raise ValueError("插件 ID 须以字母开头，最多 64 位，可用英文字母、数字、短横线和下划线。")
    return value


def _table(data, key):
    value = data.get(key, {})
    if not isinstance(value, dict):
        raise ValueError(f"{key} 须为 TOML 表。")
    return value


def _dependencies(data, key):
    names = data.get(key, [])
    if not isinstance(names, list):
        raise ValueError(f"dependencies.{key} 须为插件 ID 数组。")
    return tuple(check_id(name) for name in names)


def _cargo(data):
    crates = _table(_table(data, "cargo"), "dependencies")
    for name, spec in crates.items():
        check_id(name)
        if isinstance(spec, str):
            spec = {"version": spec}
        if not isinstance(spec, dict) or not isinstance(spec.get("version"), str) or not spec["version"].strip():
            raise ValueError(f"Cargo 依赖 {name} 缺少版本号。")
        if spec.keys() - {"version", "features", "default-features", "package"}:
            raise ValueError(f"Cargo 依赖 {name} 中有不支持的字段。")
        features = spec.get("features", [])
        if not isinstance(features, list) or not all(isinstance(item, str) for item in features):
            raise ValueError(f"Cargo 依赖 {name} 的 features 须为字符串数组。")
        if not isinstance(spec.get("default-features", True), bool):
            raise ValueError(f"Cargo 依赖 {name} 的 default-features 须为布尔值。")
        if "package" in spec:
            check_id(spec["package"])
    return crates


def read(path: Path) -> Plugin:
    """Load exactly one plugin, before checking its dependencies against a project."""
    if path.is_symlink() or not path.is_dir():
        raise ValueError(f"插件路径须为真实目录 {path}")
    manifest = path / "plugin.toml"
    if manifest.is_symlink() or not manifest.is_file():
        raise ValueError(f"插件缺少有效的清单文件 {manifest}")
    for item in path.rglob("*"):
        if item.is_symlink() or not (item.is_dir() or item.is_file()):
            raise ValueError(f"插件中不能包含符号链接或特殊文件 {item}")
    with manifest.open("rb") as stream:
        data = tomllib.load(stream)
    info = _table(data, "plugin")
    plugin_id = check_id(info.get("id"))
    if path.name != plugin_id:
        raise ValueError(f"插件 {plugin_id} 需要同名目录，当前为 {path.name}。")
    for key in ("name", "version"):
        value = info.get(key)
        if not isinstance(value, str) or not value.strip() or not value.isprintable():
            raise ValueError(f"插件 {plugin_id} 的 {key} 须为非空单行字符串。")
    category = info.get("category", "business")
    if category not in ("business", "extension", "example"):
        raise ValueError(f"插件 {plugin_id} 的 category 无效。")
    default = info.get("default_enabled", False)
    description = info.get("description", "")
    if not isinstance(default, bool) or not isinstance(description, str):
        raise ValueError(f"插件 {plugin_id} 需要布尔值 default_enabled 和字符串 description。")
    deps = _table(data, "dependencies")
    if deps.keys() - {"required", "optional"}:
        raise ValueError(f"插件 {plugin_id} 的 dependencies 仅支持 required 和 optional。")
    required, optional = _dependencies(deps, "required"), _dependencies(deps, "optional")
    if len(set(required + optional)) != len(required + optional):
        raise ValueError(f"插件 {plugin_id} 重复声明了依赖。")
    return Plugin(plugin_id, info["name"], description, info["version"], category,
                  default, required, optional, _cargo(data), path)


def order(plugins: dict[str, Plugin]) -> list[str]:
    """Keep registration deterministic, with present optional providers first."""
    pending = {}
    modules = {}
    for name, plugin in plugins.items():
        # Menu migrations normalize both case and hyphens.
        module = name.lower().replace("-", "_")
        if module in modules:
            raise ValueError(f"插件 ID 冲突 {modules[module]} 与 {name}。")
        modules[module] = name
        missing = set(plugin.required) - plugins.keys()
        if missing:
            raise ValueError(f"插件 {name} 依赖 {', '.join(sorted(missing))}，请先安装或启用所需插件。")
        pending[name] = set(plugin.required) | (set(plugin.optional) & plugins.keys())
    result = []
    while pending:
        ready = sorted(name for name, deps in pending.items() if not deps)
        if not ready:
            raise ValueError("插件依赖存在循环，无法加载 " + ", ".join(sorted(pending)))
        for name in ready:
            del pending[name]
        for deps in pending.values():
            deps.difference_update(ready)
        result.extend(ready)
    return result


def validate(plugins: dict[str, Plugin], selected: set | frozenset) -> None:
    unknown = selected - plugins.keys()
    if unknown:
        raise ValueError("未找到插件 " + ", ".join(sorted(unknown)))
    order({name: plugins[name] for name in selected})


def defaults(plugins: dict[str, Plugin]) -> frozenset[str]:
    """Activate defaults only when all required providers are themselves active."""
    active = set()
    for name in order(plugins):
        plugin = plugins[name]
        if plugin.default_enabled and active.issuperset(plugin.required):
            active.add(name)
    return frozenset(active)


def scan(folder: Path) -> dict[str, Plugin]:
    """Read manifests before checking a proposed change to the dependency graph."""
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError(f"找不到有效的插件目录 {folder}")
    plugins = {}
    for path in sorted(folder.iterdir()):
        if path.is_symlink():
            raise ValueError(f"插件目录中不能包含符号链接 {path}")
        if path.is_dir():
            plugin = read(path)
            plugins[plugin.id] = plugin
    return plugins


def discover(folder: Path) -> dict[str, Plugin]:
    plugins = scan(folder)
    order(plugins)
    return plugins


def configured(folder: Path) -> frozenset[str] | None:
    """Parse explicit selections without assuming old dependencies are still valid."""
    path = folder / "enabled.json"
    if path.is_symlink() or (path.exists() and not path.is_file()):
        raise ValueError("enabled.json 须为普通文件。")
    if path.exists():
        names = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(names, list) or not all(isinstance(name, str) for name in names):
            raise ValueError("enabled.json 须为插件 ID 数组。")
        if len(set(names)) != len(names):
            raise ValueError("enabled.json 含有重复的插件 ID。")
        return frozenset(check_id(name) for name in names)
    return None


def enabled(folder: Path, plugins: dict[str, Plugin]) -> frozenset[str]:
    result = configured(folder)
    if result is None:
        return defaults(plugins)
    validate(plugins, result)
    return result


def excluded(relative: Path) -> bool:
    private = {".git", ".gsd", ".planning", ".env", ".DS_Store", "__pycache__", "target", "node_modules", ".codex", ".claude"}
    return any(part in private or (part.startswith(".env.") and part != ".env.example") for part in relative.parts)
