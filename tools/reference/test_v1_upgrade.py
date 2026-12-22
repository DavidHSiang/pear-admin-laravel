"""Run python3 -B tools/reference/test_v1_upgrade.py in a full v2 checkout with the v1.0 tag."""

from contextlib import contextmanager
import hashlib
import io
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[2]
SOURCES = ("Cargo.toml", "Cargo.lock", "build.rs", "src", "database", "resources")
TABLES = (
    "admin_dept", "admin_dict_type", "admin_dict_data", "admin_admin_log", "admin_mail",
    "admin_photo", "admin_power", "admin_role", "admin_user", "admin_gift", "admin_user_role",
    "admin_role_power", "pear_remember_sessions",
)
FIXTURES = """
    INSERT INTO admin_dict_type(type_name,type_code,enable) VALUES ('Custom type','v1',1);
    INSERT INTO admin_dict_data(data_label,data_value,type_code,enable) VALUES ('Existing','value','v1',1);
    INSERT INTO admin_photo(name,href,mime,size) VALUES ('example.png','/fixture','image/png','128');
    INSERT INTO admin_mail(receiver,subject,content,user_id) VALUES ('upgrade@example.invalid','v1','Saved',1);
    INSERT INTO admin_admin_log(method,uid,url,success) VALUES ('POST',1,'/v1/record',1);
    INSERT INTO admin_gift(key,content,enable,used) VALUES ('CUSTOM','existing',1,1);
    UPDATE admin_user SET realname='Existing administrator' WHERE id=1;
    UPDATE admin_power SET name='Custom mail name',enable=0 WHERE code='system:mail:main';
    DELETE FROM admin_role_power WHERE role_id=2 AND power_id=44;
    INSERT INTO admin_role_power(role_id,power_id) VALUES (2,31);
    INSERT INTO admin_power(name,type,code,parent_id,enable) VALUES ('Custom','2','custom:read',1,1);
    INSERT INTO pear_remember_sessions(token_hash,user_id,expires_at)
        VALUES (repeat('a',64),1,CURRENT_TIMESTAMP + interval '7 days');
"""


def build(work, env):
    legacy, current = work / "legacy", work / "current"
    archive = subprocess.check_output(
        ["git", "--no-replace-objects", "archive", "--format=zip", "v1.0", "--", *SOURCES], cwd=ROOT,
    )
    with zipfile.ZipFile(io.BytesIO(archive)) as files:
        files.extractall(legacy)
    current.mkdir()
    for entry in (*SOURCES, "plugins"):
        source = ROOT / entry
        if source.is_dir():
            shutil.copytree(source, current / entry)
        else:
            shutil.copyfile(source, current / entry)
    for directory in (legacy, current):
        # Share Cargo's dependency cache, never overwrite either checkout's executable.
        subprocess.run(["cargo", "build", "--locked", "--quiet"], cwd=directory, check=True, env={
            **env,
            "CARGO_BUILD_BUILD_DIR": str(ROOT / "target"),
            "CARGO_TARGET_DIR": str(directory / "target"),
            "CARGO_INCREMENTAL": "0",
        })
    return legacy, current


@contextmanager
def postgres(work, env):
    override = os.getenv("PEAR_PG_BIN")
    candidates = sorted((ROOT / "target/reference-tools").glob("postgresql-18*/bin"))
    fallback = Path(shutil.which("pg_ctl") or "/missing/pg_ctl").parent
    tools = Path(override).resolve() if override else (candidates[-1] if candidates else fallback)
    if not (tools / "initdb").is_file():
        raise RuntimeError("Set PEAR_PG_BIN to your PostgreSQL bin directory")
    cluster = work / "pgdata"
    password = secrets.token_hex(24)
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]

    def pg(command, *args, **kwargs):
        return subprocess.run([tools / command, *args], cwd=work, check=True, text=True, env=env,
                              stdout=subprocess.PIPE, **kwargs).stdout.strip()

    pg("initdb", "-D", cluster, "-U", "upgrade", "--pwfile=/dev/stdin", "--auth=scram-sha-256",
       "--locale=C", "--encoding=UTF8", input=password + "\n")
    try:
        pg("pg_ctl", "-D", cluster, "-l", work / "postgres.log", "-o",
           f"-h 127.0.0.1 -p {port} -c unix_socket_directories=''", "-w", "start")
        env.update(PGUSER="upgrade", PGHOST="127.0.0.1", PGPORT=str(port), PGPASSWORD=password)
        pg("createdb", "pear_upgrade")
        env.update(
            DATABASE_URL=f"postgres://upgrade:{password}@127.0.0.1:{port}/pear_upgrade",
            DB_CONNECTION="postgres", APP_ENV="local", APP_KEY=secrets.token_hex(16),
            APP_URL="http://localhost", APP_DEBUG="false", SESSION_DRIVER="database",
        )

        def sql(command):
            return pg("psql", "-X", "-qAt", "-v", "ON_ERROR_STOP=1", "-d", "pear_upgrade", input=command)

        yield sql
    finally:
        if (cluster / "postmaster.pid").exists():
            pg("pg_ctl", "-D", cluster, "-m", "fast", "-w", "stop")


def snapshot(sql, tables):
    # Compare complete ordered rows without including account hashes in assertion output.
    return {
        table: hashlib.sha256(sql(f"SELECT to_jsonb(t) FROM {table} t ORDER BY to_jsonb(t)").encode()).hexdigest()
        for table in tables
    }


class UpgradeTest(unittest.TestCase):
    def test_repeated_upgrade_preserves_legacy_rows_and_approvals(self):
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("PG", "PEAR_", "APP_", "DB_", "DATABASE_", "MAIL_"))}
        env.setdefault("CARGO_BUILD_JOBS", "2")
        with tempfile.TemporaryDirectory(prefix="pear-v1-upgrade-") as tmp:
            work = Path(tmp).resolve()
            legacy, current = build(work, env)
            with postgres(work, env) as sql:
                def artisan(directory, *args, **settings):
                    return subprocess.check_output(
                        [directory / "target/debug/pear-admin-laravel", *args], cwd=directory,
                        text=True, env={**env, "APP_BASE_PATH": str(directory), **settings},
                    )

                artisan(legacy, "migrate", "--force")
                self.assertEqual(sql("SELECT count(*) FROM admin_power"), "31")
                self.assertEqual(sql("SELECT to_regclass('pear_plugin_powers') IS NULL"), "t")
                artisan(legacy, "gift", "init", PEAR_PLUGINS="giftManager")
                sql(FIXTURES)
                self.assertEqual(sql("SELECT count(*) FROM admin_power"), "36")
                self.assertEqual(sql("SELECT count(*) FROM admin_gift"), "3")
                before = snapshot(sql, TABLES)
                artisan(current, "migrate", "--force")
                self.assertEqual(before, snapshot(sql, TABLES))
                counts = sql("""
                    SELECT jsonb_object_agg(plugin_id,n) FROM (
                        SELECT plugin_id,count(power_id) n FROM pear_plugin_powers GROUP BY plugin_id
                    ) owners;
                """)
                self.assertEqual(json.loads(counts), {
                    "dict": 4, "photo": 4, "mail": 3, "monitor": 1, "log": 1, "giftManager": 4,
                })
                self.assertEqual(sql("SELECT count(*) FROM pear_plugin_powers"), "17")
                all_tables = (*TABLES, "migrations", "pear_plugin_powers")
                upgraded = snapshot(sql, all_tables)
                artisan(current, "migrate", "--force")
                self.assertEqual(upgraded, snapshot(sql, all_tables))
                self.assertIn("/system/mail/", artisan(current, "check", "auth"))
                self.assertNotIn("/system/mail/", artisan(current, "check", "auth", PEAR_DISABLED_PLUGINS="mail"))


if __name__ == "__main__":
    unittest.main()
