#!/usr/bin/env python3
"""Private, loopback-only intake and GitHub issue drain for minimized errors."""

import argparse
import fcntl
import hashlib
import http.client
import http.server
import json
import os
import re
import socket
import sqlite3
import stat
import sys
import urllib.error
import urllib.parse
import urllib.request
from contextlib import closing
from pathlib import Path


MAX_BODY_BYTES = 512
MAX_EVENT_GROUPS = 10_000
MAX_EVENT_OCCURRENCES = 100_000
MAX_DRAIN_BATCH = 100
MAX_API_RESPONSE_BYTES = 8 * 1024 * 1024
MAX_ISSUE_PAGES = 1_000
EVENT_KEYS = {"schema", "code", "component", "stage", "build", "platform"}
ALLOWED_ERRORS = {
    ("update_check_failed", "updater", "check"),
    ("purchase_failed", "purchase", "run"),
    ("purchase_checkout_failed", "purchase", "checkout"),
    ("purchase_receipt_unconfirmed", "purchase", "receipt"),
    ("sale_failed", "sale", "run"),
    ("sale_receipt_unconfirmed", "sale", "receipt"),
    ("summary_read_failed", "summary", "read"),
    ("summary_reset_failed", "summary", "reset"),
    ("offline_read_failed", "automation", "offline_read"),
    ("offline_write_failed", "automation", "offline_write"),
    ("live_account_launch_failed", "lives", "account_launch"),
    ("live_playback_load_failed", "lives", "playback_load"),
    ("live_profile_persist_failed", "lives", "profile_persist"),
    ("live_reward_timeout", "lives", "reward_check"),
    ("update_download_failed", "updater", "download"),
    ("update_verify_failed", "updater", "verify"),
    ("update_publish_failed", "updater", "publish"),
    ("update_worker_start_failed", "updater", "worker_start"),
}
DEV_BUILD = re.compile(r"dev-(0|[1-9][0-9]*)-([0-9a-f]{12})\Z")
STABLE_BUILD = re.compile(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\Z")
GITHUB_LOGIN = re.compile(r"[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})\Z")
GITHUB_REPO = re.compile(r"[A-Za-z0-9](?:[A-Za-z0-9_.-]{0,99})\Z")
MAX_U64 = (1 << 64) - 1
API_BASE = "https://api.github.com"
PUBLIC_APP_REPOSITORY = "sinapta-solutions/pokeafkhub"
HTTP_READ_TIMEOUT = 5.0

RECONCILE_ABSENT = "absent"
RECONCILE_CONFLICT = "conflict"


class InvalidEvent(ValueError):
    pass


class PayloadTooLarge(InvalidEvent):
    pass


class IntakeFull(Exception):
    pass


class StoreUnavailable(Exception):
    pass


class APIUnavailable(Exception):
    pass


class APIAmbiguous(APIUnavailable):
    pass


class APIRejected(Exception):
    """The API returned a definitive non-success response to issue creation."""


def _no_json_constants(value):
    raise InvalidEvent("invalid JSON constant")


def _unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise InvalidEvent("duplicate JSON member")
        result[key] = value
    return result


def _validated_event(value):
    if not isinstance(value, dict) or set(value) != EVENT_KEYS:
        raise InvalidEvent("invalid event fields")
    if type(value["schema"]) is not int or value["schema"] != 1:
        raise InvalidEvent("invalid schema")
    if any(type(value[key]) is not str for key in ("code", "component", "stage", "build", "platform")):
        raise InvalidEvent("invalid event value")
    code, component, stage = (value[key] for key in ("code", "component", "stage"))
    if (code, component, stage) not in ALLOWED_ERRORS:
        raise InvalidEvent("invalid event kind")
    build = value["build"]
    dev_match = DEV_BUILD.fullmatch(build)
    stable_match = STABLE_BUILD.fullmatch(build)
    if dev_match:
        number = int(dev_match.group(1))
        if number < 1 or number > MAX_U64:
            raise InvalidEvent("invalid development build")
    elif stable_match:
        if any(int(part) > MAX_U64 for part in stable_match.groups()):
            raise InvalidEvent("invalid stable build")
    else:
        raise InvalidEvent("invalid build")
    if value["platform"] != "linux-x86_64":
        raise InvalidEvent("invalid platform")
    return {
        "schema": 1,
        "code": code,
        "component": component,
        "stage": stage,
        "build": build,
        "platform": "linux-x86_64",
    }


def parse_event(raw: bytes) -> dict:
    """Parse and strictly validate one contract event without retaining raw bytes."""
    if not isinstance(raw, bytes):
        raise InvalidEvent("event must be bytes")
    if len(raw) > MAX_BODY_BYTES:
        raise PayloadTooLarge("event too large")
    if not raw:
        raise InvalidEvent("empty event")
    try:
        value = json.loads(
            raw.decode("utf-8"),
            object_pairs_hook=_unique_object,
            parse_constant=_no_json_constants,
        )
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise InvalidEvent("invalid JSON") from exc
    return _validated_event(value)


def canonical_event(event: dict) -> bytes:
    """Return the contract event in its one stable, compact JSON representation."""
    validated = _validated_event(event)
    return json.dumps(validated, ensure_ascii=True, sort_keys=True, separators=(",", ":")).encode("ascii")


def _secure_path(path: Path) -> None:
    if not path.is_absolute():
        raise StoreUnavailable("store path must be absolute")
    parent = path.parent
    try:
        parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        parent_info = parent.lstat()
    except OSError as exc:
        raise StoreUnavailable("store directory unavailable") from exc
    if (not stat.S_ISDIR(parent_info.st_mode) or parent_info.st_uid != os.geteuid()
            or parent_info.st_mode & 0o077):
        raise StoreUnavailable("store directory is not private")
    flags = os.O_RDWR | os.O_CREAT | getattr(os, "O_NOFOLLOW", 0)
    try:
        fd = os.open(path, flags, 0o600)
        info = os.fstat(fd)
        os.close(fd)
    except OSError as exc:
        raise StoreUnavailable("store file unavailable") from exc
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o077:
        raise StoreUnavailable("store file is not private")


def open_database(path: Path) -> sqlite3.Connection:
    """Open a private local SQLite file and initialize the durable event table."""
    path = Path(path)
    _secure_path(path)
    connection = None
    try:
        connection = sqlite3.connect(str(path), timeout=0.25, isolation_level=None)
        connection.execute("PRAGMA journal_mode=DELETE")
        connection.execute("PRAGMA synchronous=FULL")
        connection.execute(
            """CREATE TABLE IF NOT EXISTS events (
                   fingerprint TEXT PRIMARY KEY,
                   payload TEXT NOT NULL,
                   occurrences INTEGER NOT NULL CHECK(occurrences > 0),
                   status TEXT NOT NULL CHECK(status IN ('pending', 'in_flight', 'ambiguous', 'created')),
                   issue_number INTEGER,
                   last_attempt INTEGER NOT NULL DEFAULT 0
               )"""
        )
        connection.execute(
            "CREATE TABLE IF NOT EXISTS metadata (name TEXT PRIMARY KEY, value INTEGER NOT NULL)"
        )
        connection.execute(
            "INSERT OR IGNORE INTO metadata(name, value) VALUES('drain_sequence', 0)"
        )
        return connection
    except (OSError, sqlite3.Error) as exc:
        if connection is not None:
            connection.close()
        raise StoreUnavailable("store unavailable") from exc


def record_event(connection: sqlite3.Connection, event: dict) -> str:
    """Group a valid event under its SHA-256 fingerprint, bounding outstanding work."""
    payload = canonical_event(event)
    fingerprint = hashlib.sha256(payload).hexdigest()
    connection.execute("BEGIN IMMEDIATE")
    try:
        row = connection.execute(
            "SELECT status FROM events WHERE fingerprint = ?", (fingerprint,)
        ).fetchone()
        if row is None or row[0] != "created":
            groups, occurrences = connection.execute(
                "SELECT COUNT(*), COALESCE(SUM(occurrences), 0) FROM events WHERE status != 'created'"
            ).fetchone()
            if occurrences >= MAX_EVENT_OCCURRENCES or (row is None and groups >= MAX_EVENT_GROUPS):
                raise IntakeFull
        if row is None:
            connection.execute(
                "INSERT INTO events(fingerprint, payload, occurrences, status) VALUES(?, ?, 1, 'pending')",
                (fingerprint, payload.decode("ascii")),
            )
        else:
            connection.execute(
                "UPDATE events SET occurrences = occurrences + 1 WHERE fingerprint = ?", (fingerprint,)
            )
        connection.commit()
    except Exception:
        connection.rollback()
        raise
    return fingerprint


def accept_raw(path: Path, raw: bytes, builds=None, notify=None) -> int:
    """Store a request and return only its generic HTTP status."""
    try:
        event = parse_event(raw)
    except PayloadTooLarge:
        return 413
    except InvalidEvent:
        return 400
    if builds is not None and event["build"] not in builds:
        return 400
    try:
        with closing(open_database(path)) as connection:
            record_event(connection, event)
        if notify is not None:
            notify()
        return 202
    except IntakeFull:
        return 503
    except (StoreUnavailable, sqlite3.Error, OSError):
        return 503


def database_path_from_env() -> Path:
    raw = os.environ.get("POKEHUB_TELEMETRY_DB")
    if not raw:
        raise StoreUnavailable("private database path is required")
    path = Path(raw)
    if not path.is_absolute():
        raise StoreUnavailable("private database path must be absolute")
    return path


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, response, code, message, headers, new_url):
        return None


class GitHubAPI:
    """Small authenticated REST client; response bodies and tokens are never logged."""

    def __init__(self, token: str, opener=None, timeout: float = 10.0):
        if not token:
            raise APIUnavailable("GitHub token is required")
        self._token = token
        self._opener = opener or urllib.request.build_opener(_NoRedirect()).open
        self._timeout = timeout

    def _request(self, method: str, path: str, payload=None):
        data = None if payload is None else json.dumps(
            payload, ensure_ascii=False, sort_keys=True, separators=(",", ":")
        ).encode("utf-8")
        headers = {
            "Accept": "application/vnd.github+json",
            "Authorization": "Bearer " + self._token,
            "User-Agent": "pokeafk-hub-private-telemetry",
            "X-GitHub-Api-Version": "2022-11-28",
        }
        if data is not None:
            headers["Content-Type"] = "application/json"
        request = urllib.request.Request(API_BASE + path, data=data, headers=headers, method=method)
        try:
            with self._opener(request, timeout=self._timeout) as response:
                status = response.status
                raw = response.read(MAX_API_RESPONSE_BYTES + 1)
        except urllib.error.HTTPError as exc:
            if method == "POST" and 400 <= exc.code < 500 and exc.code != 408:
                raise APIRejected from None
            if method == "POST":
                raise APIAmbiguous from None
            raise APIUnavailable from None
        except (urllib.error.URLError, TimeoutError, OSError, ValueError, http.client.HTTPException):
            if method == "POST":
                raise APIAmbiguous from None
            raise APIUnavailable from None
        if len(raw) > MAX_API_RESPONSE_BYTES:
            if method == "POST":
                raise APIAmbiguous
            raise APIUnavailable
        if method == "POST" and status != 201:
            if 400 <= status < 500 and status != 408:
                raise APIRejected
            raise APIAmbiguous
        if method == "GET" and status != 200:
            raise APIUnavailable
        try:
            value = json.loads(raw.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            if method == "POST":
                raise APIAmbiguous from None
            raise APIUnavailable from None
        return value

    def validate_target(self, repository: str, actor: str) -> None:
        owner, name = _repository_parts(repository)
        if not GITHUB_LOGIN.fullmatch(actor):
            raise APIUnavailable
        user = self._request("GET", "/user")
        if not isinstance(user, dict) or user.get("login") != actor:
            raise APIUnavailable
        repo = self._request("GET", f"/repos/{urllib.parse.quote(owner)}/{urllib.parse.quote(name)}")
        if (not isinstance(repo, dict) or repo.get("private") is not True
                or not isinstance(repo.get("full_name"), str)
                or repo["full_name"].casefold() != repository.casefold()):
            raise APIUnavailable

    def find_issue(self, repository: str, title: str, body: str, actor: str):
        owner, name = _repository_parts(repository)
        repo_path = f"/repos/{urllib.parse.quote(owner)}/{urllib.parse.quote(name)}/issues"
        numbers = []
        conflict = False
        for page in range(1, MAX_ISSUE_PAGES + 1):
            query = urllib.parse.urlencode({"state": "all", "per_page": 100, "page": page})
            issues = self._request("GET", repo_path + "?" + query)
            if not isinstance(issues, list):
                raise APIUnavailable
            for issue in issues:
                if not isinstance(issue, dict):
                    raise APIUnavailable
                if issue.get("title") != title or "pull_request" in issue:
                    continue
                author = issue.get("user")
                number = issue.get("number")
                if (isinstance(author, dict) and author.get("login") == actor
                        and issue.get("body") == body and type(number) is int and number > 0):
                    numbers.append(number)
                else:
                    conflict = True
            if len(issues) < 100:
                break
        else:
            raise APIUnavailable
        if conflict or len(numbers) > 1:
            return RECONCILE_CONFLICT
        if numbers:
            return numbers[0]
        return RECONCILE_ABSENT

    def create_issue(self, repository: str, title: str, body: str, actor: str) -> int:
        owner, name = _repository_parts(repository)
        issue = self._request(
            "POST",
            f"/repos/{urllib.parse.quote(owner)}/{urllib.parse.quote(name)}/issues",
            {"title": title, "body": body},
        )
        author = issue.get("user") if isinstance(issue, dict) else None
        number = issue.get("number") if isinstance(issue, dict) else None
        if (not isinstance(issue, dict) or issue.get("title") != title or issue.get("body") != body
                or not isinstance(author, dict) or author.get("login") != actor
                or type(number) is not int or number < 1 or "pull_request" in issue):
            raise APIAmbiguous
        return number


def _repository_parts(repository: str):
    if not isinstance(repository, str) or repository.count("/") != 1:
        raise APIUnavailable
    owner, name = repository.split("/")
    if not GITHUB_LOGIN.fullmatch(owner) or not GITHUB_REPO.fullmatch(name):
        raise APIUnavailable
    if repository.casefold() == PUBLIC_APP_REPOSITORY:
        raise APIUnavailable
    return owner, name


def _advance_drain_sequence(connection: sqlite3.Connection) -> int:
    connection.execute("UPDATE metadata SET value = value + 1 WHERE name = 'drain_sequence'")
    return connection.execute(
        "SELECT value FROM metadata WHERE name = 'drain_sequence'"
    ).fetchone()[0]


def _set_status(connection: sqlite3.Connection, fingerprint: str, status: str, issue_number=None):
    connection.execute("BEGIN IMMEDIATE")
    try:
        sequence = _advance_drain_sequence(connection)
        connection.execute(
            "UPDATE events SET status = ?, issue_number = ?, last_attempt = ? WHERE fingerprint = ?",
            (status, issue_number, sequence, fingerprint),
        )
        connection.commit()
    except Exception:
        connection.rollback()
        raise


def _touch_event(connection: sqlite3.Connection, fingerprint: str):
    connection.execute("BEGIN IMMEDIATE")
    try:
        sequence = _advance_drain_sequence(connection)
        connection.execute(
            "UPDATE events SET last_attempt = ? WHERE fingerprint = ?", (sequence, fingerprint)
        )
        connection.commit()
    except Exception:
        connection.rollback()
        raise


def drain_events(connection: sqlite3.Connection, api, repository: str, actor: str) -> int:
    """Drain a bounded batch, retaining every uncertain POST as non-retryable."""
    api.validate_target(repository, actor)
    rows = connection.execute(
        "SELECT fingerprint, payload, status FROM events WHERE status != 'created' "
        "ORDER BY last_attempt, fingerprint LIMIT ?", (MAX_DRAIN_BATCH,)
    ).fetchall()
    created = 0
    unavailable = False
    for fingerprint, payload, status in rows:
        title = "PokéHUB error " + fingerprint
        body = payload
        try:
            canonical = canonical_event(parse_event(body.encode("ascii")))
        except (AttributeError, UnicodeEncodeError, InvalidEvent):
            raise StoreUnavailable("stored event is invalid")
        if canonical.decode("ascii") != body or hashlib.sha256(canonical).hexdigest() != fingerprint:
            raise StoreUnavailable("stored event fingerprint mismatch")
        for attempt in range(2):
            try:
                issue_number = api.find_issue(repository, title, body, actor)
            except APIUnavailable:
                if attempt == 0:
                    _touch_event(connection, fingerprint)
                unavailable = True
                break
            if status == "pending" and issue_number == RECONCILE_ABSENT:
                _set_status(connection, fingerprint, "in_flight")
                try:
                    issue_number = api.create_issue(repository, title, body, actor)
                except APIRejected:
                    _set_status(connection, fingerprint, "pending")
                    raise APIRejected("GitHub rejected issue creation") from None
                except APIAmbiguous:
                    # An uncertain POST gets one immediate lookup without permission to post again.
                    status = "ambiguous"
                    _set_status(connection, fingerprint, status)
                    continue
            if type(issue_number) is int and issue_number > 0:
                _set_status(connection, fingerprint, "created", issue_number)
                created += 1
            else:
                _set_status(connection, fingerprint, "ambiguous")
            break
    if unavailable:
        raise APIUnavailable("GitHub issue queue unavailable during reconciliation")
    return created


def _drain_lock(path: Path):
    lock_path = Path(str(path) + ".drain.lock")
    flags = os.O_CREAT | os.O_RDWR | getattr(os, "O_NOFOLLOW", 0)
    try:
        fd = os.open(lock_path, flags, 0o600)
        info = os.fstat(fd)
        if not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o077:
            os.close(fd)
            raise StoreUnavailable("drain lock is not private")
        fcntl.flock(fd, fcntl.LOCK_EX)
        return fd
    except OSError as exc:
        raise StoreUnavailable("drain lock unavailable") from exc


def run_drain(path: Path, api, repository: str, actor: str) -> int:
    fd = _drain_lock(path)
    try:
        with closing(open_database(path)) as connection:
            return drain_events(connection, api, repository, actor)
    finally:
        fcntl.flock(fd, fcntl.LOCK_UN)
        os.close(fd)


class IntakeHandler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.0"

    def log_message(self, format, *args):
        return

    def handle_error(self, request, client_address):
        return

    def _reply(self, status: int, close=False):
        self.send_response(status)
        self.send_header("Content-Length", "0")
        if close:
            self.send_header("Connection", "close")
            self.close_connection = True
        self.end_headers()

    accept_event = staticmethod(accept_raw)

    def do_POST(self):
        if self.path != "/v1/errors":
            self._reply(404, close=True)
            return
        content_types = self.headers.get_all("Content-Type", [])
        lengths = self.headers.get_all("Content-Length", [])
        if (len(content_types) != 1 or content_types[0].split(";", 1)[0].strip().lower() != "application/json"
                or self.headers.get("Transfer-Encoding") is not None or len(lengths) != 1
                or len(lengths[0]) > 10 or not lengths[0].isascii() or not lengths[0].isdigit()):
            self._reply(400, close=True)
            return
        length = int(lengths[0])
        if length > MAX_BODY_BYTES:
            self._reply(413, close=True)
            return
        if length == 0:
            self._reply(400, close=True)
            return
        raw = self.rfile.read(length)
        if len(raw) != length:
            self._reply(400, close=True)
            return
        try:
            status = self.accept_event(database_path_from_env(), raw)
        except StoreUnavailable:
            status = 503
        self._reply(status)


class LoopbackHTTPServer(http.server.HTTPServer):
    address_family = socket.AF_INET
    request_queue_size = 16

    def get_request(self):
        request, client_address = super().get_request()
        request.settimeout(HTTP_READ_TIMEOUT)
        return request, client_address


def serve(port: int) -> None:
    database_path_from_env()
    server = LoopbackHTTPServer(("127.0.0.1", port), IntakeHandler)
    try:
        server.serve_forever()
    finally:
        server.server_close()


def _drain_from_env() -> None:
    path = database_path_from_env()
    token = os.environ.get("POKEHUB_TELEMETRY_GITHUB_TOKEN")
    repository = os.environ.get("POKEHUB_TELEMETRY_GITHUB_REPOSITORY", "")
    actor = os.environ.get("POKEHUB_TELEMETRY_GITHUB_ACTOR", "")
    _repository_parts(repository)
    if not token or not GITHUB_LOGIN.fullmatch(actor):
        raise APIUnavailable("GitHub credentials are required")
    run_drain(path, GitHubAPI(token), repository, actor)


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Private PokéHUB telemetry intake")
    commands = parser.add_subparsers(dest="command", required=True)
    serve_parser = commands.add_parser("serve")
    serve_parser.add_argument("--port", type=int, default=8787)
    commands.add_parser("drain")
    args = parser.parse_args(argv)
    if args.command == "serve":
        if not 1 <= args.port <= 65535:
            parser.error("port must be between 1 and 65535")
        try:
            serve(args.port)
        except (StoreUnavailable, OSError):
            print("telemetry intake unavailable", file=sys.stderr)
            return 1
    else:
        try:
            _drain_from_env()
        except APIRejected:
            print("telemetry drain rejected: GitHub rejected issue creation", file=sys.stderr)
            return 1
        except APIUnavailable:
            print("telemetry drain unavailable: check GitHub access and the private queue target", file=sys.stderr)
            return 1
        except (StoreUnavailable, OSError, sqlite3.Error):
            print("telemetry drain unavailable: check the private local store", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
