"""Offline integrity checks for a portable Pear reference evidence batch."""

import argparse
import hashlib
import json
import os
import re
import struct
import sys
import zlib
from datetime import datetime
from pathlib import Path, PurePosixPath
from urllib.parse import urlsplit

COMMIT = "97eda740fee635740f145757a6ced9488f9e6174"
BATCH = re.compile(r"\d{8}T\d{6}Z-97eda740-\d{3,}")
LANES = ("tracer", "inventory", "default", "plugins", "replay")
VIEWPORTS = ((1440, 900), (390, 844))
SECRET_KEYS = {"authorization", "proxyauthorization", "cookie", "setcookie", "cookies",
               "storagestate", "sessionkey", "sessionid", "sessioncookie", "password",
               "passwordhash", "secret", "secretkey", "appkey", "apikey", "accesstoken",
               "refreshtoken", "token", "dsn", "databaseurl", "rawbody", "postdata", "headers"}
SECRET_TEXT = re.compile(r"(?i)(?:\bBearer\s+[a-z0-9._~+/-]+|[a-z][a-z0-9+.-]*://[^/\s]+:[^/\s@]+@|"
                         r"(?:password|authorization|access_token|set-cookie|secret_key)\s*[=:]\s*\S+|"
                         r"(?:pbkdf2:[^\s$]+|scrypt:[0-9:]+)\$[a-z0-9]+\$[a-z0-9]+)")


class Invalid(ValueError):
    """The archive does not substantiate its evidence record."""


def require(value, message):
    if not value:
        raise Invalid(message)


def archive_root():
    default = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))
    return Path(os.environ.get("REF_ARCHIVE_ROOT", default / "pear-admin-reference/archive"))


def read_json(path):
    try:
        return json.loads(path.read_bytes())
    except (OSError, UnicodeError, ValueError) as e:
        raise Invalid(f"Cannot read JSON: {path.name}") from e


def check_public(value):
    if isinstance(value, dict):
        for key, item in value.items():
            require(re.sub(r"[^a-z0-9]", "", key.lower()) not in SECRET_KEYS,
                    "Sensitive field found in structured evidence")
            check_public(item)
    elif isinstance(value, list):
        for item in value:
            check_public(item)
    elif isinstance(value, str):
        require(not SECRET_TEXT.search(value), "Sensitive value found in structured evidence")


def relative_file(base, lane, value):
    require(isinstance(value, str) and "\\" not in value and "\x00" not in value, "Invalid file path")
    parts = value.split("/")
    require(len(parts) >= 2 and parts[0] == lane and all(p not in {"", ".", ".."} for p in parts),
            "Evidence path is outside its partition")
    file = base / PurePosixPath(value)
    require(file.resolve() == file and file.is_file(), f"Missing or linked evidence: {value}")
    return file


def png_size(data):
    require(data[:8] == b"\x89PNG\r\n\x1a\n", "Bad PNG signature")
    pos, compressed, dimensions = 8, [], None
    while pos + 12 <= len(data):
        size, = struct.unpack_from(">I", data, pos)
        tag = data[pos + 4:pos + 8]
        start, end = pos + 8, pos + 8 + size
        require(end + 4 <= len(data), "Incomplete PNG chunk")
        require(zlib.crc32(data[pos + 4:end]) == int.from_bytes(data[end:end + 4], "big"), "PNG CRC mismatch")
        if pos == 8:
            require(tag == b"IHDR" and size == 13, "Missing PNG header")
            w, h, depth, color, comp, filt, interlace = struct.unpack_from(">IIBBBBB", data, start)
            require((w, h) in VIEWPORTS and depth == 8 and color in {2, 6} and (comp, filt, interlace) == (0, 0, 0),
                    "Unexpected Chromium viewport PNG format")
            dimensions = (w, h)
            pixel_length = h * (1 + w * (3 if color == 2 else 4))
        if tag == b"IDAT":
            compressed.append(data[start:end])
        pos = end + 4
        if tag == b"IEND":
            require(size == 0 and pos == len(data) and compressed, "Incomplete PNG image")
            unpack = zlib.decompressobj()
            pixels = unpack.decompress(b"".join(compressed), pixel_length + 1)
            require(len(pixels) == pixel_length and unpack.eof and not unpack.unused_data, "Bad PNG pixels")
            return dimensions
    raise Invalid("PNG has no end record")


def check_route(value):
    require(isinstance(value, str) and value.startswith("/") and "//" not in value
            and not re.search(r"[?#\\%\s\x00-\x1f]", value)
            and not set(value.split("/")).intersection({".", ".."}), "Expected an origin-relative sanitized route")


def check_requests(rows, tracer=False):
    require(isinstance(rows, list) and rows, "No real HTTP observations")
    names = {"query_fields", "form_fields", "json_fields", "multipart_fields", "response_fields"}
    allowed = names | {"method", "path", "status", "service", "mime", "redirect_to"}
    seen = set()
    for row in rows:
        require(isinstance(row, dict) and row.keys() <= allowed, "Unexpected HTTP field")
        require(row.get("service") in {"flask", "rust"} and row.get("method") in
                {"GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"}, "Invalid HTTP method or service")
        check_route(row.get("path"))
        status = row.get("status")
        require(type(status) is int and 100 <= status <= 599, "Invalid HTTP status")
        if row.get("redirect_to") is not None:
            check_route(row["redirect_to"])
        if "mime" in row:
            require(isinstance(row["mime"], str) and re.fullmatch(r"[\w.+-]+/[\w.+-]+", row["mime"]), "Invalid MIME")
        for key in names.intersection(row):
            require(isinstance(row[key], list) and all(isinstance(v, str) and
                    re.fullmatch(r"[A-Za-z_][\w.\[\]-]{0,79}", v) for v in row[key]), "Invalid field-name summary")
        seen.add((row["service"], row["method"], row["path"], status, row.get("redirect_to")))
    if tracer:
        required = {("flask", "GET", "/system/passport/login", 200, None),
                    ("flask", "GET", "/system/passport/getCaptcha", 200, None),
                    ("rust", "GET", "/", 200, None), ("rust", "GET", "/api/version", 200, None)}
        require(required <= seen and any(row[:3] == ("flask", "GET", "/") and 300 <= row[3] < 400
                and row[4] == "/system/passport/login" for row in seen), "Missing tracer route or redirect")


def check_environment(env):
    check_public(env)
    require(isinstance(env, dict) and env.get("source", {}).get("commit") == COMMIT, "Wrong environment source")
    platforms = env.get("platform", {})
    require(all(platforms.get(key) for key in ("system", "release", "machine")), "Missing recorded OS")
    for app in ("flask", "rust"):
        u = urlsplit(env.get("urls", {}).get(app, ""))
        require(u.scheme == "http" and u.hostname in {"localhost", "127.0.0.1", "::1"} and u.port
                and u.path in {"", "/"} and not any((u.username, u.password, u.query, u.fragment)),
                "Unexpected service origin")
    browser = env.get("browser", {})
    expected = {"name": "Chromium", "version": "148.0.7778.96", "revision": "1223", "dpr": 1,
                "zoom": 1, "locale": "zh-CN", "timezone": "Asia/Shanghai", "touch_points": 0, "color_scheme": "light"}
    require(all(browser.get(k) == v for k, v in expected.items()), "Browser environment mismatch")
    ua = browser.get("user_agent", "")
    require("Chrome/" in ua and "HeadlessChrome" not in ua and "Mobile" not in ua, "Unexpected browser user agent")
    for group in ("latin", "chinese", "icon"):
        fonts = browser.get("fonts", {}).get(group, {}).get("fonts", [])
        require(fonts and all(f.get("postScriptName") and f.get("familyName") and f.get("glyphCount", 0) > 0
                              for f in fonts), f"No observed font for {group}")


def evidence(base, lane, ref, kind, viewport=None, tracer=False):
    require(isinstance(ref, dict) and ref.keys() == {"path", "sha256"}, "Expected file path and SHA-256")
    path = relative_file(base, lane, ref["path"])
    data = path.read_bytes()
    require(data and hashlib.sha256(data).hexdigest() == ref["sha256"], f"Empty or changed evidence: {path.name}")
    if kind == "image":
        require(png_size(data) == viewport, "Screenshot dimensions differ from recorded viewport")
    else:
        require(path.suffix == ".json", "Expected structured JSON evidence")
        document = read_json(path)
        check_public(document)
        if kind == "http":
            check_requests(document, tracer)
        else:
            require(isinstance(document, (dict, list)) and document, "Empty structured observation")
    return path


def case_record(base, lane, case):
    check_public(case)
    require(isinstance(case, dict) and re.fullmatch(r"[A-Za-z0-9_.:-]+", case.get("case_id", "")), "Invalid case ID")
    require(case.get("status") in {"observed", "upstream-blocked"}, "Missing observation outcome")
    require(isinstance(case.get("steps"), list) and case["steps"] and
            all(isinstance(x, str) and x.strip() for x in case["steps"]), "Missing replay steps")
    try:
        when = datetime.fromisoformat(case.get("observed_at", "").replace("Z", "+00:00"))
    except (ValueError, AttributeError) as e:
        raise Invalid("Invalid observation timestamp") from e
    require(when.tzinfo is not None, "Observation timestamp has no timezone")
    if case.get("kind") == "cli":
        require(lane in {"inventory", "plugins", "replay"} and case.get("source") and
                isinstance(case.get("evidence"), list) and case["evidence"], "Missing CLI source or evidence")
        for ref in case["evidence"]:
            evidence(base, lane, ref, "structured")
        return
    require(case.get("kind", "browser") == "browser", "Unknown observation kind")
    require(all(case.get(k) for k in ("page", "role", "fixture")) and "plugin" in case, "Missing case context")
    require(case.get("role") in {"guest", "admin", "restricted", "no-role"}, "Unknown browser role")
    legacy = lane == "tracer" and case["case_id"] == "guest-desktop"
    if legacy:
        require(case["role"] == "guest" and case["page"] == "login", "Unexpected tracer case")
    else:
        require(case.get("route_id") and case.get("expected_source") and type(case.get("write")) is bool,
                "Missing route ID, expectation source, or write classification")
    v = case.get("viewport", {})
    viewport = (v.get("width"), v.get("height"))
    require(viewport in VIEWPORTS, "Unsupported viewport")
    screenshot = evidence(base, lane, case.get("screenshot"), "image", viewport)
    evidence(base, lane, case.get("http"), "http", tracer=legacy)
    if case.get("write"):
        refresh = evidence(base, lane, case.get("refresh"), "image", viewport)
        before = evidence(base, lane, case.get("before"), "structured")
        after = evidence(base, lane, case.get("after"), "structured")
        require(screenshot != refresh and before != after, "Write requires separate captures and observations")


def verify_part(root, batch, lane):
    require(BATCH.fullmatch(batch) and lane in LANES, "Invalid batch or partition")
    base = root.resolve() / batch
    require(base.is_dir() and base.resolve() == base, "Missing or linked batch")
    marker = base / ".pear-owner.json"
    require(marker.is_file() and not marker.is_symlink() and read_json(marker) ==
            {"batch": batch, "commit": COMMIT, "kind": "evidence"}, "Batch marker mismatch")
    m = read_json(relative_file(base, lane, lane + "/manifest.json"))
    require(isinstance(m, dict) and m.keys() <= {"batch_id", "source_commit", "partition", "environment", "origins", "cases"}
            and m.get("batch_id") == batch and m.get("partition") == lane and
            m.get("source_commit") == COMMIT, "Manifest batch, partition, or source mismatch")
    check_public(m)
    cases = m.get("cases")
    require(isinstance(cases, list) and cases, "Empty manifest")
    if any(not isinstance(c, dict) or c.get("kind") != "cli" for c in cases):
        check_environment(m.get("environment"))
    seen = set()
    for case in cases:
        case_record(base, lane, case)
        require(case["case_id"] not in seen, "Duplicate case ID")
        seen.add(case["case_id"])
    return len(seen)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    part = commands.add_parser("part", help="check one archived partition")
    part.add_argument("batch")
    part.add_argument("lane", choices=LANES)
    args = parser.parse_args()
    try:
        count = verify_part(archive_root(), args.batch, args.lane)
    except (ValueError, OSError, TypeError, KeyError, AttributeError, struct.error, zlib.error) as e:
        print(f"Verification failed: {e}", file=sys.stderr)
        return 1
    print(f"{args.batch} {args.lane}: {count} verified case(s)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
