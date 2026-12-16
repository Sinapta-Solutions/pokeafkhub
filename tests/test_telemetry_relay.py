from contextlib import closing
from http.client import IncompleteRead
import json
from pathlib import Path
import runpy
import tempfile
import unittest
from unittest.mock import Mock


queue = runpy.run_path(str(Path(__file__).parents[1] / "scripts/serve-telemetry.py"))["queue"]


class RelayTest(unittest.TestCase):
    def test_private_issue_groups_reports_and_reconciles_truncated_response(self):
        event = dict(schema=1, platform="linux-x86_64", build="dev-1-000000000000",
                     code="sale_failed", stage="run", component="sale")
        known = {event["build"]}
        raw = json.dumps(event).encode()
        with tempfile.TemporaryDirectory() as temp:
            db = Path(temp) / "errors.sqlite3"
            accept, notify = queue["accept_raw"], Mock()
            self.assertEqual(accept(db, raw, set(), notify), 400)
            self.assertEqual(accept(db, json.dumps(dict(event, extra="private")).encode(), known, notify), 400)
            notify.assert_not_called()
            self.assertFalse(db.exists())
            self.assertEqual(accept(db, raw, known, notify), 202)
            notify.assert_called_once()
            post = Mock(side_effect=IncompleteRead(b""))
            api = queue["GitHubAPI"]("fixture", opener=post)
            api.validate_target = Mock()
            api.find_issue = Mock(side_effect=["absent", "absent", 4])
            for count in (0, 1):
                self.assertEqual(queue["run_drain"](db, api, "example/private", "bot"), count)
            self.assertEqual(accept(db, raw, known, notify), 202)
            self.assertEqual(queue["run_drain"](db, api, "example/private", "bot"), 0)
            post.assert_called_once()
            with closing(queue["open_database"](db)) as con:
                self.assertEqual(con.execute("SELECT occurrences,status,issue_number FROM events").fetchall(),
                                 [(2, "created", 4)])
