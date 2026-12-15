import io
import json
from http.client import IncompleteRead
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import Mock, patch
from urllib.error import HTTPError, URLError
from email.message import Message


root = Path(__file__).parents[1]
intake = runpy.run_path(str(root / "scripts/telemetry-intake.py"))
releases = runpy.run_path(str(root / "scripts/telemetry-releases.py"))
forward = runpy.run_path(str(root / "scripts/forward-telemetry.py"))
BuildAllowlist = releases["BuildAllowlist"]
STABLE_TAG = intake["STABLE_BUILD"]
DEVELOPMENT_TAG = intake["DEV_BUILD"]
LOCAL_BUILD = "dev-42-0123456789ab"
STABLE_BUILD = "v1.2.3"
DEVELOPMENT_BUILD = "dev-43-abcdef012345"


class Response(io.BytesIO):
    status = 200


def release(tag, *, draft=False, prerelease=None, assets=None):
    return {
        "tag_name": tag,
        "draft": draft,
        "prerelease": tag.startswith("dev-") if prerelease is None else prerelease,
        "assets": ([{"name": releases["LINUX_X64_ASSET"]}] if assets is None else assets),
    }


def page(items):
    return Response(json.dumps(items).encode())


class BrokenResponse:
    status = 200

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        return False

    def read(self, _limit):
        raise IncompleteRead(b"partial", 128)


class ReleaseBuildTests(unittest.TestCase):
    def test_only_forwarder_compatible_published_linux_builds_are_allowed(self):
        valid = [release(STABLE_BUILD), release(DEVELOPMENT_BUILD)]
        listed = valid + [
            release("v1.2.4", draft=True),
            release("v1.2.5", prerelease=True),
            release("dev-44-000000000000", prerelease=False),
            release("v1.2.6", assets=[{"name": "pokeafk-hub-linux-aarch64.tar.gz"}]),
            release("preview-build"),
            {"tag_name": "v1.2.7", "draft": False, "prerelease": False},
        ]
        requested = []

        def get(outgoing, timeout):
            requested.append((outgoing.full_url, timeout))
            return page(listed)

        allowlist = BuildAllowlist({LOCAL_BUILD}, STABLE_TAG, DEVELOPMENT_TAG, get, lambda: 1_000)
        self.assertIs(allowlist.refresh_if_due(), True)
        self.assertEqual(
            allowlist.snapshot(),
            {LOCAL_BUILD, STABLE_BUILD, DEVELOPMENT_BUILD},
        )
        self.assertEqual(len(requested), 1)
        self.assertTrue(requested[0][0].startswith(releases["RELEASES_API"] + "?"))
        self.assertEqual(requested[0][1], releases["REQUEST_TIMEOUT"])

        valid_by_tag = {item["tag_name"]: item for item in valid}
        for build in (STABLE_BUILD, DEVELOPMENT_BUILD):
            forward["verify_build"](
                build,
                lambda outgoing, timeout: page(valid_by_tag[build]),
            )
        with self.assertRaises(ValueError):
            forward["verify_build"](
                "v1.2.4",
                lambda outgoing, timeout: page(release("v1.2.4", draft=True)),
            )

    def test_receiver_rejects_unlisted_build_and_accepts_verified_and_local_builds(self):
        allowlist = BuildAllowlist(
            {LOCAL_BUILD}, STABLE_TAG, DEVELOPMENT_TAG,
            lambda outgoing, timeout: page([release(STABLE_BUILD)]), lambda: 1_000,
        )
        event = {"schema": 1, "code": "update_check_failed", "component": "updater",
                 "stage": "check", "platform": "linux-x86_64"}
        notify = Mock()
        with tempfile.TemporaryDirectory() as temp:
            database = Path(temp) / "events.sqlite3"
            event["build"] = "v1.2.99"
            self.assertEqual(intake["accept_raw"](database, intake["canonical_event"](event), allowlist.snapshot(), notify), 400)
            notify.assert_not_called()

            self.assertIs(allowlist.refresh_if_due(), True)
            event["build"] = STABLE_BUILD
            self.assertEqual(intake["accept_raw"](database, intake["canonical_event"](event), allowlist.snapshot(), notify), 202)
            event["build"] = LOCAL_BUILD
            self.assertEqual(intake["accept_raw"](database, intake["canonical_event"](event), allowlist.snapshot(), notify), 202)
        self.assertEqual(notify.call_count, 2)

    def test_refresh_replaces_only_after_success_and_keeps_last_verified_data_on_outage(self):
        now = [1_000]
        get = Mock(side_effect=[
            page([release(STABLE_BUILD)]),
            page([release("v1.2.4")]),
            URLError("offline"),
        ])
        allowlist = BuildAllowlist({LOCAL_BUILD}, STABLE_TAG, DEVELOPMENT_TAG, get, lambda: now[0])

        self.assertIs(allowlist.refresh_if_due(), True)
        self.assertEqual(allowlist.snapshot(), {LOCAL_BUILD, STABLE_BUILD})
        self.assertIsNone(allowlist.refresh_if_due())
        self.assertEqual(get.call_count, 1)

        now[0] += releases["REFRESH_SECONDS"] + 1
        self.assertIs(allowlist.refresh_if_due(), True)
        self.assertEqual(allowlist.snapshot(), {LOCAL_BUILD, "v1.2.4"})

        now[0] += releases["REFRESH_SECONDS"] + 1
        self.assertIs(allowlist.refresh_if_due(), False)
        self.assertEqual(allowlist.snapshot(), {LOCAL_BUILD, "v1.2.4"})

    def test_rate_limit_headers_delay_the_next_request(self):
        now = [1_000]
        headers = Message()
        headers["Retry-After"] = "25200"
        get = Mock(side_effect=HTTPError(
            releases["RELEASES_API"], 429, "rate limited", headers, io.BytesIO(),
        ))
        allowlist = BuildAllowlist({LOCAL_BUILD}, STABLE_TAG, DEVELOPMENT_TAG, get, lambda: now[0])

        self.assertIs(allowlist.refresh_if_due(), False)
        self.assertEqual(allowlist.seconds_until_check(), releases["REFRESH_SECONDS"])
        now[0] += 20_000
        self.assertIsNone(allowlist.refresh_if_due())
        get.assert_called_once()

    def test_event_path_snapshot_never_fetches_releases(self):
        get = Mock()
        allowlist = BuildAllowlist({LOCAL_BUILD}, STABLE_TAG, DEVELOPMENT_TAG, get, lambda: 1_000)
        for _ in range(10):
            self.assertEqual(allowlist.snapshot(), {LOCAL_BUILD})
        get.assert_not_called()

    def test_release_pagination_stops_at_its_bound(self):
        get = Mock(side_effect=lambda *_args, **_kwargs: page([{}]))
        with patch.dict(releases["fetch_published_builds"].__globals__, {"PAGE_SIZE": 1, "MAX_RELEASE_PAGES": 2}):
            with self.assertRaisesRegex(ValueError, "validation bound"):
                releases["fetch_published_builds"](STABLE_TAG, DEVELOPMENT_TAG, get, lambda: 1_000)
        self.assertEqual(get.call_count, 2)

    def test_malformed_api_response_preserves_verified_builds(self):
        now = [1_000]
        get = Mock(side_effect=[page([release(STABLE_BUILD)]), page({"unexpected": "shape"})])
        allowlist = BuildAllowlist({LOCAL_BUILD}, STABLE_TAG, DEVELOPMENT_TAG, get, lambda: now[0])
        self.assertIs(allowlist.refresh_if_due(), True)
        now[0] += releases["REFRESH_SECONDS"] + 1
        self.assertIs(allowlist.refresh_if_due(), False)
        self.assertEqual(allowlist.snapshot(), {LOCAL_BUILD, STABLE_BUILD})

    def test_truncated_api_response_preserves_verified_builds(self):
        now = [1_000]
        get = Mock(side_effect=[page([release(STABLE_BUILD)]), BrokenResponse()])
        allowlist = BuildAllowlist({LOCAL_BUILD}, STABLE_TAG, DEVELOPMENT_TAG, get, lambda: now[0])
        self.assertIs(allowlist.refresh_if_due(), True)
        now[0] += releases["REFRESH_SECONDS"] + 1
        self.assertIs(allowlist.refresh_if_due(), False)
        self.assertEqual(allowlist.snapshot(), {LOCAL_BUILD, STABLE_BUILD})


if __name__ == "__main__":
    unittest.main()
