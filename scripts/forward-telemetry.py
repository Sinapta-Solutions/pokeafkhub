#!/usr/bin/env python3
"""Forward only canonical intake events from the authorized private queue."""
import hashlib
import hmac
from http.client import HTTPException
import json
import os
from pathlib import Path
import runpy
import sys
import time
from datetime import datetime, timedelta, timezone
from urllib import error, parse, request


def envelope(payload, queue, actor, now):
    repo = payload["repository"]
    issue = payload["issue"]
    if (
        not queue or not actor or queue.lower() == "sinapta-solutions/pokeafkhub"
        or repo["full_name"] != queue or repo["private"] is not True
        or payload["action"] != "opened" or payload["sender"]["login"] != actor
        or issue["user"]["login"] != actor or type(issue["number"]) is not int
        or issue["number"] < 1
    ):
        raise ValueError("Origem fora do contrato da fila privada.")
    created = datetime.fromisoformat(issue["created_at"])
    if not timedelta(0) <= now - created <= timedelta(hours=24):
        raise ValueError("Relato fora da janela de entrega.")
    intake = runpy.run_path(str(Path(__file__).with_name("telemetry-intake.py")))
    raw = issue["body"].encode("ascii")
    event = intake["parse_event"](raw)
    fingerprint = hashlib.sha256(raw).hexdigest()
    if raw != intake["canonical_event"](event) or issue["title"] != f"PokéHUB error {fingerprint}":
        raise ValueError("Relato não corresponde ao registro canônico.")
    return {
        "event": "pokehub.error.v1", "repository": queue, "destination": "pokehub-dev",
        "fingerprint": fingerprint, "issue": issue["number"], **event,
    }


class NoRedirect(request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def verify_build(build, open_url=None, *, local_build=None):
    # The private queue may also track one explicitly approved local dev build.
    if build.startswith("dev-") and build == local_build:
        return
    if open_url is None:
        open_url = request.build_opener(NoRedirect()).open
    url = "https://api.github.com/repos/Sinapta-Solutions/pokeafkhub/releases/tags/" + parse.quote(build, safe="")
    outgoing = request.Request(url, headers={"Accept": "application/vnd.github+json",
                                             "User-Agent": "PokeHUB-telemetry/1"})
    with open_url(outgoing, timeout=10) as response:
        release = json.loads(response.read(2 * 1024 * 1024))
    if (release["tag_name"] != build or release["draft"] is not False
            or release["prerelease"] is not build.startswith("dev-")
            or not any(asset.get("name") == "pokeafk-hub-linux-x86_64.tar.gz" for asset in release["assets"])):
        raise ValueError("Build fora do canal de distribuição.")


def deliver(url, secret, event, open_url=None, wait=time.sleep):
    target = parse.urlsplit(url)
    if (target.scheme != "https" or target.netloc != "relay.t3.codes" or target.fragment
            or not target.path.startswith("/") or not secret):
        raise ValueError("Destino SinaBot ou assinatura indisponível.")
    body = json.dumps(event, separators=(",", ":"), sort_keys=True).encode("ascii")
    signature = hmac.new(secret.encode(), body, hashlib.sha256).hexdigest()
    outgoing = request.Request(url, data=body, headers={
        "Content-Type": "application/json", "User-Agent": "PokeHUB-telemetry/1",
        "x-hub-signature-256": f"sha256={signature}",
    })
    if open_url is None:
        open_url = request.build_opener(NoRedirect()).open
    for attempt in range(3):
        try:
            with open_url(outgoing, timeout=12) as response:
                if response.status == 202:
                    outcome = response.headers.get("x-t3-hook-outcome")
                    if outcome in {"accepted", "duplicate"}:
                        return
                    if outcome is None:
                        reply = json.loads(response.read(1024))
                        delivery = reply.get("deliveryId") if isinstance(reply, dict) else None
                        if isinstance(delivery, str) and delivery.startswith("delivery:relay:"):
                            return
                raise ValueError("O receptor não aceitou o relato.")
        except error.HTTPError as exc:
            exc.close()
            if exc.code not in {429, 500, 502, 503, 504}:
                raise ValueError(f"O receptor recusou o relato (HTTP {exc.code}).") from None
        except (error.URLError, TimeoutError, HTTPException):
            pass
        if attempt < 2:
            wait(2 ** attempt)
    raise ValueError("Receptor indisponível após três tentativas.")


def main():
    try:
        queue = os.environ["POKEHUB_QUEUE_REPO"]
        if os.environ["GITHUB_EVENT_NAME"] != "issues" or os.environ["GITHUB_REPOSITORY"] != queue:
            raise ValueError("Execução fora da fila de telemetria.")
        with Path(os.environ["GITHUB_EVENT_PATH"]).open() as stream:
            payload = json.load(stream)
        event = envelope(payload, queue, os.environ["POKEHUB_INTAKE_ACTOR"], datetime.now(timezone.utc))
        verify_build(event["build"], local_build=os.environ.get("POKEHUB_LOCAL_BUILD"))
        deliver(os.environ["SINABOT_WEBHOOK_URL"], os.environ["SINABOT_WEBHOOK_SECRET"], event)
    except (ValueError, OSError, KeyError, TypeError, AttributeError):
        print("Relato não encaminhado. Confira origem, contrato e disponibilidade do receptor.", file=sys.stderr)
        return 1
    print("Entrega aceita pelo receptor. A conclusão da sessão deve ser conferida no SinaBot.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
