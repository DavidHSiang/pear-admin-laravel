"""Build and verify a source inventory against one pinned reference batch."""
import argparse
import ast
import io
import json
import os
import posixpath
import re
import runpy
import secrets
import shutil
import subprocess
import sys
import tarfile
import tempfile
from collections import Counter, defaultdict
from pathlib import Path
from types import SimpleNamespace
from urllib.parse import quote, urlsplit

import flask_fixture as fixture
import verify
import registration


TOOLS = Path(__file__).resolve().parent
DOCS = TOOLS.parents[1] / "docs/reference"
COMMIT = fixture.COMMIT
BLOB = fixture.SOURCE.removesuffix(".git") + "/blob/" + COMMIT + "/"
CORE = "applications/view/system/"
GROUP_COUNTS = dict(index=1, passport=4, rights=4, user=15, role=12, power=11,
                    dept=11, dict=19, log=3, monitor=3, file=6, mail=6)
REGISTER = CORE + "__init__.py"
PEAR = "static/system/component/pear/"
JSON_FILE = DOCS / "inventory.json"


def batch_context(batch):
    baseline = runpy.run_path(str(TOOLS / "baseline"))
    fixture.check(baseline["BATCH"].fullmatch(batch), "Invalid batch")
    archive, runs = baseline["storage"](create=False)
    ctx = SimpleNamespace(batch=batch, run_dir=runs / batch, archive_dir=archive / batch)
    for path, kind in ((ctx.run_dir, "runtime"), (ctx.archive_dir, "evidence")):
        baseline["owned_directory"](path, baseline["batch_marker"](batch, kind))
    return ctx


def source_url(path, line=None):
    return BLOB + quote(path) + ("#L" + str(line) if line else "")


def git(repo, *args):
    return subprocess.check_output(["git", "--no-replace-objects", "-C", repo, *args])


def tree(repo):
    fixture.verify_source(repo)
    blobs = {}
    for entry in git(repo, "ls-tree", "-rz", COMMIT).split(b"\0"):
        if entry:
            header, path = entry.split(b"\t", 1)
            if header.split()[1] == b"blob":
                blobs[path.decode()] = header.split()[2].decode()
    texts = {}
    with tarfile.open(fileobj=io.BytesIO(git(repo, "archive", COMMIT))) as archive:
        for member in archive:
            path = member.name
            if (path in blobs and path.startswith(("applications/", "plugins/", "templates/", "static/"))
                    and Path(path).suffix.lower() in {".py", ".html", ".css", ".js", ".json"}):
                texts[path] = archive.extractfile(member).read().decode("utf-8", errors="replace")
    return blobs, texts


def stable_rows(rows):
    return sorted(rows, key=lambda r: (r["rule"], r["endpoint"]))


def default_registration(ctx, create):
    lane = ctx.archive_dir / "inventory"
    fixture.check(lane.resolve() == lane, "Unexpected inventory directory")
    dest = lane / "default-routes.json"
    if not dest.exists() and create:
        lane.mkdir(mode=0o700, exist_ok=True)
        active = fixture.generation(ctx)
        with tempfile.TemporaryDirectory(prefix="static-routes-", dir=ctx.run_dir) as tmp:
            parent = Path(tmp)
            src = parent / "source"
            src.mkdir()
            subprocess.run(["tar", "-xf", "-", "-C", src], input=git(ctx.run_dir / "upstream.git",
                           "archive", COMMIT), check=True)
            shutil.copyfile(TOOLS / "baseline_entry.py", src / "baseline_entry.py")
            fixture.write_json(parent / "settings.json", {"secret": secrets.token_hex(32), "smtp_port": 1})
            code = ("import json; from baseline_entry import app; print(json.dumps(["
                    "dict(rule=r.rule, endpoint=r.endpoint, methods=sorted(r.methods)) "
                    "for r in app.url_map.iter_rules()]))")
            proc = subprocess.run([active / "venv/bin/python", "-c", code], cwd=src, capture_output=True,
                                  text=True, check=True, timeout=90)
            rows = stable_rows(json.loads(proc.stdout.splitlines()[-1]))
        fixture.write_json(dest, {"batch_id": ctx.batch, "source_commit": COMMIT, "routes": rows})
    fixture.check(dest.resolve(strict=True) == dest, "Missing or linked default route snapshot")
    observed = json.loads(dest.read_bytes())
    fixture.check(observed["source_commit"] == COMMIT and observed["batch_id"] == ctx.batch,
                  "Default route snapshot belongs to another batch")
    return observed["routes"]


def call_name(node):
    if isinstance(node, ast.Name):
        return node.id
    if isinstance(node, ast.Attribute):
        return call_name(node.value) + "." + node.attr
    return ""


def literal_keyword(call, key, default):
    return next((ast.literal_eval(kw.value) for kw in call.keywords if kw.arg == key), default)


def blueprint(module):
    for stmt in module.body:
        if isinstance(stmt, ast.Assign) and isinstance(stmt.value, ast.Call) and call_name(stmt.value.func) == "Blueprint":
            call = stmt.value
            return stmt.targets[0].id, ast.literal_eval(call.args[0]), literal_keyword(call, "url_prefix", "")
    raise ValueError("Missing blueprint assignment")


def registered_parents(text):
    module = ast.parse(text)
    parent_var, parent_name, prefix = blueprint(module)
    aliases = {alias.asname: node.module.split(".")[-1] for node in module.body
               if isinstance(node, ast.ImportFrom) for alias in node.names if alias.name == "bp"}
    groups = {}
    for node in ast.walk(module):
        if isinstance(node, ast.Call) and call_name(node.func).endswith(".register_blueprint"):
            alias = call_name(node.args[0])
            if alias in aliases:
                owner = call_name(node.func.value)
                fixture.check(owner in ("app", parent_var), "Unknown nested blueprint")
                groups[aliases[alias]] = (parent_name + ".", prefix) if owner == parent_var else ("", "")
    fixture.check(set(groups) == set(GROUP_COUNTS), "Nested blueprint group mismatch")
    return groups


def declarations(path, text, parent, paths):
    module = ast.parse(text)
    bp, name, prefix = blueprint(module)
    group = Path(path).stem
    plugin = path.split("/")[1] if path.startswith("plugins/") else None
    prefix = (parent[1].rstrip("/") + "/" + prefix.strip("/")).rstrip("/")
    rows = []
    for fn in (n for n in module.body if isinstance(n, ast.FunctionDef)):
        for dec in fn.decorator_list:
            if not isinstance(dec, ast.Call):
                continue
            method = call_name(dec.func).removeprefix(bp + ".")
            if method not in {"get", "post", "put", "delete", "route"}:
                continue
            methods = literal_keyword(dec, "methods", ["GET"]) if method == "route" else [method.upper()]
            rule = prefix + "/" + ast.literal_eval(dec.args[0]).lstrip("/")
            endpoint = parent[0] + name + "." + literal_keyword(dec, "endpoint", fn.name)
            templates = []
            for call in ast.walk(fn):
                if isinstance(call, ast.Call) and call_name(call.func) == "render_template":
                    key = ast.literal_eval(call.args[0])
                    path_prefix = f"plugins/{plugin}/templates/" if plugin else "templates/"
                    fixture.check(path_prefix + key in paths, "Missing template for " + endpoint)
                    templates.append(path_prefix + key)
            rows.append(dict(id=f"{path}:{dec.lineno}", group=group, plugin=plugin,
                             source=source_url(path, dec.lineno), rule=rule, endpoint=endpoint,
                             methods=sorted(methods), parameters=re.findall(r"<([^>]+)>", rule),
                             decorators=[ast.unparse(d) for d in fn.decorator_list if d is not dec],
                             templates=sorted(set(templates)), observations=[]))
    return rows


def tracer(ctx):
    verify.verify_part(ctx.archive_dir.parent, ctx.batch, "tracer")
    lane = ctx.archive_dir / "tracer"
    cases = json.loads((lane / "manifest.json").read_bytes())["cases"]
    case = next(c for c in cases if c["case_id"] == "guest-desktop")
    observations = defaultdict(list)
    for i, row in enumerate(json.loads((ctx.archive_dir / case["http"]["path"]).read_bytes())):
        if row["service"] == "flask":
            observations[row["path"]].append(dict(case_id=case["case_id"], row=i,
                        method=row["method"], status=row["status"], redirect_to=row.get("redirect_to")))
    fixture.check(any(r["method"] == "GET" and r["status"] == 302 and
                      r["redirect_to"] == "/system/passport/login" for r in observations["/"]),
                  "Missing observed guest root redirect")
    return observations, {key: case[key] for key in ("case_id", "screenshot", "http", "observed_at")}


def match_routes(rows, registered, observations):
    registry = {(r["rule"], r["endpoint"]): sorted(r["methods"]) for r in registered}
    fixture.check(len(registry) == len(registered), "Duplicate runtime route identity")
    for row in rows:
        actual = registry[(row["rule"], row["endpoint"])]
        expected = set(row["methods"]) | {"OPTIONS"}
        if "GET" in expected:
            expected.add("HEAD")
        fixture.check(sorted(expected) == actual, "Declared and registered methods differ: " + row["id"])
        row["default_registration"] = actual
        row["observations"] = [r for r in observations.get(row["rule"], []) if r["method"] in row["methods"]]


def resource_kind(path):
    if path.startswith("templates/"):
        return "template"
    if path.startswith("plugins/") and "/templates/" in path:
        return "plugin-template"
    if path.startswith("static/"):
        return "static"
    return None


STATIC_FILENAME = re.compile(r"url_for\(\s*['\"]static['\"]\s*,\s*filename\s*=\s*['\"]([^'\"]+)['\"]")
INCLUDE = re.compile(r"{%[-\s]*(?:include|extends|import|from)\s+['\"]([^'\"]+)['\"]")
LINK = re.compile(r"""(?:\b(?:src|href|background)\s*=\s*|@import\s+|url\(\s*)["']?([^'"\s()<>}{]+)""", re.I)
EXTERNAL = re.compile(r"""["'](https?://[^\s"'<>]+)["']""", re.I)
MODULES = re.compile(r"layui\s*\.\s*use\s*\(\s*(\[[^\]]{1,500}\]|['\"][\w-]+['\"])")


def resources(blobs, texts, observations, routes):
    entries = {p: dict(path=p, kind=resource_kind(p), type=Path(p).suffix[1:].lower(),
                       blob=b, source=source_url(p), plugin=p.split("/")[1] if p.startswith("plugins/") else None,
                       referenced_by=[], observations=observations.get("/" + p, []))
               for p, b in blobs.items() if resource_kind(p)}
    links = set()
    external = set()
    def edge(src, dest, kind):
        if dest in entries:
            links.add((src, dest, kind))
    for route in routes:
        for t in route["templates"]:
            edge(route["id"], t, "render_template")
    pear_map = dict(re.findall(r'\b(\w+):\s*"([\w/]+)"', texts[PEAR + "pear.js"]))
    for path, content in texts.items():
        suffix = Path(path).suffix.lower()
        if suffix not in {".html", ".js", ".css", ".py", ".json"}:
            continue
        for m in STATIC_FILENAME.finditer(content):
            edge(path, "static/" + m[1], "url_for")
        for m in INCLUDE.finditer(content):
            edge(path, "templates/" + m[1], "jinja")
        if suffix in {".html", ".css", ".js"}:
            for m in LINK.finditer(content):
                value = m[1].split("#")[0].split("?")[0]
                if value and not re.match(r"[a-z]+:|//", value, re.I):
                    dest = value.lstrip("/") if value.startswith("/") else posixpath.normpath(posixpath.join(posixpath.dirname(path), value))
                    edge(path, dest, "asset-link")
            if suffix == ".html" or (path.startswith(PEAR + "module/") and len(content) < 250000):
                for m in MODULES.finditer(content):
                    for mod in re.findall(r"['\"]([\w-]+)['\"]", m[1]):
                        edge(path, PEAR + "module/" + pear_map.get(mod, mod) + ".js", "layui.use")
        if not path.startswith("static/") or suffix == ".html":
            for m in EXTERNAL.finditer(content):
                url = urlsplit(m[1])
                if url.hostname and re.fullmatch(r"[\w.-]+", url.hostname):
                    external.add((path, url.scheme + "://" + url.hostname + url.path))
        if path.startswith(("applications/", "plugins/")):
            for raw in re.findall(r"""["'](/static/[\w./-]+)["']""", content):
                edge(path, raw.lstrip("/"), "literal")
            for raw in re.findall(r"""["']/templates/([\w./-]+\.html)["']""", content):
                edge(path, path.split("/__init__")[0] + "/templates/" + raw, "open")
    for src, dest, kind in sorted(links):
        entries[dest]["referenced_by"].append(dict(source=src, kind=kind))
    for entry in entries.values():
        if entry["observations"]:
            entry["status"] = "observed"
        elif entry["referenced_by"]:
            entry["status"] = "source-referenced"
        elif entry["path"] == "templates/system/login_old.html":
            entry["status"] = "historical-template"
            entry["basis"] = "固定树保留 login_old.html；passport.login 的 render_template 明确选择 system/login.html。"
        else:
            entry["status"] = "source-candidate"
    counts = Counter(r["kind"] for r in entries.values())
    fixture.check(counts == {"template": 36, "plugin-template": 5, "static": 971}, "Resource set counts differ")
    return list(entries.values()), [dict(source=s, url=u) for s, u in sorted(external)]


def static_inventory(ctx, create=False):
    repo = ctx.run_dir / "upstream.git"
    blobs, texts = tree(repo)
    parents = registered_parents(texts[REGISTER])
    observations, guest = tracer(ctx)
    core = []
    for group in GROUP_COUNTS:
        path = CORE + group + ".py"
        core.extend(declarations(path, texts[path], parents[group], blobs))
    fixture.check(Counter(r["group"] for r in core) == GROUP_COUNTS and len({r["id"] for r in core}) == 95,
                  "Core declaration groups differ")
    plugins = []
    for path in texts:
        if path.startswith("plugins/") and path.endswith(".py") and " = Blueprint(" in texts[path]:
            plugins.extend(declarations(path, texts[path], ("", ""), blobs))
    default = default_registration(ctx, create)
    match_routes(core, default, observations)
    by_rule = {r["rule"]: r for r in core if "GET" in r["methods"]}
    menus = []
    seed = json.loads(texts[fixture.SEED.as_posix()])
    for p in sorted(seed["powers"], key=lambda p: (int(p["sort"]), int(p["id"]))):
        if str(p["type"]) == "1" and p["url"]:
            menus.append(dict(id=p["id"], name=p["name"], rule=p["url"], route_id=by_rule[p["url"]]["id"],
                              sort=int(p["sort"]), parent_id=int(p["parent_id"]), source=source_url(fixture.SEED.as_posix())))
    fixture.check(len(menus) == 9, "Menu seed mismatch")
    assets, external = resources(blobs, texts, observations, core + plugins)
    known = {(r["rule"], r["endpoint"]) for r in core}
    framework = [r for r in default if (r["rule"], r["endpoint"]) not in known]
    return dict(batch_id=ctx.batch, source_commit=COMMIT, tracer=guest, routes=core,
                plugin_declarations=plugins, menus=menus, framework_routes=framework,
                resources=assets, external_links=external)


def compare(expected, actual):
    for key, value in expected.items():
        if actual.get(key) != value:
            if isinstance(value, list) and isinstance(actual.get(key), list):
                for i, (a, b) in enumerate(zip(value, actual[key])):
                    if a != b:
                        ident = a.get("id", a.get("path", i)) if isinstance(a, dict) else i
                        raise ValueError(f"{key} differs at {ident}")
            raise ValueError(f"{key} differs from the pinned tree or evidence")


def profile_index(record):
    return {
        "profiles": {name: {key: item.get(key) for key in (
            "status", "effective_plugins", "events", "exceptions", "http_error_handlers",
            "routes", "view_bindings", "app_cli", "menus", "commands"
        )} for name, item in record["profiles"].items()},
        "cli_roundtrip": record["exchange"],
        "default_restored": record["recovery"],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("static", "check-static", "register", "check-inventory"))
    parser.add_argument("batch")
    args = parser.parse_args()
    ctx = batch_context(args.batch)
    data = static_inventory(ctx, args.action == "static")
    if args.action == "register":
        data.update(profile_index(registration.register(ctx)))
        fixture.write_json(JSON_FILE, data)
    elif args.action == "check-inventory":
        data.update(profile_index(registration.check(ctx)))
        compare(data, json.loads(JSON_FILE.read_bytes()))
    elif args.action == "static":
        if (ctx.archive_dir / "inventory/registration.json").is_file():
            data.update(profile_index(registration.check(ctx)))
        fixture.write_json(JSON_FILE, data)
    else:
        compare(data, json.loads(JSON_FILE.read_bytes()))
    print(f"{ctx.batch}: {len(data['routes'])} declarations, {len(data['menus'])} menus, {len(data['resources'])} files")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, OSError, subprocess.SubprocessError) as e:
        sys.exit(f"inventory: {e}")
