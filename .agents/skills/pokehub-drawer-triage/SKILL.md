---
name: pokehub-drawer-triage
description: Diagnose or verify the PokéHUB Buying and Selling drawer after a change, restart, or upgrade. Reproduce with the maintained browser and native bridge test and reconcile with the local dev log.
---

# PokéHUB drawer connection triage

1. Read the project index and [reconnection case](</home/yantor/Projects/cerebro/Cérebro/PokéAFK Hub/Planos/feat/002-atualizacao-local/evidencias/reconexao-2026-12-08/Index.md>). Verify the active package marker before analyzing source or user reports.
2. Read the corresponding window of `automacao/atividade/eventos.jsonl` locally. Compare `atualizador.reinicio` and `atualizador.aplicado` with drawer events. Report timestamps, operation and allowlisted codes. Keep account names, secrets, balances and raw payloads local.
3. Compare `extension/content.js` (visible character identity), `extension/worker.js` (native bridge and dev reporting) and `extension/drawer.js` (public toast, reconnect timer and controls). A toast can appear even if the unavailable bridge could not deliver a diagnostic to Log dev.
4. Run `node --test scripts/test-drawer-connection.cjs scripts/test-drawer-diagnostics.cjs` in the candidate checkout. Expect a quiet welcome screen and short reconnect, then an alert for a persistent failure after a visible character arrives. When inspecting the fixture visually, use `tests/fixtures/operation-toasts.html?variant=welcome` or `?variant=offline`.
5. Check positive and failing buy/sale notices and view the actual package marker before acceptance. Keep tested reproduction evidence and the regression with the delivered source. Use an isolated browser with fresh state for induced failures.

## Upgrades and release gate

- Compare the installed manifest and worker with the existing profile’s cached worker. File checksums can pass while Chrome is still running the older worker. Check the message schemas and the exact manifest entry. Do not delete the user’s Chrome cache or restart their profile for testing.
- Run `scripts/test-drawer /absolute/path/to/pokeafk-hub` for any change affecting the drawer or its dependencies. The gate exercises welcome/recovery/outage, real drawer controls, the real native host, a reused browser profile and a deliberately mixed extension version. It uses local fixtures and keeps Auto off.
- Require a pass before offering the update. The validated package is the one produced by the gated build. Record the red/green evidence and the two settings exercised.
