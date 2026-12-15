#!/usr/bin/env python3
"""Receive minimized errors on loopback and drain them into private GitHub issues."""
from contextlib import closing
from pathlib import Path
import os
import runpy
import sqlite3
import sys
import threading
import time

queue = runpy.run_path(str(Path(__file__).with_name("telemetry-intake.py")))
pending = threading.Event()


def main():
    config = Path.home() / ".config/pokeafk-hub/telemetry"
    path = queue["database_path_from_env"]()
    builds = set((config / "builds").read_text().split())
    if not builds:
        raise ValueError("Missing build list")
    repo = os.environ["POKEHUB_TELEMETRY_GITHUB_REPOSITORY"]
    actor = os.environ["POKEHUB_TELEMETRY_GITHUB_ACTOR"]

    def dispatch():
        pending.set()
        while pending.wait():
            pending.clear()
            try:
                with closing(queue["open_database"](path)) as db:
                    if not db.execute("SELECT 1 FROM events WHERE status != 'created' LIMIT 1").fetchone():
                        continue
                api = queue["GitHubAPI"]((config / "issues").read_text().strip())
                queue["run_drain"](path, api, repo, actor)
                # Reconcile uncertain deliveries without repeating the original POST.
                time.sleep(60)
            except (OSError, sqlite3.Error, queue["StoreUnavailable"], queue["APIUnavailable"], queue["APIRejected"]):
                print("Private issue queue pending. Retrying in 60 seconds.", file=sys.stderr)
                time.sleep(60)
            pending.set()

    class Handler(queue["IntakeHandler"]):
        def accept_event(self, path, raw):
            return queue["accept_raw"](path, raw, builds, pending.set)

    with queue["LoopbackHTTPServer"](("127.0.0.1", 18473), Handler) as server:
        threading.Thread(target=dispatch, daemon=True).start()
        server.serve_forever()


if __name__ == "__main__":
    main()
