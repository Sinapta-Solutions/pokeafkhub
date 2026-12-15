import contextlib
import http.client
import io
import json
import os
from pathlib import Path
import re
import runpy
import socket
import tempfile
import threading
import unittest
from unittest.mock import Mock, patch


intake = runpy.run_path(str(Path(__file__).parents[1] / "scripts/telemetry-intake.py"))
LoopbackHTTPServer = intake["LoopbackHTTPServer"]
IntakeHandler = intake["IntakeHandler"]
EVENT = {"schema": 1, "code": "update_check_failed", "component": "updater", "stage": "check",
         "build": "dev-42-0123456789ab", "platform": "linux-x86_64"}
RAW = json.dumps(EVENT, separators=(",", ":"), sort_keys=True).encode()
REPOSITORY = "example/private-queue"
ACTOR = "fixture-intake"


class Response(io.BytesIO):
    status = 200


class ContractTests(unittest.TestCase):
    def test_every_hub_diagnostic_matches_the_receiver(self):
        source = (Path(__file__).parents[1] / "src/chrome_telemetry.rs").read_text()
        fields = re.findall(
            r'Self::\w+\s*=>\s*\{?\s*\(\s*"(\w+)"\s*,\s*"(\w+)"\s*,\s*"(\w+)"\s*,?\s*\)',
            source,
        )
        self.assertCountEqual(fields, intake["ALLOWED_ERRORS"])


class IntakeHTTPTests(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.TemporaryDirectory()
        self.database = Path(self.temp_dir.name) / "events.sqlite3"
        self.environment = patch.dict(os.environ, {"POKEHUB_TELEMETRY_DB": str(self.database)})
        self.environment.start()
        self.server = LoopbackHTTPServer(("127.0.0.1", 0), IntakeHandler)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()
        self.port = self.server.server_address[1]

    def tearDown(self):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=2)
        self.environment.stop()
        self.temp_dir.cleanup()

    def post(self, body, headers=None):
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=2)
        connection.putrequest("POST", "/v1/errors")
        for name, value in headers or (("Content-Type", "application/json"),):
            connection.putheader(name, value)
        if not headers or not any(name.lower() == "content-length" for name, _ in headers):
            connection.putheader("Content-Length", str(len(body)))
        connection.endheaders(body)
        response = connection.getresponse()
        status = response.status
        response.read()
        connection.close()
        return status

    def test_loopback_rejects_invalid_and_duplicate_fields_and_persists_valid_events(self):
        invalid = {**EVENT, "extra": True}
        self.assertEqual(self.post(json.dumps(invalid).encode()), 400)
        duplicate = RAW[:-1] + b',"schema":1}'
        self.assertEqual(self.post(duplicate), 400)
        self.assertEqual(self.post(RAW, [("Content-Type", "application/json"),
                                         ("Content-Type", "application/json")]), 400)
        self.assertEqual(self.post(RAW), 202)
        self.assertEqual(self.post(RAW), 202)

        with contextlib.closing(intake["open_database"](self.database)) as connection:
            row = connection.execute("SELECT payload, occurrences, status FROM events").fetchone()
        self.assertEqual(row, (RAW.decode(), 2, "pending"))

    def test_loopback_read_timeout_closes_a_stalled_request(self):
        with patch.dict(LoopbackHTTPServer.get_request.__globals__, {"HTTP_READ_TIMEOUT": 0.2}):
            with socket.create_connection(("127.0.0.1", self.port), timeout=2) as client:
                client.settimeout(2)
                client.sendall(b"POST /v1/errors HTTP/1.0\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n")
                response = client.recv(128)
        self.assertIn(response, (b"",))

    def test_accepts_only_sanitized_diagnostic_allowlist(self):
        diagnostics = (
            ("update_check_failed", "updater", "check"),
            ("purchase_failed", "purchase", "run"),
            ("purchase_checkout_failed", "purchase", "checkout"),
            ("purchase_receipt_unconfirmed", "purchase", "receipt"),
            ("sale_failed", "sale", "run"),
            ("sale_receipt_unconfirmed", "sale", "receipt"),
            ("update_download_failed", "updater", "download"),
            ("update_verify_failed", "updater", "verify"),
            ("update_publish_failed", "updater", "publish"),
            ("update_worker_start_failed", "updater", "worker_start"),
            ("offline_read_failed", "automation", "offline_read"),
            ("offline_write_failed", "automation", "offline_write"),
            ("summary_read_failed", "summary", "read"),
            ("summary_reset_failed", "summary", "reset"),
            ("live_account_launch_failed", "lives", "account_launch"),
            ("live_playback_load_failed", "lives", "playback_load"),
            ("live_profile_persist_failed", "lives", "profile_persist"),
            ("live_reward_timeout", "lives", "reward_check"),
        )
        self.assertTrue(set(diagnostics).issubset(intake["ALLOWED_ERRORS"]))
        for code, component, stage in diagnostics:
            event = {**EVENT, "code": code, "component": component, "stage": stage}
            with self.subTest(event=code):
                self.assertEqual(self.post(json.dumps(event).encode()), 202)
                self.assertEqual(self.post(json.dumps({**event, "account": 1}).encode()), 400)
                self.assertEqual(self.post(json.dumps({**event, "message": "dados privados"}).encode()), 400)
                self.assertEqual(self.post(json.dumps({**event, "stage": [stage]}).encode()), 400)
                self.assertEqual(self.post(json.dumps({**event, "stage": "success"}).encode()), 400)
        normal = {**EVENT, "code": "offline_default_used", "component": "automation", "stage": "offline_read"}
        self.assertEqual(self.post(json.dumps(normal).encode()), 400)
        with contextlib.closing(intake["open_database"](self.database)) as connection:
            stored = {json.loads(payload)["code"] for (payload,) in connection.execute("SELECT payload FROM events")}
        self.assertEqual(stored, {code for code, _, _ in diagnostics})


class QueueDrainTests(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.TemporaryDirectory()
        self.database = Path(self.temp_dir.name) / "events.sqlite3"
        self.assertEqual(intake["accept_raw"](self.database, RAW), 202)

    def tearDown(self):
        self.temp_dir.cleanup()

    def row(self):
        with contextlib.closing(intake["open_database"](self.database)) as connection:
            return connection.execute("SELECT status, issue_number FROM events").fetchone()

    def run_main(self, api, stderr):
        environment = {
            "POKEHUB_TELEMETRY_DB": str(self.database),
            "POKEHUB_TELEMETRY_GITHUB_TOKEN": "fixture-token",
            "POKEHUB_TELEMETRY_GITHUB_REPOSITORY": REPOSITORY,
            "POKEHUB_TELEMETRY_GITHUB_ACTOR": ACTOR,
        }
        with patch.dict(os.environ, environment), patch.dict(
                intake["main"].__globals__, {"GitHubAPI": lambda token: api, "API_BASE": "http://127.0.0.1:1"}), \
                contextlib.redirect_stderr(stderr):
            return intake["main"](["drain"])

    def test_completed_history_releases_capacity_and_keeps_occurrences(self):
        new_events = [RAW.replace(b"dev-42", f"dev-{build}".encode()) for build in (43, 44, 45)]
        accept = intake["accept_raw"]
        record_globals = intake["record_event"].__globals__
        with contextlib.closing(intake["open_database"](self.database)) as connection:
            fingerprint = connection.execute("SELECT fingerprint FROM events").fetchone()[0]
            with patch.dict(record_globals, {"MAX_EVENT_GROUPS": 2, "MAX_EVENT_OCCURRENCES": 2}):
                self.assertEqual(accept(self.database, RAW), 202)
                self.assertEqual(accept(self.database, new_events[0]), 503)
                intake["_set_status"](connection, fingerprint, "created", 17)
                self.assertEqual(accept(self.database, new_events[0]), 202)
                self.assertEqual(accept(self.database, new_events[1]), 202)
                self.assertEqual(accept(self.database, new_events[0]), 503)
                self.assertEqual(accept(self.database, RAW), 202)
                with patch.dict(record_globals, {"MAX_EVENT_OCCURRENCES": 3}):
                    self.assertEqual(accept(self.database, new_events[2]), 503)

            self.assertEqual(connection.execute(
                "SELECT occurrences, status, issue_number FROM events WHERE fingerprint = ?",
                (fingerprint,),
            ).fetchone(), (3, "created", 17))
            self.assertEqual(connection.execute(
                "SELECT SUM(occurrences) FROM events WHERE status = 'pending'"
            ).fetchone(), (2,))

    def test_creates_one_issue_after_an_absence_check(self):
        class API:
            def __init__(self):
                self.posts = 0

            def validate_target(self, repository, actor):
                self.assert_target(repository, actor)

            def assert_target(self, repository, actor):
                if (repository, actor) != (REPOSITORY, ACTOR):
                    raise AssertionError("unexpected target")

            def find_issue(self, *args):
                return intake["RECONCILE_ABSENT"]

            def create_issue(self, *args):
                self.posts += 1
                return 17

        api = API()
        self.assertEqual(intake["run_drain"](self.database, api, REPOSITORY, ACTOR), 1)
        self.assertEqual(intake["run_drain"](self.database, api, REPOSITORY, ACTOR), 0)
        self.assertEqual((api.posts, self.row()), (1, ("created", 17)))

    def test_existing_issue_and_quarantine_do_not_post(self):
        cases = (
            ("pending", 17, ("created", 17)),
            ("pending", intake["RECONCILE_CONFLICT"], ("ambiguous", None)),
            ("ambiguous", intake["RECONCILE_CONFLICT"], ("ambiguous", None)),
            ("in_flight", intake["RECONCILE_ABSENT"], ("ambiguous", None)),
            ("ambiguous", intake["RECONCILE_ABSENT"], ("ambiguous", None)),
            ("ambiguous", 17, ("created", 17)),
        )
        with contextlib.closing(intake["open_database"](self.database)) as connection:
            fingerprint = connection.execute("SELECT fingerprint FROM events").fetchone()[0]
            for status, result, expected in cases:
                with self.subTest(status=status, result=result):
                    intake["_set_status"](connection, fingerprint, status)
                    api = Mock(spec=intake["GitHubAPI"])
                    api.find_issue.return_value = result
                    self.assertEqual(intake["run_drain"](self.database, api, REPOSITORY, ACTOR),
                                     int(expected[0] == "created"))
                    self.assertEqual(intake["run_drain"](self.database, api, REPOSITORY, ACTOR), 0)
                    self.assertEqual(self.row(), expected)
                    self.assertEqual(api.find_issue.call_count, 1 if expected[0] == "created" else 2)
                    api.create_issue.assert_not_called()

    def test_outage_is_reported_and_reconciles_without_a_second_post(self):
        second = {**EVENT, "build": "dev-43-0123456789ab"}
        second_raw = json.dumps(second, separators=(",", ":"), sort_keys=True).encode()
        self.assertEqual(intake["accept_raw"](self.database, second_raw), 202)
        with contextlib.closing(intake["open_database"](self.database)) as connection:
            connection.execute("UPDATE events SET last_attempt = 1 WHERE payload = ?", (second_raw.decode(),))

        class API:
            def __init__(self):
                self.first_event_lookups = 0
                self.posts = {}

            def validate_target(self, repository, actor):
                return None

            def find_issue(self, repository, title, body, actor):
                if "dev-42" not in body:
                    return intake["RECONCILE_ABSENT"]
                self.first_event_lookups += 1
                if self.first_event_lookups == 1:
                    return intake["RECONCILE_ABSENT"]
                if self.first_event_lookups == 2:
                    raise intake["APIUnavailable"]("offline")
                return 23

            def create_issue(self, repository, title, body, actor):
                build = "dev-42" if "dev-42" in body else "dev-43"
                self.posts[build] = self.posts.get(build, 0) + 1
                if build == "dev-42":
                    raise intake["APIAmbiguous"]("connection lost after POST")
                return 29

        api = API()
        first_error = io.StringIO()
        self.assertEqual(self.run_main(api, first_error), 1)
        self.assertIn("GitHub", first_error.getvalue())
        with contextlib.closing(intake["open_database"](self.database)) as connection:
            rows = dict((payload, (status, number)) for payload, status, number in
                        connection.execute("SELECT payload, status, issue_number FROM events"))
        self.assertEqual(rows[RAW.decode()], ("ambiguous", None))
        self.assertEqual(rows[second_raw.decode()], ("created", 29))

        self.assertEqual(self.run_main(api, io.StringIO()), 0)
        self.assertEqual(api.posts, {"dev-42": 1, "dev-43": 1})
        with contextlib.closing(intake["open_database"](self.database)) as connection:
            rows = dict((payload, (status, number)) for payload, status, number in
                        connection.execute("SELECT payload, status, issue_number FROM events"))
        self.assertEqual(rows[RAW.decode()], ("created", 23))

    def test_rejected_issue_creation_is_reported_and_kept_pending(self):
        class API:
            def validate_target(self, repository, actor):
                return None

            def find_issue(self, *args):
                return intake["RECONCILE_ABSENT"]

            def create_issue(self, *args):
                raise intake["APIRejected"]("HTTP 422")

        error = io.StringIO()
        self.assertEqual(self.run_main(API(), error), 1)
        self.assertIn("rejected", error.getvalue())
        self.assertEqual(self.row(), ("pending", None))

    def test_public_app_repository_is_rejected_even_with_private_metadata(self):
        metadata = {"private": True, "full_name": intake["PUBLIC_APP_REPOSITORY"]}
        requests = []

        def opener(request, timeout):
            requests.append(request.full_url)
            response = {"login": ACTOR} if request.full_url.endswith("/user") else metadata
            return Response(json.dumps(response).encode())

        api = intake["GitHubAPI"]("fixture-token", opener=opener)
        with self.assertRaises(intake["APIUnavailable"]):
            api.validate_target(intake["PUBLIC_APP_REPOSITORY"], ACTOR)
        self.assertEqual(requests, [])


if __name__ == "__main__":
    unittest.main()
