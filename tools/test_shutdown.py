"""Exercise the installed CLI against a disposable cluster and a second, external client."""
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import unittest

if __package__:
    from .pear_postgres import discover
else:
    from pear_postgres import discover

ROOT = Path(__file__).resolve().parents[1]


class Shutdown(unittest.TestCase):
    def test_stop_restart_and_destroy_only_touch_the_owned_cluster(self):
        work = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="pear shutdown "))).resolve()
        cli = work / "bin/pear-admin-laravel"
        owner = work / "owner"
        client = work / "client"
        data = owner / "storage/pear-local/pgdata"
        pid = data / "postmaster.pid"
        try:
            tools = discover(ROOT, data)
        except ValueError as error:
            self.skipTest(str(error))

        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("PG", "PEAR_", "APP_", "DATABASE_", "DB_"))}
        env.update(PEAR_PG_BIN=str(tools), PATH=str(tools) + os.pathsep + env["PATH"])
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        password = secrets.token_hex(24)

        def run(*args, cwd=work, stdin="", extra_env=None):
            result = subprocess.run(args, cwd=cwd, env={**env, **(extra_env or {})}, input=stdin,
                                    text=True, capture_output=True, timeout=180)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            return result.stdout.strip()

        def sql(statement):
            return run(tools / "psql", "-XwqAt", "-h", "127.0.0.1", "-p", str(port),
                       "-U", "shutdown_user", "-d", "shutdown_db", "-v", "ON_ERROR_STOP=1", "-c", statement,
                       extra_env={"PGPASSWORD": password, "PGCONNECT_TIMEOUT": "3"})

        def assert_stopped():
            self.assertFalse(pid.exists())
            with socket.socket() as probe:
                probe.settimeout(2)
                self.assertNotEqual(probe.connect_ex(("127.0.0.1", port)), 0)

        run(ROOT / cli.name, "install", "--bin-dir", cli.parent)
        for project, mode in ((owner, "local"), (client, "external")):
            run(cli, "init", project.name, "--minimal", "--db-mode", mode, "--db-port", str(port),
                "--db-name", "shutdown_db", "--db-user", "shutdown_user", "--db-password-stdin",
                stdin=password + "\n")

        local = owner / "tools/pear-local"
        external = client / "tools/pear-local"
        try:
            run(cli, "db", cwd=owner)
            self.assertEqual(sql("SHOW data_directory"), str(data))
            sql("CREATE TABLE keep_me (id integer); INSERT INTO keep_me VALUES (42)")

            for stop, restart in ((cli, local), (local, cli)):
                initial = pid.read_bytes()
                run(stop, "stop", cwd=owner)
                self.assertEqual(pid.read_bytes(), initial)
                self.assertEqual(sql("SELECT id FROM keep_me"), "42")
                for _ in range(2):
                    run(stop, "stop", "--all", cwd=owner)
                    assert_stopped()
                run(restart, "db", cwd=owner)
                self.assertEqual(sql("SELECT id FROM keep_me"), "42")

            # v2.0.0 and v2.0.1 had no pear_services.py and ignored arguments after "stop".
            services = owner / "tools/pear_services.py"
            services.rename(work / services.name)
            launcher = local.read_bytes()
            local.write_text("#!/usr/bin/env python3\nimport sys\n"
                             "sys.exit(0 if sys.argv[1:2] == ['stop'] else 1)\n")
            run(cli, "stop", "--all", cwd=owner)
            assert_stopped()
            local.write_bytes(launcher)
            (work / services.name).rename(services)
            run(cli, "db", cwd=owner)
            self.assertEqual(sql("SELECT id FROM keep_me"), "42")

            restarted = pid.read_bytes()
            for command in (external, cli):
                self.assertIn("shutdown_db", run(command, "db", cwd=client))
                self.assertFalse((client / "storage/pear-local/pgdata").exists())
                run(command, "stop", cwd=client)
                run(command, "stop", "--all", cwd=client)
                self.assertEqual(pid.read_bytes(), restarted)
                self.assertEqual(sql("SELECT id FROM keep_me"), "42")
            run(cli, "destroy", client.name, "--yes")
            self.assertFalse(client.exists())
            self.assertEqual(pid.read_bytes(), restarted)
            self.assertEqual(sql("SELECT id FROM keep_me"), "42")

            run(cli, "destroy", owner, "--yes")
            self.assertFalse(owner.exists())
            assert_stopped()
            self.assertTrue(cli.is_file())
        finally:
            if pid.is_file():
                run(tools / "pg_ctl", "-D", data, "-m", "fast", "-w", "stop")


if __name__ == "__main__":
    unittest.main()
