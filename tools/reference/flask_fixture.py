"""Build and operate one generation of the pinned Flask application."""

import hashlib
import json
import os
import platform
import secrets
import shutil
import signal
import sqlite3
import subprocess
import sys
import time
from contextlib import closing
from datetime import datetime
from pathlib import Path

SOURCE = "https://gitee.com/lunarlanding/pear-admin-flask.git"
COMMIT = "97eda740fee635740f145757a6ced9488f9e6174"
SEED = Path("applications/common/script/app_data/init.json")
SEED_HASH = "cc457e43a10d78a41f7e59853b04c834ad356230c2b50b29f4a1ea6631ba7231"
TOOLS = Path(__file__).resolve().parent


def digest(data):
    return hashlib.sha256(data).hexdigest()


def check(condition, message):
    if not condition:
        raise ValueError(message)


def write_json(path, value):
    check(path.parent.resolve() == path.parent and not path.is_symlink(), f"Unsafe path: {path.name}")
    tmp = path.with_suffix("." + secrets.token_hex(8) + ".tmp")
    with tmp.open("x", encoding="utf-8") as stream:
        json.dump(value, stream, indent=2, ensure_ascii=False)
        stream.write("\n")
    tmp.replace(path)


def command(args, **kwargs):
    return subprocess.check_output(args, text=True, **kwargs).strip()


def git(repo, *args):
    return command(["git", "--no-replace-objects", "-C", repo, *args])


def verify_source(repo):
    check(git(repo, "remote", "get-url", "origin") == SOURCE, "Unexpected upstream remote")
    check(git(repo, "rev-parse", "HEAD^{commit}") == COMMIT, "Unexpected upstream commit")


def prepare_source(ctx):
    repo = ctx.run_dir / "upstream.git"
    check(repo.resolve() == repo, "Unsafe Git cache path")
    if not repo.exists():
        source = os.environ.get("REF_SOURCE_CACHE", SOURCE)
        if source != SOURCE:
            source = Path(source).resolve(strict=True)
            verify_source(source)
        # A remote may have advanced beyond the pinned commit.
        candidate = ctx.run_dir / ("source-" + secrets.token_hex(6))
        subprocess.run(["git", "clone", "--bare", "--no-local", source, candidate], check=True)
        git(candidate, "remote", "set-url", "origin", SOURCE)
        check(git(candidate, "cat-file", "-t", COMMIT) == "commit", "Missing pinned commit")
        git(candidate, "update-ref", "refs/heads/reference-baseline", COMMIT)
        git(candidate, "symbolic-ref", "HEAD", "refs/heads/reference-baseline")
        verify_source(candidate)
        candidate.rename(repo)
    verify_source(repo)
    return repo


def python311():
    mac = "/Library/Frameworks/Python.framework/Versions/3.11/bin/python3.11"
    candidates = [os.environ["REF_PYTHON"]] if "REF_PYTHON" in os.environ else [
        mac, sys.executable, shutil.which("python3.11")]
    for candidate in candidates:
        if candidate and Path(candidate).is_file():
            probe = "import sys, platform; print(platform.python_implementation(), *sys.version_info[:2])"
            if command([candidate, "-c", probe]) == "CPython 3 11":
                return candidate
    raise ValueError("Set REF_PYTHON to a CPython 3.11 interpreter")


def generation(ctx):
    pointer = ctx.run_dir / "flask.json"
    check(not pointer.is_symlink(), "Unsafe Flask generation pointer")
    meta = json.loads(pointer.read_text())
    check(meta["batch"] == ctx.batch and isinstance(meta["generation"], int)
          and meta["generation"] > 0, "Unexpected Flask generation")
    path = ctx.run_dir / f"flask-{meta['generation']}"
    validate_generation(ctx, path)
    return path


def validate_generation(ctx, path):
    check(path.resolve(strict=True) == path, "Unsafe Flask directory")
    marker = path / "owner.json"
    check(not marker.is_symlink() and json.loads(marker.read_text()) == {
        "batch": ctx.batch, "generation": path.name, "commit": COMMIT}, "Flask owner mismatch")
    for child in ["source", str(Path("source") / SEED), "settings.json", "pear.sqlite3", "sessions"]:
        check((path / child).resolve() == path / child, "Unexpected Flask file location")
    check(digest((path / "source" / SEED).read_bytes()) == SEED_HASH, "Seed source mismatch")


def install(ctx):
    repo = prepare_source(ctx)
    lock = TOOLS / "requirements.lock"
    if not lock.is_file():
        raise ValueError("Missing tools/reference/requirements.lock")
    base = python311()
    gen = 1
    while any((parent / f"flask-{gen}").exists() for parent in (ctx.run_dir, ctx.run_dir / "quarantine")):
        gen += 1
    path = ctx.run_dir / f"flask-{gen}"
    path.mkdir(mode=0o700)
    source = path / "source"
    source.mkdir()
    with (path / "install.log").open("x") as log:
        def run(args, **kwargs):
            subprocess.run(args, check=True, stdout=log, stderr=subprocess.STDOUT, **kwargs)

        with (path / "source.tar").open("xb") as package:
            subprocess.run(["git", "--no-replace-objects", "-C", repo, "archive", COMMIT],
                           check=True, stdout=package)
        run(["tar", "-xf", path / "source.tar", "-C", source])
        (path / "source.tar").unlink()
        check(digest((source / SEED).read_bytes()) == SEED_HASH, "Archived seed mismatch")
        shutil.copyfile(TOOLS / "baseline_entry.py", source / "baseline_entry.py")
        write_json(path / "owner.json", {"batch": ctx.batch, "generation": path.name, "commit": COMMIT})
        write_json(path / "settings.json", {"secret": secrets.token_urlsafe(48), "smtp_port": ctx.smtp_port})
        (path / "sessions").mkdir()
        (source / "static/upload").mkdir(exist_ok=True)
        run([base, "-m", "venv", path / "venv"])
        python = path / "venv/bin/python"
        pip = [python, "-m", "pip", "--disable-pip-version-check"]
        install_args = ["install", "--require-hashes", "-r", lock]
        if "REF_WHEELHOUSE" in os.environ:
            install_args += ["--no-index", "--find-links", Path(os.environ["REF_WHEELHOUSE"]).resolve(strict=True)]
        if shutil.which("uv"):
            run(["uv", "pip", *install_args, "--python", python])
        else:
            run(pip + install_args)
        run(pip + ["check"])
        for args in [("db", "init"), ("db", "migrate"), ("db", "upgrade"), ("admin", "init")]:
            run([python, "-m", "flask", "--app", "baseline_entry:app", *args], cwd=source)
        metadata = {
            "python": command([python, "--version"]), "pip": command(pip + ["--version"]).split()[1],
            "platform": platform.platform(), "requirements_sha256": digest(lock.read_bytes()),
            "upstream_requirements_sha256": digest((source / "requirements.txt").read_bytes()),
            "installed": json.loads(command(pip + ["list", "--format=json"]))}
        write_json(path / "dependencies.json", metadata)
    validate_generation(ctx, path)
    seed(path)
    return gen, path


def db(path, mode="ro"):
    database = path / "pear.sqlite3"
    check(database.resolve(strict=True) == database, "Unsafe SQLite location")
    return sqlite3.connect(database.as_uri() + "?mode=" + mode, uri=True)


def normalize(value, column, affinity):
    if value is None:
        return None
    if column in {"create_at", "create_time", "update_at"}:
        return datetime.fromisoformat(value).isoformat()
    if "INT" in affinity:
        return int(value)
    return str(value)


def seed(path):
    document = (path / "source" / SEED).read_bytes()
    check(digest(document) == SEED_HASH, "Seed source mismatch")
    expected = json.loads(document)
    snapshot = {}
    with closing(db(path)) as conn:
        conn.row_factory = sqlite3.Row
        for key, table in [("depts", "admin_dept"), ("powers", "admin_power"),
                           ("roles", "admin_role"), ("users", "admin_user")]:
            columns = {col["name"]: col["type"] for col in conn.execute(f"PRAGMA table_info({table})")}
            rows = list(conn.execute(f"SELECT * FROM {table} ORDER BY id"))
            source_rows = sorted(expected[key], key=lambda row: int(row["id"]))
            check(len(rows) == len(source_rows), f"{table} count mismatch")
            snapshot[key] = []
            for row, source_row in zip(rows, source_rows):
                data = {}
                for column, wanted in source_row.items():
                    if column in {"role_ids", "power_ids"}:
                        continue
                    actual = normalize(row[column], column, columns[column])
                    check(actual == normalize(wanted, column, columns[column]), f"{table}.{column} differs")
                    data[column] = actual
                snapshot[key].append(data)
        for key, table, left, right, related in [
            ("roles", "admin_role_power", "role_id", "power_id", "power_ids"),
            ("users", "admin_user_role", "user_id", "role_id", "role_ids")]:
            wanted = sorted((int(row["id"]), int(item)) for row in expected[key] for item in row[related])
            pairs = [tuple(row) for row in conn.execute(f"SELECT {left},{right} FROM {table} ORDER BY 1,2")]
            check(pairs == wanted, f"{table} relationships differ")
            snapshot[table] = pairs
    counts = {key: len(snapshot[key]) for key in expected}
    check(list(counts.values()) == [5, 31, 2, 3], "Unexpected seed counts")
    return {"counts": counts, "user_roles": {row["username"]: row["role_ids"] for row in expected["users"]},
            "seed_sha256": SEED_HASH,
            "logical_sha256": digest(json.dumps(snapshot, sort_keys=True).encode())}


def process_identity(pid):
    ps = subprocess.run(["ps", "-ww", "-p", str(pid), "-o", "state=", "-o", "lstart=", "-o", "command="],
                        capture_output=True, text=True)
    if ps.returncode == 1 and not ps.stderr.strip():
        return None
    ps.check_returncode()
    parts = ps.stdout.strip().split(maxsplit=1)
    if not parts or parts[0].startswith("Z"):
        return None
    return parts[1]


def is_running(path, name):
    marker = path / f"{name}.pid.json"
    check(marker.resolve() == marker, "Unsafe process marker")
    if not marker.exists():
        return False
    info = json.loads(marker.read_text())
    check(isinstance(info["pid"], int) and info["pid"] > 1, "Invalid PID")
    identity = process_identity(info["pid"])
    if identity is None:
        return False
    # macOS framework Python execs a launcher with a different argv[0].
    # Keep the kernel start time and every argument after the batch marker.
    token = f" -Xpear_fixture={path} "
    recorded = info["identity"]
    check(token in recorded and token in identity and identity[:24] == recorded[:24]
          and identity.split(token, 1)[1] == recorded.split(token, 1)[1],
          f"{name} process identity mismatch")
    return True


def launch(path, name, args):
    if is_running(path, name):
        return
    with (path / f"{name}.log").open("ab") as log:
        proc = subprocess.Popen([path / "venv/bin/python", f"-Xpear_fixture={path}", "-u", *args], cwd=path / "source",
                                stdin=subprocess.DEVNULL, stdout=log, stderr=log, start_new_session=True)
    try:
        identity = process_identity(proc.pid)
        check(identity and f"-Xpear_fixture={path}" in identity, f"Cannot identify {name}")
        write_json(path / f"{name}.pid.json", {"pid": proc.pid, "identity": identity})
    except BaseException:
        proc.terminate()
        proc.wait()
        raise


def stop(ctx):
    if not (ctx.run_dir / "flask.json").exists():
        return
    path = generation(ctx)
    names = [name for name in ("flask", "smtp") if is_running(path, name)]
    for name in names:
        pid = json.loads((path / f"{name}.pid.json").read_text())["pid"]
        if is_running(path, name):
            os.kill(pid, signal.SIGTERM)
        for _ in range(100):
            if not is_running(path, name):
                break
            time.sleep(.1)
        else:
            raise ValueError(f"{name} did not stop")


def activate(ctx, gen):
    write_json(ctx.run_dir / "flask.json", {"batch": ctx.batch, "generation": gen})


def up(ctx):
    prepare_source(ctx)
    if not (ctx.run_dir / "flask.json").exists():
        gen, _ = install(ctx)
        activate(ctx, gen)
    path = generation(ctx)
    launch(path, "smtp", ["-m", "smtpd", "-n", "-c", "DebuggingServer", f"127.0.0.1:{ctx.smtp_port}"])
    launch(path, "flask", ["-m", "flask", "--app", "baseline_entry:app", "run", "--host", "127.0.0.1",
                           "--port", str(ctx.flask_port), "--no-debugger", "--no-reload"])


def reset(ctx):
    old = generation(ctx)
    for name in ("flask", "smtp"):
        is_running(old, name)
    gen, _ = install(ctx)
    stop(ctx)
    quarantine = ctx.run_dir / "quarantine"
    check(quarantine.resolve() == quarantine, "Unsafe quarantine location")
    quarantine.mkdir(exist_ok=True)
    old_name = old.name
    activate(ctx, gen)
    old.rename(quarantine / old_name)
    up(ctx)


def sentinel(ctx, value=None):
    with closing(db(generation(ctx), "rw" if value else "ro")) as conn:
        if value:
            conn.execute("CREATE TABLE IF NOT EXISTS reference_sentinel (id INTEGER PRIMARY KEY, token TEXT)")
            conn.execute("INSERT OR REPLACE INTO reference_sentinel VALUES (1, ?)", (value,))
            conn.commit()
        return conn.execute("SELECT token FROM reference_sentinel WHERE id=1").fetchone()[0]


def data_digest(ctx):
    # Hash database content locally. Only the aggregate reaches the proof file.
    with closing(db(generation(ctx))) as conn:
        hash_ = hashlib.sha256()
        for statement in conn.iterdump():
            hash_.update(statement.encode())
            hash_.update(b"\n")
        return hash_.hexdigest()
