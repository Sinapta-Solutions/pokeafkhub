import hashlib
import hmac
import io
import json
from datetime import datetime, timedelta, timezone
from pathlib import Path
import runpy
import unittest
from urllib.error import HTTPError, URLError


forward = runpy.run_path(str(Path(__file__).parents[1] / "scripts/forward-telemetry.py"))
envelope, deliver = forward["envelope"], forward["deliver"]
QUEUE = "example/private-queue"
ACTOR = "fixture-intake"
NOW = datetime(2026, 12, 7, tzinfo=timezone.utc)
EVENT = {"schema": 1, "code": "update_check_failed", "component": "updater", "stage": "check",
         "build": "dev-42-0123456789ab", "platform": "linux-x86_64"}
RAW = json.dumps(EVENT, separators=(",", ":"), sort_keys=True)
FINGERPRINT = hashlib.sha256(RAW.encode()).hexdigest()
URL = "https://relay.t3.codes/example"


class Reply(io.BytesIO):
    status = 202

    def __init__(self, outcome=None):
        super().__init__(b'{"deliveryId":"delivery:relay:fixture"}')
        self.headers = {} if outcome is None else {"x-t3-hook-outcome": outcome}


class ForwardTelemetryTests(unittest.TestCase):
    def payload(self):
        return {
            "action": "opened", "repository": {"private": True, "full_name": QUEUE},
            "sender": {"login": ACTOR}, "issue": {
                "number": 7, "user": {"login": ACTOR}, "title": f"PokéHUB error {FINGERPRINT}",
                "body": RAW, "created_at": NOW.isoformat(), "html_url": "must not appear",
            },
        }

    def test_only_the_canonical_report_is_forwarded(self):
        event = envelope(self.payload(), QUEUE, ACTOR, NOW)
        self.assertEqual(event, {"event": "pokehub.error.v1", "repository": QUEUE,
                                "destination": "pokehub-dev", "fingerprint": FINGERPRINT,
                                "issue": 7, **EVENT})
        invalid = self.payload()
        invalid["repository"]["private"] = False
        with self.assertRaises(ValueError):
            envelope(invalid, QUEUE, ACTOR, NOW)
        invalid = self.payload()
        invalid["issue"]["body"] = RAW + "\n"
        with self.assertRaises(ValueError):
            envelope(invalid, QUEUE, ACTOR, NOW)
        with self.assertRaises(ValueError):
            envelope(self.payload(), QUEUE, ACTOR, NOW + timedelta(days=2))

    def test_temporary_outage_retries_the_same_signed_bytes(self):
        sent = []
        delays = []

        def open_fixture(outgoing, timeout):
            sent.append((outgoing.data, outgoing.get_header("X-hub-signature-256")))
            if len(sent) == 1:
                raise URLError("offline")
            if len(sent) == 2:
                raise HTTPError(URL, 503, "offline", None, io.BytesIO())
            return Reply()

        event = envelope(self.payload(), QUEUE, ACTOR, NOW)
        deliver(URL, "fixture", event, open_fixture, delays.append)
        body, signature = sent[0]
        self.assertEqual(delays, [1, 2])
        self.assertEqual(sent, [sent[0]] * 3)
        self.assertEqual(json.loads(body), event)
        self.assertEqual(signature, "sha256=" + hmac.new(b"fixture", body, hashlib.sha256).hexdigest())

    def test_filtered_is_not_a_successful_delivery(self):
        with self.assertRaisesRegex(ValueError, "não aceitou"):
            deliver(URL, "fixture", {}, lambda *a, **kw: Reply("filtered"), self.fail)

    def test_only_a_published_application_build_reaches_the_receiver(self):
        release = {"tag_name": EVENT["build"], "draft": False, "prerelease": True,
                   "assets": [{"name": "pokeafk-hub-linux-x86_64.tar.gz"}]}

        def load_release(outgoing, timeout):
            self.assertEqual(outgoing.full_url,
                             "https://api.github.com/repos/Sinapta-Solutions/pokeafkhub/releases/tags/" + EVENT["build"])
            return io.BytesIO(json.dumps(release).encode())

        forward["verify_build"](EVENT["build"], load_release)
        release["draft"] = True
        with self.assertRaises(ValueError):
            forward["verify_build"](EVENT["build"], load_release)


if __name__ == "__main__":
    unittest.main()
