#!/usr/bin/env python3
"""Compare every registered Pear rule/method for six independently booted configurations."""
import argparse
import base64
from contextlib import contextmanager
import hashlib
from http.client import HTTPConnection
from http.cookies import SimpleCookie
import json
import os
from pathlib import Path
import re
import secrets
import socket
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlsplit, parse_qsl

from parity_authenticated import command, port as free_port
from registration import _fixture

HERE = Path(__file__).resolve()
ROOT = HERE.parents[2]
INVENTORY = ROOT / "docs/reference/inventory.json"
PROFILES = ("default", "helloworld", "replacePage", "realip", "giftManager", "restored")
UI404 = "抱歉，你访问的页面不存在或仍在开发中"


def run(args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def request_cases(profile):
    cases = {}
    for rule in profile["routes"]:
        path = re.sub(r"<int:[^>]+>", "1", rule["rule"])
        path = path.replace("/static/<path:filename>", "/static/system/admin/css/variables.css")
        path = path.replace("/_uploads/<setname>/<path:filename>", "/_uploads/photos/missing-parity.png")
        for method in rule["methods"]:
            cases[method, path] = rule["endpoint"]
        if "PATCH" not in rule["methods"]:
            cases["PATCH", path] = "wrong-method"
        if path != "/" and path.endswith("/"):
            cases["GET", path[:-1] + "?page=1"] = "missing-slash"
        elif path != "/" and rule["endpoint"] != "static":
            cases["GET", path + "/"] = "extra-slash"
        if "<int:" in rule["rule"]:
            cases["GET",re.sub(r"<int:[^>]+>", "noninteger", rule["rule"])] = "invalid-parameter"
    for path in ("/does-not-exist", "/hello_world/", "/hello_world/static/missing.css", "/system/gift/", "/_uploads/unknown/file.png"):
        cases.setdefault(("GET",path), "optional-or-missing")
    return [[verb,path,reason] for (verb,path),reason in sorted(cases.items())]


def outcome(method, status, headers, body):
    headers = {k.lower():v for k,v in headers}
    result = {"status":status}
    if "location" in headers:
        location = urlsplit(headers["location"])
        result["location"] = [location.path, sorted([k,v] for k,v in parse_qsl(location.query))]
    if status==200 and method=="OPTIONS":
        result["allow"] = sorted(v.strip() for v in headers.get("allow","").split(",") if v.strip())
    elif method=="HEAD":
        result["body_length"] = len(body)
    elif status == 200:
        kind = headers.get("content-type","").split(";")[0]
        result["type"] = kind
        if kind == "application/json":
            result["json"] = json.loads(body)
        if kind=="text/css":
            result["sha256"] = hashlib.sha256(body).hexdigest()
    elif status==404:
        result["pear_error_page"] = UI404.encode() in body
    return result


def flask_observe(source, cases, output):
    os.chdir(source)
    sys.path.insert(0, str(source))
    from baseline_entry import app
    client = app.test_client(use_cookies=False)
    result = []
    for verb,path,_ in json.loads(cases.read_text()):
        response = client.open(path, method=verb, data={} if verb == "POST" else None)
        result.append(outcome(verb,response.status_code,response.headers.items(),response.get_data()))
    output.write_text(json.dumps(result,ensure_ascii=False))


def http(port, method, path, cookies, headers):
    conn = HTTPConnection("127.0.0.1", port, timeout=15)
    try:
        req_headers = {**headers, "Cookie":"; ".join(k+"="+v for k,v in cookies.items())}
        conn.request(method,path,headers=req_headers)
        response = conn.getresponse()
        pairs = response.getheaders()
        for key,v in pairs:
            if key.lower()=="set-cookie":
                jar = SimpleCookie(v)
                cookies.update({k:item.value for k,item in jar.items()})
        return response.status,pairs,response.read()
    finally:
        conn.close()


@contextmanager
def serving(binary, env):
    with socket.socket() as s:
        s.bind(("127.0.0.1",0))
        port = s.getsockname()[1]
    server_env = {**env,"SERVER_PORT":str(port),"SERVER_HOST":"127.0.0.1","APP_URL":f"http://127.0.0.1:{port}"}
    proc = subprocess.Popen([binary,"serve"],cwd=ROOT,env=server_env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    try:
        for _ in range(150):
            if proc.poll() is not None: raise ValueError("Isolated Rust server exited")
            try:
                if http(port,"GET","/api/version",{}, {})[0] == 200: break
            except OSError: pass
            time.sleep(.1)
        else: raise TimeoutError("Isolated Rust server readiness")
        yield port
    finally:
        proc.terminate()
        proc.wait(timeout=15)


def normalize(rule):
    return re.sub(r"<int:[^>]+>|\{[^}]+\}", "<int>", rule.rstrip("/") or "/")


def cli(binary,env,*args):
    return run([binary,*args],env=env,cwd=ROOT,capture_output=True,text=True).stdout


def compare_cli(profile, inv, binary, env):
    source = inv["profiles"][profile]
    rows = inv["routes"] + [row for row in inv["plugin_declarations"] if row["plugin"]==profile]
    expected = {(normalize(row["rule"]),m) for row in rows for m in row["methods"]}
    routes = json.loads(cli(binary,env,"route:list","--json"))
    actual = {(normalize(row["uri"]),m) for row in routes if row["uri"] == "/" or row["uri"].startswith(("/hello_world","/system/"))
              for m in row["methods"] if m not in {"HEAD","OPTIONS"}}
    if expected!=actual: raise ValueError((profile,"route:list",expected-actual,actual-expected))
    auth = cli(binary,env,"check","auth")
    checks = {tuple(line.split()) for line in auth.splitlines() if re.match("^(GET|POST|DELETE|PUT) ",line)}
    for row in rows:
        code = next((re.search(r"""authorize\(['"]([^'"]+)""", d)[1] for d in row["decorators"] if d.startswith("authorize(")), "N/A")
        login = "Yes" if code != "N/A" or "login_required" in row["decorators"] else "No"
        for method in row["methods"]:
            if (method,row["rule"],login,code) not in checks:
                raise ValueError((profile,"check auth",method,row["rule"],login,code))
    for group in ("admin","check","gift"):
        if group in source["app_cli"]:
            help_text = cli(binary,env,group,"--help")
            for command in source["app_cli"][group]:
                assert re.search(r"^\s{2}"+re.escape(command)+r"\s",help_text,re.M),(profile,group,command)
        elif group=="gift":
            assert subprocess.run([binary,group,"--help"],env=env,cwd=ROOT,capture_output=True).returncode != 0
    assert cli(binary,env,"migrate","--help")
    return len(expected), len(source["routes"])


def verify_assets(inv):
    assets = [r for r in inv["resources"] if r["kind"]=="static" or r["path"].startswith("static/")]
    for asset in assets:
        path = ROOT/"public"/asset["path"]
        # V2 moved the three static menu snapshots out of the public tree.
        if (path.parent == ROOT/"public/static/system/admin/data" and not path.exists()
                and path.name in {"dataMenu.json", "menu.json", "power.json"}):
            path = INVENTORY.parent/"legacy"/path.name
        data = path.read_bytes()
        assert hashlib.sha1(f"blob {len(data)}\0".encode()+data).hexdigest()==asset["blob"],asset["path"]
    return len(assets)


@contextmanager
def route_environment(work):
    # As with the authenticated comparison, never migrate the user's configured database.
    bindir = os.environ.get("REF_PG_BIN") or os.environ.get("PEAR_PG_BIN")
    pg = Path(bindir) if bindir else next((ROOT/"target/reference-tools").glob("postgresql-18*/bin"), None)
    if not pg:
        raise RuntimeError("Set REF_PG_BIN to the PostgreSQL 18 server bin directory")
    log, data = work/"setup.log", work/"pg"
    port, password = free_port(), secrets.token_hex(24)
    command([pg/"initdb", "-D", data, "-U", "visual", "--pwfile=/dev/stdin", "--auth=scram-sha-256",
             "--locale=C", "--encoding=UTF8"], log, input=(password+"\n").encode())
    command([pg/"pg_ctl", "-D", data, "-l", work/"pg.log", "-o",
             f"-h 127.0.0.1 -p {port} -c unix_socket_directories=''", "-w", "start"], log)
    try:
        command([pg/"createdb", "-h", "127.0.0.1", "-p", str(port), "-U", "visual", "pear_test_route_parity"],
                log, env={**os.environ, "PGPASSWORD":password})
        yield {**os.environ, "APP_KEY":"base64:"+base64.b64encode(secrets.token_bytes(32)).decode(),
               "DATABASE_URL":f"postgres://visual:{password}@127.0.0.1:{port}/pear_test_route_parity",
               "DB_CONNECTION":"postgres", "INERTIA_SSR":"false", "APP_ENV":"testing", "APP_DEBUG":"false",
               "SESSION_DRIVER":"memory", "CACHE_STORE":"memory", "MAIL_MAILER":"log",
               "PEAR_TEST_DEFAULTS":"true", "PEAR_DISABLED_PLUGINS":""}
    finally:
        command([pg/"pg_ctl", "-D", data, "-m", "fast", "-w", "stop"], log)


def compare(args):
    inv = json.loads(INVENTORY.read_text())
    binary = args.binary.resolve()
    args.output.parent.mkdir(parents=True,exist_ok=True)
    report = {"commit":inv["source_commit"],"static_files":verify_assets(inv),"profiles":{}}
    mismatches = []
    with tempfile.TemporaryDirectory(prefix="pear-route-parity-") as work, route_environment(Path(work).resolve()) as env:
        work = Path(work).resolve()
        archive = work/"source.tar"
        sha = run(["git","--no-replace-objects","-C",args.upstream,"rev-parse","HEAD"],capture_output=True,text=True).stdout.strip()
        if sha != inv["source_commit"]: raise ValueError("The upstream checkout differs from inventory.json")
        run(["git","--no-replace-objects","-C",args.upstream,"archive","-o",archive,sha])
        cli(binary,env,"migrate","--force")
        for profile in PROFILES:
            enabled = [] if profile in ("default","restored") else [profile]
            prof_env = {**env,"PEAR_PLUGINS":",".join(enabled)}
            count, registered = compare_cli(profile,inv,binary,prof_env)
            cases = request_cases(inv["profiles"][profile])
            with tempfile.TemporaryDirectory(dir=work) as case_dir:
                case_dir = Path(case_dir)
                fixture = _fixture(case_dir,profile,archive,enabled,args.seed_db)
                source = fixture/"source"
                refs = fixture/"ref.json"
                requests = fixture/"cases.json"
                requests.write_text(json.dumps(cases))
                run([args.flask_python,HERE,"--worker",source,requests,refs],cwd=ROOT,
                    stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
                reference = json.loads(refs.read_text())
            with serving(binary,prof_env) as port:
                cookies = {}
                status,_,html=http(port,"GET","/system/passport/login",cookies,{})
                if status!=200: raise ValueError("Cannot start Pear browser session")
                token = re.search(rb'<meta\s+name="csrf-token"\s+content="([^"]+)"',html)
                if not token: raise ValueError("Cannot find login page CSRF token")
                headers = {"X-CSRF-TOKEN":token[1].decode(),"Origin":f"http://127.0.0.1:{port}"}
                results = []
                for case,expected in zip(cases,reference,strict=True):
                    verb,path,reason = case
                    actual = outcome(verb,*http(port,verb,path,cookies,headers))
                    results.append({"method":verb,"path":path,"case":reason,"flask":expected,"rust":actual})
                    if actual!=expected: mismatches.append((profile,verb,path,expected,actual))
                report["profiles"][profile] = {"business_methods":count,"registered_flask":registered,"cases":results}
            print(f"{profile}: {count} business methods; {len(cases)} HTTP comparisons",flush=True)
    args.output.write_text(json.dumps(report,ensure_ascii=False,indent=2)+"\n")
    for mismatch in mismatches[:24]: print("DIFF",*mismatch,file=sys.stderr)
    if mismatches: raise SystemExit(f"{len(mismatches)} differences. Report: {args.output}")


def main():
    if sys.argv[1:2]==["--worker"]:
        flask_observe(*(Path(p) for p in sys.argv[2:]))
        return
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream",type=Path,required=True)
    parser.add_argument("--flask-python",type=Path,required=True)
    parser.add_argument("--seed-db",type=Path,required=True)
    parser.add_argument("--binary",type=Path,default=ROOT/"target/debug/pear-admin-laravel")
    parser.add_argument("--output",type=Path,required=True)
    compare(parser.parse_args())


if __name__=="__main__": main()
