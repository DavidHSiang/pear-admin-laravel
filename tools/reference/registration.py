"""Observe Flask registration and CLI data exchange in private, independently seeded copies."""

import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import traceback

import flask_fixture as fixture


CONFIGS = ("default", "helloworld", "replacePage", "realip", "giftManager", "restored")
CLI = {"help": ["--help"], "routes": ["routes", "--all-methods"], "auth": ["check", "auth"]}
DATA_COMMANDS = {
    "db_init": ["db", "init"], "db_migrate": ["db", "migrate"], "db_upgrade": ["db", "upgrade"],
    "admin_init": ["admin", "init"], "admin_init_existing": ["admin", "init"],
    "admin_init_force": ["admin", "init", "--force"],
    "export": ["admin", "export", "--name", "reference_export"],
    "import": ["admin", "import", "--file", "reference_export.json"],
    "import_force": ["admin", "import", "--file", "reference_export.json", "--force"],
}
SCRIPT = Path(__file__).resolve()


def _hash(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def _identity(ctx):
    fixture.check(ctx.run_dir.resolve(strict=True) == ctx.run_dir and ctx.archive_dir.resolve(strict=True) == ctx.archive_dir,
                  "Unresolved registration batch directory")
    for path, kind in ((ctx.run_dir, "runtime"), (ctx.archive_dir, "evidence")):
        marker = path / ".pear-owner.json"
        fixture.check(path.name == ctx.batch and not marker.is_symlink()
                      and json.loads(marker.read_text()) == {"batch": ctx.batch, "commit": fixture.COMMIT, "kind": kind},
                      "Registration batch owner mismatch")
    evidence = ctx.archive_dir / "inventory"
    fixture.check(evidence.resolve() == evidence, "Unexpected inventory evidence path")
    return evidence


def _snapshot(db):
    if not db.exists():
        return {"tables": [], "rows_sha256": _hash([])}
    with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as conn:
        tables = {r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")}
        hashed = {}
        row_data = {}
        for table, order in (("admin_dept", "id"), ("admin_power", "id"), ("admin_role", "id"),
                             ("admin_user", "id"), ("admin_user_role", "user_id, role_id"),
                             ("admin_role_power", "role_id, power_id")):
            if table in tables:
                cols = [c[1] for c in conn.execute(f"PRAGMA table_info({table})")]
                # SQLite datetimes may be rendered with a zero fractional part by SQLAlchemy.
                rows = [tuple(v.split(".")[0] if c in {"create_at", "create_time", "update_at"}
                              and isinstance(v, str) and v.endswith(".000000") else v
                              for c, v in zip(cols, r))
                        for r in conn.execute(f"SELECT * FROM {table} ORDER BY {order}")]
                # The ORM populates update timestamps from the current clock whenever forced
                # initialization rebuilds rows. Keep the full digest and a comparable identity digest.
                clock_cols = {"create_at", "update_at", "create_time", "update_time"}
                stable_cols = [i for i, col in enumerate(cols) if col not in clock_cols]
                row_data[table] = dict(columns=cols, rows=rows)
                hashed[table] = {"count": len(rows), "sha256": _hash(row_data[table]),
                                 "stable_sha256": _hash([[r[i] for i in stable_cols] for r in rows])}
        menus = [dict(id=r[0], name=r[1], url=r[2], sort=r[3], parent_id=r[4])
                 for r in conn.execute("SELECT id,name,url,sort,parent_id FROM admin_power "
                                       "WHERE type=1 AND url IS NOT NULL AND url != '' ORDER BY sort,id")
                 ] if "admin_power" in tables else []
        return {"tables": sorted(tables), "counts": {k: v["count"] for k,v in hashed.items()},
                "table_hashes": {k: v["sha256"] for k,v in hashed.items()}, "rows_sha256": _hash(row_data),
                "stable_sha256": _hash({k:v["stable_sha256"] for k,v in hashed.items()}), "menus": menus}


def _profile_probe(result):
    """Runs under the locked baseline venv with cwd equal to a private upstream checkout."""
    import logging
    src = Path.cwd().resolve()
    sys.path.insert(0, str(src))
    events = []
    exceptions = []

    def profiler(frame, event, arg):
        if event == "call" and frame.f_code.co_name in ("event_begin","event_init","event_finish","event_context"):
            name = str(frame.f_globals.get("__name__", ""))
            if name.startswith("plugins."):
                events.append({"module": name, "name": frame.f_code.co_name})

    class Observe(logging.Handler):
        def emit(self, record):
            if not record.exc_info or not record.exc_info[0]:
                return
            typ, exc, tb = record.exc_info
            frames = []
            for f in traceback.extract_tb(tb):
                path = Path(f.filename).resolve()
                if src in path.parents:
                    frames.append({"file": str(path.relative_to(src)), "line": f.lineno, "function": f.name})
            # Exception type and pinned upstream frames are publishable. Original exception
            # text, traceback and SQL parameters stay in the restricted process logs.
            exceptions.append({"type": typ.__name__, "frames": frames})

    handler = Observe()
    handler_private = logging.StreamHandler()
    logging.getLogger().addHandler(handler_private)
    logging.getLogger().addHandler(handler)
    sys.setprofile(profiler)
    try:
        from baseline_entry import app
        from applications.extensions import init_plugins
    finally:
        sys.setprofile(None)
        logging.getLogger().removeHandler(handler)
        logging.getLogger().removeHandler(handler_private)
    import click
    rules = sorted([dict(rule=r.rule, endpoint=r.endpoint, methods=sorted(r.methods or []))
                    for r in app.url_map.iter_rules()], key=lambda r:(r["rule"],r["endpoint"],r["methods"]))
    commands = {}
    ctx = click.Context(app.cli)
    for name in app.cli.list_commands(ctx):
        command = app.cli.get_command(ctx, name)
        if isinstance(command, click.Group):
            sub = click.Context(command, parent=ctx)
            commands[name] = sorted(command.list_commands(sub))
        else:
            commands[name] = []
    info = {
        "effective_plugins": list(app.config["PLUGIN_ENABLE_FOLDERS"]),
        "loaded_modules": [m.__name__ for m in init_plugins.PLUGIN_IMPORTLIB],
        "routes": rules, "app_cli": commands, "events": events, "exceptions": exceptions,
        "http_error_handlers": sorted(code for code in app.error_handler_spec[None] if isinstance(code,int)),
        "view_bindings": {name: fn.__module__+"."+fn.__qualname__ for name,fn in app.view_functions.items()},
    }
    fixture.write_json(result, info)


def _run(python, path, name, args):
    out = subprocess.run([python, "-m", "flask", "--app", "baseline_entry:app", *args],
                         cwd=path/"source", stdin=subprocess.DEVNULL, capture_output=True, timeout=120,
                         env={**os.environ, "FLASK_SKIP_DOTENV":"1", "PYTHONIOENCODING":"utf-8", "NO_COLOR":"1"})
    (path/(name+".out")).write_bytes(out.stdout)
    (path/(name+".err")).write_bytes(out.stderr)
    return {"argv":["flask","--app","baseline_entry:app",*args], "exit":out.returncode,
            "stdout_sha256":fixture.digest(out.stdout),"stderr_sha256":fixture.digest(out.stderr)}, out.stdout.decode(errors="replace")


def _fixture(scratch, name, archive, plugins, initial):
    private = scratch / name
    private.mkdir(mode=0o700)
    source = private / "source"
    source.mkdir()
    # Generated directly by git archive from the verified fixed commit.
    subprocess.run(["tar", "-xf", archive, "-C", source], check=True)
    entry = (fixture.TOOLS / "baseline_entry.py").read_text()
    assignment = "BaseConfig.PLUGIN_ENABLE_FOLDERS = []"
    fixture.check(entry.count(assignment) == 1, "Unexpected baseline configuration entry")
    (source / "baseline_entry.py").write_text(entry.replace(assignment, 'BaseConfig.PLUGIN_ENABLE_FOLDERS = settings["plugins"]'))
    fixture.write_json(private / "settings.json", {"plugins":plugins,"secret":secrets.token_urlsafe(48),"smtp_port":11025})
    (private / "sessions").mkdir()
    if initial:
        shutil.copyfile(initial, private / "pear.sqlite3")
    return private


def _route_keys(routes):
    return sorted((r["endpoint"], r["rule"], tuple(sorted(r["methods"]))) for r in routes)


def _routes_output(stdout):
    rows = []
    for line in stdout.splitlines():
        cells = re.split(r"\s{2,}", line.strip(), maxsplit=2)
        if len(cells)==3 and cells[2].startswith("/") and re.fullmatch(r"[A-Z, ]+", cells[1]):
            rows.append({"endpoint":cells[0],"methods":sorted(m.strip() for m in cells[1].split(",")), "rule":cells[2]})
    return rows


def _commands_output(stdout):
    if "\nCommands:\n" not in stdout:
        return []
    tail = stdout.split("\nCommands:\n",1)[1]
    return [m.group(1) for line in tail.splitlines() if (m:=re.match(r"^  ([a-z][a-z0-9_-]*)(?:\s|$)",line))]


def _registration(python, path):
    probe = path / "observed.json"
    ran = subprocess.run([python, SCRIPT, "_probe", probe], cwd=path/"source", capture_output=True,
                         timeout=120, env={**os.environ,"PYTHONIOENCODING":"utf-8"})
    (path/"factory.out").write_bytes(ran.stdout)
    (path/"factory.err").write_bytes(ran.stderr)
    record = {"factory":{"exit":ran.returncode,"argv":["python","registration.py","_probe","observed.json"],
                         "stdout_sha256":fixture.digest(ran.stdout),"stderr_sha256":fixture.digest(ran.stderr)},
              "commands":{}, "menus":_snapshot(path/"pear.sqlite3")["menus"]}
    if ran.returncode==0:
        record.update(json.loads(probe.read_text()))
        record["status"]="registered"
    else:
        record["status"]="blocked"
        diagnostic = ran.stderr.decode(errors="replace").splitlines()
        record["blocked_at"]="create_app"
        record["exception_type"]=next((m.group(1) for s in reversed(diagnostic)
                                      if (m:=re.match(r"^([a-zA-Z_]+(?:Error|Exception)):",s))), "unknown")
    for name,args in CLI.items():
        cli,text=_run(python,path,name,args)
        if name=="routes":
            cli["rows"]=_routes_output(text)
        elif name=="help":
            cli["commands"]=_commands_output(text)
        else:
            # The upstream CLI truncates long names. Treat its output as a printed
            # report and retain the count/hash; exact rule tuples come from url_map.
            report=[s for s in text.splitlines() if re.search(r"\s(?:✅ Yes|❌ No)\s",s)]
            cli["reported_routes"]=len(report)
            cli["report_sha256"]=_hash(report)
        record["commands"][name]=cli
    return record


def _exchange(python, path, pristine):
    results = {}
    export = path/"source"/fixture.SEED.parent/"reference_export.json"
    for name,args in DATA_COMMANDS.items():
        before = _snapshot(path/"pear.sqlite3")
        cli,text = _run(python,path,name,args)
        after = _snapshot(path/"pear.sqlite3")
        result = {"command":cli, "before":before, "after":after}
        if name.startswith(("admin_init","import")):
            match = re.search(r"导入成功! 新增: 部门(\d+), 权限(\d+), 角色(\d+), 用户(\d+)",text)
            result["inserted"] = list(map(int,match.groups())) if match else None
            result["outcome"] = "imported" if match else "cli-reported-failure"
            if "导入失败" in text and "SQLite DateTime type only accepts Python datetime and date objects" in text:
                result["outcome"] = "partial-write"
                result["native_error"] = "SQLite DateTime type only accepts Python datetime and date objects as input."
                result["native_exception"] = "TypeError"
        if name=="admin_init":
            with closing(fixture.db(path)) as source, closing(sqlite3.connect(pristine)) as backup:
                source.backup(backup)
        if name=="export":
            document=json.loads(export.read_text())
            result["export"]={"sha256":fixture.digest(export.read_bytes()),
                "groups":{k:{"count":len(rows),"fields":sorted({col for r in rows for col in r}),
                             "order_sha256":_hash([r["id"] for r in rows])} for k,rows in document.items()}}
        results[name]=result
    return results


def _recovery(payload):
    first, last = (payload["profiles"][k] for k in ("default","restored"))
    return {k:first.get(k)==last.get(k) for k in ("routes","app_cli","menus","effective_plugins","view_bindings")}


def register(ctx):
    evidence = _identity(ctx)
    evidence.mkdir(mode=0o700,exist_ok=True)
    private=fixture.generation(ctx)
    python=private/"venv/bin/python"
    lock=json.loads((private/"dependencies.json").read_text())
    fixture.check(lock["requirements_sha256"]==fixture.digest((fixture.TOOLS/"requirements.lock").read_bytes()),
                  "Registration Python dependencies differ from baseline")
    repo=fixture.prepare_source(ctx)
    scratch=Path(tempfile.mkdtemp(prefix="inventory-register-",dir=ctx.run_dir))
    archive=scratch/"source.tar"
    with archive.open("xb") as out:
        subprocess.run(["git","--no-replace-objects","-C",repo,"archive",fixture.COMMIT],stdout=out,check=True)
    pristine=scratch/"pristine.sqlite3"
    payload={"batch_id":ctx.batch,"commit":fixture.COMMIT,"fixture_run":scratch.name,"profiles":{}}
    # Data exchange runs independently because upstream may commit partial changes even
    # when its CLI prints an error and returns zero. Never reuse that DB for registration.
    exchange = _fixture(scratch, "admin-roundtrip", archive, [], None)
    payload["exchange"] = _exchange(python, exchange, pristine)
    for name in CONFIGS:
        plugins = [] if name in ("default","restored") else [name]
        path = _fixture(scratch,name,archive,plugins,pristine)
        payload["profiles"][name]=_registration(python,path)
    payload["recovery"]=_recovery(payload)
    _validate(payload,ctx.batch)
    fixture.write_json(evidence/"registration.json",payload)
    return payload


def _validate(payload,batch):
    fixture.check(payload["commit"]==fixture.COMMIT and payload["batch_id"]==batch
                  and set(payload["profiles"])==set(CONFIGS), "Configuration or batch coverage mismatch")
    for name,p in payload["profiles"].items():
        fixture.check(set(p["commands"])==set(CLI), "Missing runtime CLI probe: "+name)
        for key,args in CLI.items():
            cmd=p["commands"][key]
            fixture.check(cmd["argv"][3:]==args and isinstance(cmd["exit"],int)
                          and bool(re.fullmatch("[a-f0-9]{64}",cmd["stdout_sha256"])), "Incomplete CLI record: "+key)
        if p["status"]=="blocked":
            fixture.check(p["factory"]["exit"]!=0 and p["blocked_at"]=="create_app"
                          and p["exception_type"]!="unknown" and name not in ("default","restored"),
                          "Unsubstantiated configuration blockage: "+name)
            continue
        fixture.check(p["status"]=="registered" and p["factory"]["exit"]==0 and all(c["exit"]==0 for c in p["commands"].values()),
                      "Failed registration or CLI: "+name)
        expected=[] if name in ("default","restored") else [name]
        fixture.check(p["effective_plugins"]==expected, "Effective plugin list differs: "+name)
        fixture.check(_route_keys(p["routes"])==_route_keys(p["commands"]["routes"]["rows"])
                      and bool(p["routes"]), "CLI and factory route sets differ: "+name)
        fixture.check({"admin","check","db"} <= set(p["commands"]["help"]["commands"])
                      and {"admin","check","db"} <= set(p["app_cli"])
                      and p["commands"]["auth"]["reported_routes"]>0,
                      "Missing registered CLI or authentication report: "+name)
    fixture.check(len(payload["profiles"]["default"]["menus"])==9 and len(payload["profiles"]["restored"]["menus"])==9,
                  "Expected all nine seeded menus before and after restoring defaults")
    fixture.check(set(payload["exchange"])==set(DATA_COMMANDS), "Missing data CLI records")
    seed = payload["exchange"]["admin_init"]["after"]
    fixture.check(seed["counts"]["admin_dept"]==5 and seed["counts"]["admin_power"]==31
                  and seed["counts"]["admin_role"]==2 and seed["counts"]["admin_user"]==3, "Invalid CLI seed")
    for name,record in payload["exchange"].items():
        fixture.check(record["command"]["exit"]==0 and record["command"]["argv"][3:]==DATA_COMMANDS[name],
                      "Data CLI invocation differs: "+name)
        if name in ("admin_init_existing","admin_init_force","export","import"):
            fixture.check(record["before"]["stable_sha256"]==seed["stable_sha256"]==record["after"]["stable_sha256"],
                          "Stable identities or relationships changed across CLI round trip: "+name)
        if name in ("admin_init", "admin_init_existing", "admin_init_force", "import"):
            added = name in ("admin_init", "admin_init_force")
            fixture.check(record["inserted"]==([5,31,2,3] if added else [0,0,0,0])
                          and record["outcome"]=="imported", "Seed creation or CLI feedback differs: "+name)
    failed = payload["exchange"]["import_force"]
    fixture.check(failed["before"]["stable_sha256"] == seed["stable_sha256"]
                  and failed["outcome"] == "partial-write" and failed["native_exception"] == "TypeError"
                  and failed["after"]["counts"] == {**seed["counts"], "admin_power":0,"admin_role":0,"admin_user":0},
                  "Missing observed native forced-import outcome, including partial database writes")
    export=payload["exchange"]["export"]["export"]
    fixture.check({k:g["count"] for k,g in export["groups"].items()}=={"depts":5,"powers":31,"roles":2,"users":3}
                  and all(g["fields"] for g in export["groups"].values()),"Export shape missing")
    fixture.check(payload["recovery"]==_recovery(payload) and all(payload["recovery"].values()),
                  "Restored default registration differs")


def check(ctx):
    path = _identity(ctx) / "registration.json"
    fixture.check(path.resolve(strict=True) == path, "Unexpected registration evidence path")
    payload = json.loads(path.read_text())
    _validate(payload, ctx.batch)
    fixture.check(re.fullmatch(r"inventory-register-[a-zA-Z0-9_-]+", payload["fixture_run"]),
                  "Invalid registration run reference")
    scratch = ctx.run_dir / payload["fixture_run"]
    fixture.check(scratch.resolve() == scratch, "Unsafe registration run reference")
    # Portable evidence contains the filtered results. If the private source logs are
    # available locally, independently verify their hashes as well.
    if scratch.exists():
        records = [(scratch / name, "factory", item["factory"]) for name, item in payload["profiles"].items()]
        records.extend((scratch / name, action, cli) for name, item in payload["profiles"].items()
                       for action, cli in item["commands"].items())
        records.extend((scratch / "admin-roundtrip", action, data["command"])
                       for action, data in payload["exchange"].items())
        for directory, action, cli in records:
            for extension, key in (("out", "stdout_sha256"), ("err", "stderr_sha256")):
                output = directory / f"{action}.{extension}"
                fixture.check(output.resolve(strict=True) == output and
                              fixture.digest(output.read_bytes()) == cli[key], "Private CLI log checksum mismatch")
        export = scratch / "admin-roundtrip" / "source" / fixture.SEED.parent / "reference_export.json"
        fixture.check(export.resolve(strict=True) == export and fixture.digest(export.read_bytes()) ==
                      payload["exchange"]["export"]["export"]["sha256"], "Private CLI export checksum mismatch")
    return payload


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command",choices=["_probe"])
    parser.add_argument("result",type=Path)
    args=parser.parse_args()
    _profile_probe(args.result)
