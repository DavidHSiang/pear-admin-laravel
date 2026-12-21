"""Record or verify the F06 login sequence on a fresh copy of the pinned Flask seed."""

import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import traceback
from types import SimpleNamespace

import flask_fixture as fixture
from flask_fixture import check
import registration


BATCH = "20261212T204225Z-97eda740-001"
REFERENCE = fixture.TOOLS.parents[1] / "docs/reference/relogin.json"
MEMBER = "f06-member"
ROLE = "f06-member-role"


def replay():
    local = fixture.TOOLS / ".local"
    run = local / "runs" / BATCH
    ctx = SimpleNamespace(batch=BATCH, run_dir=run, archive_dir=local / "archive" / BATCH)
    inventory = registration.check(ctx)
    repo = run / "upstream.git"
    fixture.verify_source(repo)
    python = fixture.generation(ctx) / "venv/bin/python"
    pristine = run / inventory["fixture_run"] / "pristine.sqlite3"
    check(pristine.resolve(strict=True) == pristine, "Unexpected seed path")
    with tempfile.TemporaryDirectory(prefix="pear-relogin-") as folder:
        scratch = Path(folder).resolve()
        archive = scratch / "source.tar"
        with archive.open("xb") as out:
            subprocess.run(["git", "--no-replace-objects", "-C", repo, "archive", fixture.COMMIT],
                           stdout=out, check=True)
        private = registration._fixture(scratch, "original", archive, [], pristine)
        check(registration._snapshot(private / "pear.sqlite3") == inventory["exchange"]["admin_init"]["after"],
              "SQLite seed differs from the registered baseline")
        result = private / "observations.json"
        process = subprocess.run([python, "-B", Path(__file__).resolve(), "_probe"],
                                 cwd=private / "source", stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                 timeout=120, env={**os.environ, "FLASK_SKIP_DOTENV": "1"})
        if process.returncode:
            error = json.loads(result.read_text()) if result.exists() else {}
            raise RuntimeError(f"Flask F06 failed at relogin.py lines {error.get('lines', [])}")
        return json.loads(result.read_text())


def success(response, message):
    check(response.status_code == 200 and response.get_json() == {"success": True, "msg": message},
          f"Expected {message}")


def login(client, name, password):
    code = secrets.token_hex(8)
    with client.session_transaction() as session:
        session["code"] = code
    response = client.post("/system/passport/login", data=dict(username=name, password=password, captcha=code))
    success(response, "登录成功")
    return response


def check_browser_session(app, admin, signed_in):
    cookies = signed_in.headers.getlist("Set-Cookie")
    session = next(c for c in cookies if c.startswith(app.config["SESSION_COOKIE_NAME"] + "="))
    check("max-age=" not in session.lower() and "expires=" not in session.lower(), "Expected a session cookie")
    check(not any(c.startswith(app.config.get("REMEMBER_COOKIE_NAME", "remember_token") + "=") for c in cookies),
          "Unexpected remember cookie")
    check(admin.get("/").status_code == 200, "Expected the signed-in workbench")
    page = admin.get("/system/passport/login")
    check(page.status_code == 302 and page.location == "/", "Expected a redirect to the workbench")
    fresh = app.test_client().get("/")
    check(fresh.status_code == 302 and fresh.location.startswith("/system/passport/login?"),
          "New client must sign in")


def create_account(admin, name, roles):
    password = secrets.token_hex(12)
    success(admin.post("/system/user/save", json=dict(username=name, password=password, roleIds=roles,
                                                      realName="授权复验", deptId="1")), "增加成功")
    return password


def save_role(client, code):
    return client.post("/system/role/save", json=dict(roleCode=code, roleName=code, sort="1",
                                                      enable="1", details="授权复验"))


def roles(admin, code):
    response = admin.get("/system/role/data", query_string={"roleCode": code})
    data = response.get_json()
    check(response.status_code == 200 and data["code"] == 0 and len(data["data"]) == data["count"]
          and all(row["code"] == code for row in data["data"]), "Unexpected role lookup")
    return data["data"]


def grant(admin, role, ids):
    success(admin.put("/system/role/saveRolePower", data=dict(roleId=role, powerIds=",".join(map(str, ids)))),
            "授权成功")


def toggle(admin, role, target, enabled):
    action = "enable" if enabled else "disable"
    if target == "role":
        success(admin.put(f"/system/role/{action}", json={"roleId": role}),
                "启动成功" if enabled else "禁用成功")
        [updated] = roles(admin, ROLE)
        check(updated["id"] == role and updated["enable"] == int(enabled), "Unexpected role status")
    else:
        success(admin.put(f"/system/power/{action}", json={"powerId": target}),
                "启用成功" if enabled else "禁用成功")


def read_grants(admin, role, ids, disabled=None):
    tree = admin.get(f"/system/role/getRolePower/{role}")
    check(tree.status_code == 200, "Cannot read role grants")
    rows = tree.get_json()["data"]
    checked = []
    for power in rows:
        if power["checkArr"] == "1":
            power_id = int(power["powerId"])
            check(power["enable"] == int(power_id != disabled), "Unexpected power status")
            checked.append(power_id)
    checked.sort()
    check(checked == ids, "Granted powers differ from selection")
    return checked


def observe(admin, client, username, code):
    profile = client.get("/system/user/center")
    check(profile.status_code == 200 and f'value="{username}"' in profile.get_data(as_text=True),
          "Unexpected account")
    menu = client.get("/system/rights/menu")
    check(menu.status_code in (200, 500), "Unexpected menu response")
    roots = None
    if menu.status_code == 200:
        roots = [dict(id=p["id"], children=[c["id"] for c in p.get("children", [])]) for p in menu.get_json()]
    page = client.get("/system/role/")
    listing = client.get("/system/role/data")
    check(page.status_code in (200, 403) and listing.status_code in (200, 403), "Unexpected role response")
    add = None
    if page.status_code == 200:
        check('id="role-table"' in page.get_data(as_text=True), "Missing role table")
        add = 'lay-event="add"' in page.get_data(as_text=True)
    if listing.status_code == 200:
        check(listing.get_json()["code"] == 0 and listing.get_json()["data"], "Missing role data")
    saved = save_role(client, code)
    body = saved.get_json()
    writes = len(roles(admin, code))
    check(saved.status_code == 200 and type(body["success"]) is bool
          and body["msg"] == ("添加角色成功" if body["success"] else "权限不足!")
          and writes == int(body["success"]), "Unexpected save outcome")
    return dict(menu=menu.status_code, roots=roots, page=page.status_code, listing=listing.status_code,
                add=add, save=saved.status_code,
                success=body["success"], message=body["msg"], writes=writes)


def probe():
    sys.path.insert(0, os.getcwd())
    from baseline_entry import app
    from applications.extensions import db

    check(not app.config["PLUGIN_ENABLE_FOLDERS"], "Plugins must be disabled")
    with app.app_context():
        db.create_all()
    powers = json.loads(fixture.SEED.read_text())["powers"]
    page = next(p for p in powers if p["code"] == "system:role:main")
    button = next(p for p in powers if p["code"] == "system:role:add")
    root = int(page["parent_id"])
    check([root, page["id"], button["id"]] == [1, 9, 27] and int(button["parent_id"]) == page["id"],
          "Unexpected seed hierarchy")
    admin, member, unassigned = app.test_client(), app.test_client(), app.test_client()
    signed_in = login(admin, "admin", "123456")
    check_browser_session(app, admin, signed_in)
    success(save_role(admin, ROLE), "添加角色成功")
    [record] = roles(admin, ROLE)
    role = record["id"]
    password = create_account(admin, MEMBER, str(role))
    grant(admin, role, [root])
    initial = read_grants(admin, role, [root])
    login(member, MEMBER, password)
    before = observe(admin, member, MEMBER, "f06-before")

    steps = []

    def compare(change, checked):
        current = observe(admin, member, MEMBER, f"f06-{len(steps):02}-current")
        success(member.post("/system/passport/logout"), "注销成功")
        check(member.get("/system/user/center").status_code == 302, "Session survived logout")
        login(member, MEMBER, password)
        fresh = observe(admin, member, MEMBER, f"f06-{len(steps):02}-fresh")
        steps.append(dict(change=change, checked=checked, current=current, fresh=fresh))

    view = [root, page["id"]]
    full = [*view, button["id"]]
    for change, ids in [("grant-page", view), ("grant-add", full), ("revoke-add", view),
                        ("revoke-page", [root]), ("restore", full)]:
        grant(admin, role, ids)
        compare(change, read_grants(admin, role, ids))
    for name, target in [("role", "role"), ("add", button["id"]), ("page", page["id"])]:
        for action, enabled in [("disable", False), ("enable", True)]:
            toggle(admin, role, target, enabled)
            disabled = target if not enabled and name != "role" else None
            compare(f"{action}-{name}", read_grants(admin, role, full, disabled))

    login(unassigned, "f06-none", create_account(admin, "f06-none", ""))
    return dict(commit=fixture.COMMIT, initial=initial, before=before, steps=steps,
                admin=observe(admin, admin, "admin", "f06-control-admin"),
                unassigned=observe(admin, unassigned, "f06-none", "f06-control-none"))


if __name__ == "__main__":
    if sys.argv[1:] == ["_probe"]:
        private = Path.cwd().parent
        check(private.name == "original" and private.parent.name.startswith("pear-relogin-"),
              "Expected a private login fixture")
        output = private / "observations.json"
        try:
            result = probe()
        except Exception as exc:
            lines = [f.lineno for f in traceback.extract_tb(exc.__traceback__) if f.filename == __file__]
            fixture.write_json(output, {"lines": lines})
            sys.exit(1)
        fixture.write_json(output, result)
        sys.exit()
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--record", action="store_true")
    mode.add_argument("--check", action="store_true")
    args = parser.parse_args()
    observed = replay()
    if args.record:
        fixture.write_json(REFERENCE, observed)
    else:
        expected = json.loads(REFERENCE.read_text())
        check(json.dumps(observed, sort_keys=True) == json.dumps(expected, sort_keys=True),
              "Flask F06 observations differ")
    print(f"Flask F06: {len(observed['steps'])} changes, {REFERENCE.name} OK")
