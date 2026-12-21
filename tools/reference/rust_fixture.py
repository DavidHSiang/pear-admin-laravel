"""Run the Rust reference application with a PostgreSQL 18 instance owned by one batch."""

import base64
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import signal
import subprocess
import tarfile
import io
import tempfile
import time
from urllib.error import URLError
from urllib.request import urlopen


IMAGE = "postgres:18-alpine"
LABEL = "org.pear-admin.reference.owner"
TEST_NAMES = ("the_welcome_page_renders", "the_api_reports_laravels_version")


def _command(args, **kwargs):
    """Avoid propagating arguments that might contain credentials into error reports."""
    result = subprocess.run(args, text=True, capture_output=True, **kwargs)
    if result.returncode:
        detail = result.stderr.strip()
        env = kwargs.get("env", {})
        for name in ("DATABASE_URL", "APP_KEY", "PGPASSWORD", "POSTGRES_PASSWORD"):
            if env.get(name):
                detail = detail.replace(env[name], "[redacted]")
        raise RuntimeError(f"{Path(args[0]).name} failed ({result.returncode}): {detail[-1600:]}")
    return result.stdout.strip()


def _write(path, value):
    with tempfile.NamedTemporaryFile(mode="w", dir=path.parent, delete=False) as out:
        json.dump(value, out)
        out.write("\n")
    os.replace(out.name, path)


def _locate(ctx, create=False):
    run = Path(ctx.run_dir)
    if run.is_symlink() or not run.is_absolute() or run.resolve() != run or not run.is_dir():
        raise RuntimeError("Rust fixture requires the verified absolute private batch directory")
    if run.name != ctx.batch or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,100}", ctx.batch):
        raise RuntimeError("Invalid Rust fixture batch")
    private = run / "rust"
    if private.is_symlink():
        raise RuntimeError("Refusing symlink at Rust fixture directory")
    if create:
        private.mkdir(mode=0o700, exist_ok=True)
    path = private / "owner.json"
    if path.is_symlink():
        raise RuntimeError("Invalid Rust owner record")
    if not path.exists() and create:
        key = hashlib.sha256(str(run).encode()).hexdigest()[:16]
        bin_dir = os.environ.get("REF_PG_BIN")
        state = dict(batch=ctx.batch, path=str(private), port=int(ctx.postgres_port),
                     http_port=int(ctx.rust_port), key=key, token=secrets.token_hex(20),
                     password=secrets.token_hex(24),
                     app_key="base64:" + base64.b64encode(secrets.token_bytes(32)).decode(),
                     pg_bin=str(Path(bin_dir).resolve()) if bin_dir else None)
        if list(private.iterdir()):
            raise RuntimeError("Refusing to claim nonempty Rust fixture directory")
        _write(path, state)
    state = json.loads(path.read_text())
    if (state["batch"], state["path"], state["port"], state["http_port"]) != (
            ctx.batch, str(private), int(ctx.postgres_port), int(ctx.rust_port)):
        raise RuntimeError("Rust owner record does not match this batch and its ports")
    expected = hashlib.sha256(str(run).encode()).hexdigest()[:16]
    if state["key"] != expected or not re.fullmatch(r"[a-f0-9]{40}", state["token"]):
        raise RuntimeError("Invalid Rust instance identity")
    return private, state


def _names(state):
    prefix = "pear_" + state["key"]
    return prefix, prefix + "_app", prefix + "_test"


def _inspect(kind, name):
    # Only an explicit 'no such' means absence. Daemon errors abort before mutation.
    result = subprocess.run(["docker", kind, "inspect", name], text=True, capture_output=True)
    if result.returncode:
        if "no such" in result.stderr.lower():
            return None
        raise RuntimeError(f"docker {kind} inspect: {result.stderr.strip()}")
    return json.loads(result.stdout)[0]


def _container(state, create=False):
    name = "pear-reference-" + state["key"]
    volume = name + "-pg18"
    label = LABEL + "=" + state["token"]
    existing = _inspect("volume", volume)
    if existing is None and create:
        _command(["docker", "volume", "create", "--label", label, volume])
        existing = _inspect("volume", volume)
    if existing is None or (existing["Labels"] or {}).get(LABEL) != state["token"]:
        raise RuntimeError("PostgreSQL volume ownership mismatch")
    container = _inspect("container", name)
    if container is None and create:
        role, _, _ = _names(state)
        args = ["docker", "create", "--name", name, "--label", label,
                "--publish", f"127.0.0.1:{state['port']}:5432",
                "--mount", f"type=volume,source={volume},target=/var/lib/postgresql",
                "--env", "POSTGRES_PASSWORD", "--env", "POSTGRES_USER=" + role,
                "--env", "POSTGRES_DB=postgres", IMAGE]
        _command(args, env={**os.environ, "POSTGRES_PASSWORD": state["password"]})
        container = _inspect("container", name)
    if not container or (container["Config"]["Labels"] or {}).get(LABEL) != state["token"]:
        raise RuntimeError("PostgreSQL container ownership mismatch")
    binding = container["HostConfig"]["PortBindings"].get("5432/tcp")
    expected = [{"HostIp": "127.0.0.1", "HostPort": str(state["port"])}]
    valid_mount = any(m.get("Name") == volume and m["Destination"] == "/var/lib/postgresql"
                      for m in container["Mounts"])
    if binding != expected or not valid_mount or container["Config"]["Image"] != IMAGE:
        raise RuntimeError("Unexpected PostgreSQL container image, volume or host binding")
    if create and not container["State"]["Running"]:
        _command(["docker", "start", name])
    return name, container


def _pg_binary(state, name):
    return str(Path(state["pg_bin"]) / name)


def _native_data(private):
    data = private / "pgdata"
    if data.is_symlink():
        raise RuntimeError("Invalid native PostgreSQL fixture path")
    return data


def _start_pg(private, state):
    if not state["pg_bin"]:
        _container(state, create=True)
    else:
        data = _native_data(private)
        version = _command([_pg_binary(state, "postgres"), "--version"])
        if not re.search(r"PostgreSQL\) 18(?:\.|\s)", version):
            raise RuntimeError("REF_PG_BIN must contain PostgreSQL 18")
        if not data.exists():
            role, _, _ = _names(state)
            # initdb reads the password from stdin. Process listings never contain it.
            _command([_pg_binary(state, "initdb"), "-D", str(data), "-U", role,
                      "--pwfile=/dev/stdin", "--auth=scram-sha-256", "--encoding=UTF8",
                      "--locale=C"], input=state["password"] + "\n")
            _write(data / "pear-owner.json", state["token"])
        _check_native(private, state)
        if _native_running(data, state):
            return
        # Filesystem UNIX sockets on Darwin have a short path limit. The database
        # needs only authenticated TCP; disable UNIX sockets entirely for this fixture.
        _command([_pg_binary(state, "pg_ctl"), "-D", str(data), "-l", str(private / "pg.log"),
                  "-o", f"-h 127.0.0.1 -p {state['port']} -c unix_socket_directories=''",
                  "-w", "start"])
    deadline = time.monotonic() + 60
    while True:
        try:
            identity = _sql(state, "postgres", "SELECT current_user, current_setting('server_version_num')::int / 10000;")
            if identity != _names(state)[0] + "|18":
                raise RuntimeError("unexpected PostgreSQL identity/version: " + identity)
            return
        except RuntimeError:
            if time.monotonic() >= deadline:
                raise
            time.sleep(.5)


def _check_native(private, state):
    data = _native_data(private)
    marker = data / "pear-owner.json"
    if marker.is_symlink() or not marker.exists() or json.loads(marker.read_text()) != state["token"]:
        raise RuntimeError("Native PostgreSQL data ownership mismatch")
    if (data / "PG_VERSION").read_text().strip() != "18":
        raise RuntimeError("Invalid native PostgreSQL major version")
    pid_file = data / "postmaster.pid"
    if pid_file.is_symlink():
        raise RuntimeError("Invalid PostgreSQL pid file")
    if pid_file.exists():
        fields = pid_file.read_text().splitlines()
        if (len(fields) < 6 or fields[1] != str(data) or fields[3] != str(state["port"])
                or fields[5] != "127.0.0.1" or not fields[0].isdigit() or int(fields[0]) < 2):
            raise RuntimeError("PostgreSQL data directory, pid or listen address does not match")
        proc = subprocess.run(["ps", "-ww", "-p", fields[0], "-o", "command="],
                              text=True, capture_output=True)
        if proc.returncode == 0 and not proc.stdout.strip().startswith(
                f"{_pg_binary(state, 'postgres')} -D {data} "):
            raise RuntimeError("PostgreSQL pid belongs to a different process")



def _native_running(data, state):
    return subprocess.run([_pg_binary(state, "pg_ctl"), "-D", str(data), "status"],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0


def _sql(state, db, statement):
    role, app, test = _names(state)
    if db not in (app, test, "postgres"):
        raise ValueError("Unknown reference database")
    client = ["-X", "-v", "ON_ERROR_STOP=1", "-qAt", "-U", role, "-d", db]
    if state["pg_bin"]:
        args = [_pg_binary(state, "psql"), "-h", "127.0.0.1", "-p", str(state["port"]), *client]
        env = {**os.environ, "PGPASSWORD": state["password"], "PGCONNECT_TIMEOUT": "3"}
    else:
        args = ["docker", "exec", "-i", "pear-reference-" + state["key"], "psql", *client]
        env = os.environ
    return _command(args, input=statement + "\n", env=env)


def _owned_db(private, state, name, create=False):
    role, app, test = _names(state)
    if name not in (app, test):
        raise ValueError("Refusing an unrecognized database")
    if state["pg_bin"]:
        _check_native(private, state)
    else:
        _container(state)
    marker = "pear-reference:" + state["token"]
    query = (f"SELECT pg_get_userbyid(datdba), shobj_description(oid, 'pg_database') "
             f"FROM pg_database WHERE datname='{name}';")
    result = _sql(state, "postgres", query)
    if not result and create:
        _sql(state, "postgres", f"CREATE DATABASE {name} OWNER {role};")
        _sql(state, "postgres", f"COMMENT ON DATABASE {name} IS '{marker}';")
        result = _sql(state, "postgres", query)
    if result != role + "|" + marker or _sql(state, name, "SELECT current_database(), current_user;") != name + "|" + role:
        raise RuntimeError("Refusing to operate on an unverified PostgreSQL database")


def _app_env(state, database):
    role, app, test = _names(state)
    if database not in (app, test):
        raise ValueError("Unexpected Laravel database")
    return {**os.environ, "APP_KEY": state["app_key"], "APP_ENV": "local", "APP_DEBUG": "false",
            "DB_CONNECTION": "postgres",
            "DATABASE_URL": f"postgres://{role}:{state['password']}@127.0.0.1:{state['port']}/{database}",
            "SERVER_HOST": "127.0.0.1", "SERVER_PORT": str(state["http_port"]),
            "APP_URL": f"http://localhost:{state['http_port']}", "INERTIA_SSR": "false"}


SKELETON = "0c7debce4926e1ec4cd58d30be25faed07342938"


def _skeleton(ctx, private):
    """Keep the reference Welcome app reproducible as the product evolves."""
    root = private / ("skeleton-" + SKELETON)
    ready = root / ".reference-ready"
    if ready.is_file() and ready.read_text() == SKELETON:
        return root
    files = ["Cargo.toml", "Cargo.lock", "build.rs", "src", "tests", "database",
             "package.json", "package-lock.json", "vite.config.ts", "tsconfig.json",
             "resources", "public/favicon.ico"]
    data = subprocess.check_output(["git", "-C", str(ctx.root), "archive", SKELETON, *files])
    root.mkdir(exist_ok=True)
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        for item in archive:
            if not item.isfile():
                continue
            target = root / item.name
            if target.resolve() != target or root not in target.parents:
                raise RuntimeError("Unexpected skeleton source path")
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(archive.extractfile(item).read())
    ready.write_text(SKELETON)
    return root


def _build(ctx, private):
    root = _skeleton(ctx, private)
    site = private / "site"
    site.mkdir(exist_ok=True)
    assets = [root / p for p in ("package.json", "package-lock.json", "vite.config.ts", "tsconfig.json")]
    inputs = [*assets, *sorted((root / "resources").rglob("*")), root / "public" / "favicon.ico"]
    key = hashlib.sha256()
    for asset in inputs:
        if asset.is_file():
            key.update(asset.relative_to(root).as_posix().encode())
            key.update(asset.read_bytes())
    stamp = site / ".assets-digest"
    if not stamp.is_file() or stamp.read_text() != key.hexdigest():
        for asset in assets:
            shutil.copyfile(asset, site / asset.name)
        shutil.copytree(root / "resources", site / "resources", dirs_exist_ok=True)
        (site / "public").mkdir(exist_ok=True)
        shutil.copyfile(root / "public" / "favicon.ico", site / "public" / "favicon.ico")
        _command(["npm", "ci", "--prefer-offline", "--no-audit", "--no-fund"], cwd=site)
        _command(["npm", "run", "build"], cwd=site)
        if not (site / "public/build/manifest.json").is_file():
            raise RuntimeError("Laravel frontend asset manifest missing after Vite build")
        stamp.write_text(key.hexdigest())
    (site / "storage").mkdir(exist_ok=True)
    cargo_env = {**os.environ, **_cargo_dirs(ctx, private)}
    _command(["cargo", "build", "--locked"], cwd=root, env=cargo_env)
    metadata = json.loads(_command(["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"],
                                   cwd=root, env=cargo_env))
    source = Path(metadata["target_directory"]) / "debug/pear-admin-laravel"
    exe = site / "pear-admin-laravel"
    if not exe.exists() or not source.samefile(exe):
        tmp = site / ".app-build"
        tmp.unlink(missing_ok=True)
        try:
            os.link(source, tmp)
        except OSError:
            shutil.copy2(source, tmp)
        os.replace(tmp, exe)
    return site, exe


def _process(private, *, allow_stale=False):
    record = private / "server.json"
    if not record.exists():
        return None
    pid, started = json.loads(record.read_text())
    if not isinstance(pid, int) or pid < 2:
        raise RuntimeError("Invalid Rust server pid")
    info = subprocess.run(["ps", "-ww", "-p", str(pid), "-o", "lstart=", "-o", "command="],
                          text=True, capture_output=True)
    if info.returncode == 1 and not info.stdout.strip():
        if allow_stale:
            record.unlink()
        return None
    line = info.stdout.strip()
    command = line[len(started):].strip() if line.startswith(started) else ""
    if info.returncode or command != str(private / "site/pear-admin-laravel"):
        status = subprocess.run(["ps", "-p", str(pid), "-o", "stat="], text=True, capture_output=True)
        gone = status.returncode == 1 and not status.stdout.strip()
        zombie = line.startswith(started) and status.stdout.strip().startswith("Z")
        if gone or zombie:
            if allow_stale:
                record.unlink(missing_ok=True)
            return None
        raise RuntimeError("Rust server pid no longer matches this batch; leave the process untouched")
    return pid


def _stop_app(private):
    pid = _process(private, allow_stale=True)
    if pid is None:
        return
    os.kill(pid, signal.SIGTERM)
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        try:
            os.waitpid(pid, os.WNOHANG)
        except ChildProcessError:
            pass
        if _process(private, allow_stale=True) is None:
            return
        time.sleep(.1)
    raise RuntimeError("Rust server did not stop; retained for inspection")


def _wait_app(state):
    url = f"http://127.0.0.1:{state['http_port']}/api/version"
    deadline = time.monotonic() + 35
    while True:
        try:
            with urlopen(url, timeout=2) as response:
                if json.load(response).get("laravel") == "0.3.0":
                    return
        except (OSError, URLError, ValueError):
            pass
        if time.monotonic() > deadline:
            raise RuntimeError(f"Rust /api/version did not report Laravel 0.3.0 at {url}")
        time.sleep(.25)


def up(ctx):
    private, state = _locate(ctx, create=True)
    _start_pg(private, state)
    _, app, tests_db = _names(state)
    for db in (app, tests_db):
        _owned_db(private, state, db, create=True)
    if _process(private, allow_stale=True) is not None:
        _wait_app(state)
        return
    site, exe = _build(ctx, private)
    _command([str(exe), "migrate"], cwd=site, env=_app_env(state, app))
    with (private / "server.log").open("ab") as log:
        server = subprocess.Popen([str(exe)], cwd=site, env=_app_env(state, app), stdin=subprocess.DEVNULL,
                                  stdout=log, stderr=log, start_new_session=True)
    started = _command(["ps", "-p", str(server.pid), "-o", "lstart="])
    _write(private / "server.json", [server.pid, started])
    _wait_app(state)
    if server.poll() is not None or _process(private) != server.pid:
        raise RuntimeError("Rust server exited; inspect private server.log")


def stop(ctx):
    private, state = _locate(ctx)
    _stop_app(private)
    if state["pg_bin"]:
        _check_native(private, state)
        data = _native_data(private)
        if _native_running(data, state):
            _command([_pg_binary(state, "pg_ctl"), "-D", str(data), "-m", "fast", "-w", "stop"])
    else:
        name, container = _container(state)
        if container["State"]["Running"]:
            _command(["docker", "stop", name])


def reset(ctx):
    private, state = _locate(ctx)
    _, app, _ = _names(state)
    _owned_db(private, state, app)
    _stop_app(private)
    _sql(state, "postgres", f"DROP DATABASE {app};")
    up(ctx)


def _cargo_dirs(ctx, private):
    return {"CARGO_TARGET_DIR": str(private / "cargo-target"), "CARGO_BUILD_BUILD_DIR": str(ctx.root / "target")}


def tests(ctx):
    private, state = _locate(ctx)
    _, _, testdb = _names(state)
    _owned_db(private, state, testdb)
    result = subprocess.run(["cargo", "test", "--locked", "--test", "welcome", "--test", "api"],
                            cwd=_skeleton(ctx, private), env={**_app_env(state, testdb), **_cargo_dirs(ctx, private)}, text=True,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    # Framework messages on failure may include the connection string.
    output = result.stdout.replace(state["password"], "[redacted]").replace(state["app_key"], "[redacted]")
    (private / "tests.log").write_text(output)
    if result.returncode or not all(re.search(rf"^test {name} \.\.\. ok$", output, re.M) for name in TEST_NAMES):
        raise RuntimeError("Rust fixture tests failed or missing; inspect private rust/tests.log")
    return list(TEST_NAMES)


def data_digest(ctx):
    """Fingerprint the public schema and migration history without reading user records."""
    private, state = _locate(ctx)
    _, app, _ = _names(state)
    _owned_db(private, state, app)
    snapshot = _sql(state, app, """
        SELECT jsonb_build_object(
            'columns', (SELECT jsonb_agg(jsonb_build_array(table_name, column_name, udt_name, is_nullable)
                                        ORDER BY table_name COLLATE "C", ordinal_position)
                        FROM information_schema.columns WHERE table_schema = 'public'),
            'migrations', (SELECT jsonb_agg(jsonb_build_array(migration, batch)
                                           ORDER BY batch, migration COLLATE "C")
                           FROM public.migrations)
        );
    """)
    return hashlib.sha256(snapshot.encode()).hexdigest()


def sentinel(ctx, value=None):
    private, state = _locate(ctx)
    _, app, _ = _names(state)
    _owned_db(private, state, app)
    if value is not None:
        if not isinstance(value, str) or not re.fullmatch(r"[A-Za-z0-9_-]{1,160}", value):
            raise ValueError("Invalid reference sentinel")
        _sql(state, app, "CREATE TABLE IF NOT EXISTS pear_reference_sentinel "
             "(id integer PRIMARY KEY, marker text NOT NULL); "
             f"INSERT INTO pear_reference_sentinel VALUES(1,'{value}') "
             "ON CONFLICT (id) DO UPDATE SET marker=EXCLUDED.marker;")
    if not _sql(state, app, "SELECT to_regclass('public.pear_reference_sentinel');"):
        return None
    return _sql(state, app, "SELECT marker FROM pear_reference_sentinel WHERE id=1;") or None


def environment(ctx):
    private, state = _locate(ctx)
    _, app, testdb = _names(state)
    _owned_db(private, state, app)
    public = {"type": "PostgreSQL", "server_version": _sql(state, app, "SHOW server_version;"),
              "port": state["port"], "app_database": app, "test_database": testdb}
    if state["pg_bin"]:
        executable = Path(_pg_binary(state, "postgres"))
        public.update(backend="native", postgres_sha256=hashlib.sha256(executable.read_bytes()).hexdigest())
    else:
        _, container = _container(state)
        image = _inspect("image", container["Image"])
        public.update(backend="docker", image=IMAGE, image_id=container["Image"], image_digests=image["RepoDigests"])
    return public
