---
name: verify-pokehub-lives
description: Verify the installed PokéHUB Lives tab on Linux with Computer Use, including catalog refresh, playback, chat, and the drawer regression.
---

## Launch and doctor

Run the project from `/home/yantor/Projects/pokeafk-hub`. Build an in-scope local dev offer with `./build build --features dev-logs`. Run the existing `./run` if the Hub is closed. For an offer, apply it from **Atualizar e reiniciar** only when the user has authorized testing the update in their installed app. Check `readlink ~/.local/share/pokeafk-hub/hub-update/active` before and after. Use the existing selected connected account and inspect only `connected`, `busy` and `paused` in its automation status. Wait for the update supervisor if an operation is still running.

## Drive

Use the Linux Computer Use MCP with the JEV desktop fallback rules. Scope the window by the observed wlroots window ID. Start with `get_app_state`, then use a fresh cropped screenshot where AT-SPI does not expose nested controls. Convert coordinates using the returned scale. Use the actual menu, filters and channel rows. Do not open the game's bonus panels to seed the catalog.

1. Open Lives. Confirm that Twitch plus Kick equals Todas and real viewer counts appear beside the official-link icon. Wait through a game catalog refresh and confirm the list stays populated.
2. Select a Twitch live, then a Kick live. The picture must move in Ao vivo and the adjacent chat must show content for that channel. Check two observations for each. Channel selection must not create an external browser window. Keep chat send, rewards, profile and market operations outside this proof.
3. Check the isolated GTK geometry and run `scripts/test-drawer /path/to/pokeafk-hub` against the candidate. Assertions and a local fixture complement the real desktop proof.

## Evidence and cleanup

Keep cropped screenshots of the Lives body and selected platform under the FEAT 25 evidence folder in Cérebro. Exclude unrelated desktop notifications and personal data. Record the build, the exact user action, what was visible and what was not exercised. Restore the user's starting app page if appropriate. Never close their Hub or stop their game automations. Stop only processes created by the verification.
