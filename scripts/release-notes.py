#!/usr/bin/env python3
import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def previous_commit(tag, base):
    stable = re.compile(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
    if version := stable.fullmatch(tag):
        current = tuple(map(int, version.groups()))
        previous = []
        for other in git("tag", "--merged", "HEAD").splitlines():
            match = stable.fullmatch(other)
            if match and (candidate := tuple(map(int, match.groups()))) < current:
                previous.append((candidate, other))
        if previous:
            return max(previous)[1]
    elif re.fullmatch(r"[a-f0-9]{40}", base) and set(base) != {"0"}:
        if subprocess.run(["git", "cat-file", "-e", f"{base}^{{commit}}"],
                          check=False, stderr=subprocess.DEVNULL).returncode == 0:
            return base
    return git("hash-object", "-t", "tree", "/dev/null")


def section(path):
    if path.startswith((".github/", "scripts/", "src/chrome_release", "src/chrome_update")):
        return "Atualizações do Hub", "O pacote reúne mudanças no preparo e na distribuição de versões."
    if path.startswith("extension/") or "restock" in path:
        return "Extensão e rotinas", "A versão inclui alterações nos controles ou nas rotinas dos perfis."
    if path.startswith(("src/chrome_toolbar", "runtime/brand/")):
        return "Barra do Hub", "A versão inclui mudanças nos controles ou na apresentação da barra."
    if path.startswith(("src/", "runtime/")) or path in {"build", "run", "Cargo.toml", "Cargo.lock"}:
        return "Aplicativo Linux", "A versão inclui mudanças no aplicativo ou no suporte para Linux."
    return "Documentação e manutenção", "A versão reúne mudanças de documentação ou manutenção do projeto."


def main(tag, start, output):
    base = previous_commit(tag, start)
    changes = git("diff", "--name-only", base, "HEAD").splitlines()
    sections = defaultdict(int)
    for path in changes:
        sections[section(path)] += 1
    items = []
    if not base == git("hash-object", "-t", "tree", "/dev/null"):
        for message in git("log", "--format=%B%x00", f"{base}..HEAD").split("\0"):
            title = re.search(r"^Nota-titulo: (.{1,100})$", message, re.MULTILINE)
            summary = re.search(r"^Nota-resumo: (.{1,300})$", message, re.MULTILINE)
            if title and summary:
                item = {"title": title[1], "summary": summary[1]}
                if item not in items:
                    items.append(item)
    for title, summary in sorted(sections, key=sections.get, reverse=True):
        items.append({"title": title, "summary": summary})
    if not items:
        items.append({"title": "Nova compilação", "summary": "O pacote inclui a compilação validada do Hub."})
    title = "Atualização de desenvolvimento" if tag.startswith("dev-") else "Atualização do PokéAFK Hub"
    items = items[:8]
    (output / "update-notes.json").write_text(
        json.dumps({"version": tag, "title": title, "items": items}, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    (output / "release-notes.md").write_text(
        f"## {title} · {tag}\n\n" + "".join(f"- **{item['title']}** — {item['summary']}\n" for item in items),
        encoding="utf-8",
    )


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], Path(sys.argv[3]))
