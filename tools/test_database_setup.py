"""Exercise both database modes against one disposable loopback PostgreSQL cluster."""
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import unittest
from urllib.parse import quote

if __package__:
    from .pear_postgres import discover
else:
    from pear_postgres import discover

ROOT = Path(__file__).resolve().parents[1]


class DatabaseSetup(unittest.TestCase):
    def test_generated_local_cluster_and_external_client(self):
        work = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="pear-db-"))).resolve()
        data = work / "local-app/storage/pear-local/pgdata"
        try:
            tools = discover(ROOT, data)
        except ValueError as error:
            self.skipTest(str(error))

        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("PG", "PEAR_", "APP_", "DATABASE_", "DB_"))}
        env.update(PEAR_PG_BIN=str(tools), PATH=str(tools) + os.pathsep + env["PATH"])
        with socket.socket() as pg, socket.socket() as http:
            pg.bind(("127.0.0.1", 0))
            http.bind(("127.0.0.1", 0))
            db_port, http_port = pg.getsockname()[1], http.getsockname()[1]
        password = secrets.token_hex(16) + "@:/?#%+ $"

        def generate(name, mode, secret):
            project = work / name
            result = subprocess.run([
                ROOT / "pear-admin-laravel", "init", project, "--minimal", "--db-mode", mode,
                "--db-host", "127.0.0.1", "--db-port", str(db_port), "--db-name", "test_name",
                "--db-user", "custom_name", "--db-password-stdin", "--port", str(http_port),
            ], cwd=work, env=env, input=secret + "\n", text=True, capture_output=True, timeout=200)
            self.check_output(result, secret)
            settings = project / "storage/pear-local/settings.json"
            self.assertEqual(settings.stat().st_mode & 0o777, 0o600)
            self.assertEqual(json.loads(settings.read_bytes())["http_port"], http_port)
            return project

        def connect(project, secret, success=True):
            result = subprocess.run([project / "tools/pear-local", "db"], cwd=project, env=env,
                                    text=True, capture_output=True, timeout=90, stdin=subprocess.DEVNULL)
            self.check_output(result, secret, success)

        local = generate("local-app", "local", password)
        try:
            with socket.socket() as busy:
                busy.bind(("127.0.0.1", http_port))
                busy.listen()
                result = subprocess.run([local / "tools/pear-local", "start"], cwd=local, env=env,
                                        text=True, capture_output=True, timeout=10)
                self.check_output(result, password, success=False)
                self.assertIn(str(http_port), result.stderr)
                self.assertFalse(data.exists())
            connect(local, password)
            row = subprocess.check_output([
                tools / "psql", "-XwqAt", "-h", "127.0.0.1", "-p", str(db_port), "-U", "custom_name",
                "-d", "test_name", "-c", "SELECT current_user,current_database(),current_setting('data_directory')",
            ], cwd=work, env={**env, "PGPASSWORD": password}, text=True, timeout=10)
            self.assertEqual(row.strip(), f"custom_name|test_name|{data}")

            external = generate("external-app", "external", password)
            connect(external, password)
            self.assertFalse((external / "storage/pear-local/pgdata").exists())
            wrong = password + "-wrong"
            rejected = generate("rejected-app", "external", wrong)
            connect(rejected, wrong, success=False)
            self.assertFalse((rejected / "storage/pear-local/pgdata").exists())
        finally:
            if (data / "postmaster.pid").is_file():
                subprocess.run([tools / "pg_ctl", "-D", data, "-m", "fast", "-w", "stop"],
                               cwd=work, env=env, check=True, stdout=subprocess.DEVNULL, timeout=90)

    def check_output(self, result, secret, success=True):
        output = result.stdout + result.stderr
        for value in (secret, quote(secret, safe="")):
            self.assertFalse(value in output, "Database password was printed")
        self.assertNotIn("Traceback", output)
        self.assertEqual(result.returncode == 0, success, output)


if __name__ == "__main__":
    unittest.main()
