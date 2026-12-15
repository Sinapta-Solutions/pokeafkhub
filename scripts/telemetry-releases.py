#!/usr/bin/env python3
"""Validate published PokéHUB release builds without event-driven requests."""

from email.utils import parsedate_to_datetime
from http.client import HTTPException
import json
import threading
import time
from urllib import error, parse, request


RELEASES_API = "https://api.github.com/repos/Sinapta-Solutions/pokeafkhub/releases"
LINUX_X64_ASSET = "pokeafk-hub-linux-x86_64.tar.gz"
PAGE_SIZE = 100
MAX_RELEASE_PAGES = 10
MAX_RESPONSE_BYTES = 2 * 1024 * 1024
REQUEST_TIMEOUT = 10
REFRESH_SECONDS = 15 * 60


class NoRedirect(request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


class RateLimited(Exception):
    def __init__(self, retry_at):
        super().__init__("GitHub release API rate limited")
        self.retry_at = retry_at


def _retry_at(headers, now):
    values = []
    retry_after = headers.get("Retry-After")
    if retry_after:
        try:
            values.append(now + max(0, int(retry_after)))
        except (ValueError, OverflowError):
            try:
                values.append(parsedate_to_datetime(retry_after).timestamp())
            except (OSError, TypeError, ValueError, OverflowError):
                pass
    try:
        reset = float(headers.get("X-RateLimit-Reset", ""))
        if reset > 0:
            values.append(reset)
    except (TypeError, ValueError, OverflowError):
        pass
    return max(values, default=now + REFRESH_SECONDS)


def _release_build(release, stable_tag, development_tag):
    if not isinstance(release, dict):
        return None
    tag = release.get("tag_name")
    if (type(tag) is not str
            or not (stable_tag.fullmatch(tag) or development_tag.fullmatch(tag))):
        return None
    development = tag.startswith("dev-")
    if (type(release.get("draft")) is not bool or release["draft"] is not False
            or type(release.get("prerelease")) is not bool
            or release["prerelease"] is not development):
        return None
    assets = release.get("assets")
    if (type(assets) is not list
            or any(not isinstance(asset, dict) or type(asset.get("name")) is not str for asset in assets)):
        return None
    if not any(asset["name"] == LINUX_X64_ASSET for asset in assets):
        return None
    return tag


def fetch_published_builds(stable_tag, development_tag, open_url=None, now=time.time):
    """Read a bounded set of official release pages and return matching build tags."""
    if open_url is None:
        open_url = request.build_opener(NoRedirect()).open
    builds = set()
    for page in range(1, MAX_RELEASE_PAGES + 1):
        url = RELEASES_API + "?" + parse.urlencode({"per_page": PAGE_SIZE, "page": page})
        outgoing = request.Request(url, headers={
            "Accept": "application/vnd.github+json",
            "User-Agent": "PokeHUB-telemetry/1",
        })
        try:
            with open_url(outgoing, timeout=REQUEST_TIMEOUT) as response:
                if getattr(response, "status", 200) != 200:
                    raise OSError("GitHub release API unavailable")
                raw = response.read(MAX_RESPONSE_BYTES + 1)
        except error.HTTPError as exc:
            headers = exc.headers or {}
            if exc.code in {403, 429}:
                retry_at = _retry_at(headers, now())
                exc.close()
                raise RateLimited(retry_at) from None
            exc.close()
            raise OSError("GitHub release API unavailable") from None
        if len(raw) > MAX_RESPONSE_BYTES:
            raise ValueError("GitHub release response too large")
        releases = json.loads(raw)
        if type(releases) is not list or len(releases) > PAGE_SIZE:
            raise ValueError("Invalid GitHub release response")
        for release in releases:
            build = _release_build(release, stable_tag, development_tag)
            if build:
                builds.add(build)
        if len(releases) < PAGE_SIZE:
            return frozenset(builds)
    raise ValueError("GitHub release list exceeded its validation bound")


class BuildAllowlist:
    def __init__(self, local_builds, stable_tag, development_tag, open_url=None, now=time.time):
        self._local = frozenset(local_builds)
        self._stable_tag = stable_tag
        self._development_tag = development_tag
        self._open_url = open_url
        self._now = now
        self._published = frozenset()
        self._next_check = 0
        self._lock = threading.Lock()

    def snapshot(self):
        with self._lock:
            return self._local | self._published

    def seconds_until_check(self):
        with self._lock:
            return min(REFRESH_SECONDS, max(0, self._next_check - self._now()))

    def refresh_if_due(self):
        now = self._now()
        with self._lock:
            if now < self._next_check:
                return None
            self._next_check = now + REFRESH_SECONDS
        try:
            published = fetch_published_builds(
                self._stable_tag, self._development_tag, self._open_url, self._now,
            )
        except RateLimited as exc:
            with self._lock:
                self._next_check = max(self._next_check, exc.retry_at)
            return False
        except (OSError, HTTPException, ValueError, TypeError, KeyError):
            return False
        with self._lock:
            self._published = published
        return True
