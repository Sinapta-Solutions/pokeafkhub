import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest


PROJECT = Path(__file__).parents[1]
PACKAGE = PROJECT / "scripts/package-release"
WORKFLOW = PROJECT / ".github/workflows/distribution.yml"
REPOSITORY = "Sinapta-Solutions/pokeafkhub"
ENDPOINT = "https://errors.example.test/v1/errors"
COMMIT = "0123456789abcdef" * 2 + "01234567"


FAKE_EXECUTABLE = r'''#!/usr/bin/env python3
# embedded POKEAFK_HUB_RELEASE: TAG_PLACEHOLDER
# embedded POKEAFK_TELEMETRY_URL: URL_PLACEHOLDER
import hashlib
import json
import os
from pathlib import Path
import shutil
import sys

args = sys.argv[1:]
if args[:1] == ["--telemetria"]:
    state = Path(os.environ["POKEAFK_HUB_STATE"])
    disabled = state / "telemetria-desativada"
    log = Path(os.environ["FAKE_TELEMETRY_LOG"])
    with log.open("a", encoding="utf-8") as output:
        output.write(json.dumps({
            "args": args,
            "home": os.environ["HOME"],
            "xdg": os.environ["XDG_DATA_HOME"],
            "state": str(state),
        }) + "\n")
    action = args[1]
    if action == "status":
        status = "desativado" if disabled.exists() else "ativado"
        print(f"Envio opcional de erros: {status}.")
    elif action == "ativar":
        state.mkdir(mode=0o700, parents=True, exist_ok=True)
        disabled.unlink(missing_ok=True)
        print("Envio opcional de erros: ativado.")
    elif action == "desativar":
        state.mkdir(mode=0o700, parents=True, exist_ok=True)
        disabled.touch()
        print("Envio opcional de erros: desativado.")
    else:
        sys.exit(2)
elif args[:1] == ["--stage-local"]:
    state, extension = Path(args[1]), Path(args[2])
    active = state / "hub-update/active"
    active.mkdir(parents=True)
    shutil.copy2(__file__, active / "pokeafk-hub")
    shutil.copytree(extension, active / "extension")
    (active / "bundle.json").write_text(json.dumps({
        "format": 1,
        "version": os.environ["FAKE_TAG"],
        "channel": os.environ["FAKE_CHANNEL"],
        "platform": "linux-x86_64",
    }), encoding="utf-8")
    files = ["pokeafk-hub", "bundle.json"]
    checksums = "".join(
        f"{hashlib.sha256((active / name).read_bytes()).hexdigest()}  {name}\n"
        for name in files
    )
    (active / "SHA256SUMS").write_text(checksums, encoding="ascii")
else:
    sys.exit(2)
'''


class PackageReleaseTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="pokehub-package-test-")
        self.root = Path(self.temp.name)
        self.exe = self.root / "pokeafk-hub"
        self.out = self.root / "release"
        self.fake_bin = self.root / "bin"
        self.fake_bin.mkdir()
        self.telemetry_log = self.root / "telemetry.jsonl"
        self.write_tool("ldd", "#!/bin/sh\nprintf 'fixture dependencies: ok\\n'\n")
        self.write_tool("node", "#!/bin/sh\nexit 0\n")

    def tearDown(self):
        self.temp.cleanup()

    def write_tool(self, name, source):
        path = self.fake_bin / name
        path.write_text(source, encoding="utf-8")
        path.chmod(0o700)

    def write_executable(self, tag, embedded_url):
        self.exe.write_text(
            FAKE_EXECUTABLE.replace("TAG_PLACEHOLDER", tag)
            .replace("URL_PLACEHOLDER", embedded_url),
            encoding="utf-8",
        )
        self.exe.chmod(0o700)

    def official_environment(self, channel, tag, endpoint=ENDPOINT):
        env = os.environ.copy()
        env.update({
            "PATH": f"{self.fake_bin}{os.pathsep}{env['PATH']}",
            "GITHUB_REPOSITORY": REPOSITORY,
            "GITHUB_EVENT_NAME": "push",
            "GITHUB_RUN_NUMBER": "42",
            "GITHUB_SHA": COMMIT,
            "GITHUB_REF": f"refs/heads/dev" if channel == "dev" else f"refs/tags/{tag}",
            "GITHUB_REF_TYPE": "branch" if channel == "dev" else "tag",
            "GITHUB_REF_NAME": "dev" if channel == "dev" else tag,
            "POKEAFK_HUB_RELEASE": tag,
            "POKEAFK_TELEMETRY_URL": endpoint,
            "FAKE_TAG": tag,
            "FAKE_CHANNEL": channel,
            "FAKE_TELEMETRY_LOG": str(self.telemetry_log),
        })
        return env

    def run_package(self, channel, tag, env):
        return subprocess.run(
            [str(PACKAGE), str(self.exe), tag, channel, str(self.out)],
            cwd=PROJECT,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_dev_release_checks_consent_controls_in_a_disposable_state(self):
        tag = f"dev-42-{COMMIT[:12]}"
        self.write_executable(tag, ENDPOINT)

        result = self.run_package("dev", tag, self.official_environment("dev", tag))

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.out / "pokeafk-hub-linux-x86_64.tar.gz").is_file())
        calls = [json.loads(line) for line in self.telemetry_log.read_text().splitlines()]
        self.assertEqual(
            [call["args"] for call in calls],
            [
                ["--telemetria", "status"],
                ["--telemetria", "desativar"],
                ["--telemetria", "status"],
                ["--telemetria", "ativar"],
                ["--telemetria", "status"],
            ],
        )
        self.assertEqual(len({call["state"] for call in calls}), 1)
        for call in calls:
            state = Path(call["state"])
            self.assertEqual(state.name, "state")
            self.assertEqual(state.parent.name, "telemetry")
            self.assertEqual(Path(call["home"]).parent, state.parent)
            self.assertEqual(Path(call["xdg"]).parent, state.parent)
        self.assertFalse(Path(calls[0]["state"]).parent.parent.exists())
        with tarfile.open(self.out / "pokeafk-hub-linux-x86_64.tar.gz", "r:gz") as archive:
            bundle = json.load(archive.extractfile("bundle.json"))
        self.assertEqual(bundle["version"], tag)
        self.assertEqual(bundle["channel"], "dev")

    def test_stable_release_checks_the_same_telemetry_contract(self):
        tag = "v1.2.3"
        self.write_executable(tag, ENDPOINT)

        result = self.run_package("public", tag, self.official_environment("public", tag))

        self.assertEqual(result.returncode, 0, result.stderr)
        calls = [json.loads(line) for line in self.telemetry_log.read_text().splitlines()]
        self.assertEqual(len(calls), 5)
        with tarfile.open(self.out / "pokeafk-hub-linux-x86_64.tar.gz", "r:gz") as archive:
            bundle = json.load(archive.extractfile("bundle.json"))
        self.assertEqual(bundle["version"], tag)
        self.assertEqual(bundle["channel"], "public")

    def test_stable_release_blocks_a_non_semver_tag(self):
        tag = "v1.2"
        self.write_executable(tag, ENDPOINT)
        result = self.run_package("public", tag, self.official_environment("public", tag))
        self.assertEqual(result.returncode, 1)
        self.assertIn("tag estável oficial é inválida", result.stderr)
        self.assertFalse(self.out.exists())

    def test_official_release_blocks_missing_or_malformed_endpoint_before_packaging(self):
        tag = f"dev-42-{COMMIT[:12]}"
        self.write_executable(tag, ENDPOINT)
        for endpoint in (None, "http://errors.example.test/v1/errors",
                         "https://user:private@example.test/v1/errors",
                         "https://errors.example.test/v1/errors?token=private",
                         "https://errors.example.test/v1/errors?"):
            with self.subTest(endpoint=endpoint):
                env = self.official_environment("dev", tag, endpoint or "")
                if endpoint is None:
                    env.pop("POKEAFK_TELEMETRY_URL")
                result = self.run_package("dev", tag, env)
                self.assertEqual(result.returncode, 1)
                self.assertIn("URL HTTPS válida", result.stderr)
                self.assertNotIn("private", result.stderr)
                self.assertFalse(self.out.exists())
                self.assertFalse(self.telemetry_log.exists())

    def test_official_release_blocks_a_mismatched_release_tag(self):
        tag = f"dev-41-{COMMIT[:12]}"
        self.write_executable(tag, ENDPOINT)
        result = self.run_package("dev", tag, self.official_environment("dev", tag))
        self.assertEqual(result.returncode, 1)
        self.assertIn("não corresponde ao commit", result.stderr)
        self.assertFalse(self.out.exists())

    def test_official_release_blocks_when_compile_release_does_not_match_the_tag(self):
        tag = f"dev-42-{COMMIT[:12]}"
        self.write_executable(tag, ENDPOINT)
        env = self.official_environment("dev", tag)
        env["POKEAFK_HUB_RELEASE"] = "dev-41-0123456789ab"
        result = self.run_package("dev", tag, env)
        self.assertEqual(result.returncode, 1)
        self.assertIn("versão compilada não corresponde", result.stderr)
        self.assertFalse(self.out.exists())

    def test_official_release_blocks_when_binary_does_not_contain_configured_endpoint(self):
        tag = f"dev-42-{COMMIT[:12]}"
        self.write_executable(tag, "https://old.example.test/v1/errors")
        result = self.run_package("dev", tag, self.official_environment("dev", tag))
        self.assertEqual(result.returncode, 1)
        self.assertIn("não foi incluída no executável", result.stderr)
        self.assertFalse(self.telemetry_log.exists())

    def test_pull_request_package_does_not_require_release_configuration(self):
        tag = "dev-1-0123456789ab"
        self.write_executable(tag, "")
        env = os.environ.copy()
        env.update({
            "PATH": f"{self.fake_bin}{os.pathsep}{env['PATH']}",
            "GITHUB_REPOSITORY": "contributor/fork",
            "GITHUB_EVENT_NAME": "pull_request",
            "FAKE_TAG": tag,
            "FAKE_CHANNEL": "dev",
            "FAKE_TELEMETRY_LOG": str(self.telemetry_log),
        })
        env.pop("POKEAFK_HUB_RELEASE", None)
        env.pop("POKEAFK_TELEMETRY_URL", None)

        result = self.run_package("dev", tag, env)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.out / "pokeafk-hub-linux-x86_64.tar.gz").is_file())
        self.assertFalse(self.telemetry_log.exists())

    def test_drawer_uses_the_sandboxed_browser_from_setup_chrome(self):
        workflow = WORKFLOW.read_text(encoding="utf-8")
        profile = "profile pokehub-drawer /opt/hostedtoolcache/setup-chrome/chrome/stable/x64/chrome"
        self.assertIn(profile + " flags=(unconfined) {\n            userns,", workflow)
        self.assertIn('test "$(realpath "$CHROME")" = /opt/hostedtoolcache/setup-chrome/chrome/stable/x64/chrome', workflow)
        self.assertLess(workflow.index("sudo apparmor_parser"), workflow.index("scripts/package-release"))
        self.assertIn("POKEHUB_TEST_CHROMIUM: ${{ steps.drawer-chrome.outputs.chrome-path }}", workflow)
        self.assertNotIn("--no-sandbox", workflow)
        self.assertNotIn("sysctl -w", workflow)

    def test_published_archive_requires_the_checked_webkit_runtime(self):
        workflow = WORKFLOW.read_text(encoding="utf-8")
        self.assertIn('scripts/collect-webkit "$RUNNER_TEMP/webkit-runtime"', workflow)
        self.assertIn('"$RUNNER_TEMP/release" "" "$RUNNER_TEMP/webkit-runtime"', workflow)
        packaging = PACKAGE.read_text(encoding="utf-8")
        self.assertLess(packaging.index('tar -xzf'), packaging.index('scripts/check-webkit-package "$tmp/smoke"'))
        self.assertIn('scripts/test-drawer "$tmp/smoke/pokeafk-hub"', packaging)
        publish = (PROJECT / "scripts/publish-release").read_text(encoding="utf-8")
        self.assertLess(publish.index(".format == 4"), publish.index("gh release create"))

    def test_workflow_passes_the_release_and_endpoint_into_the_compile_step(self):
        workflow = WORKFLOW.read_text(encoding="utf-8")
        self.assertIn("POKEAFK_HUB_RELEASE: ${{ steps.version.outputs.tag }}", workflow)
        self.assertIn("POKEAFK_TELEMETRY_URL: ${{ vars.POKEAFK_TELEMETRY_URL }}", workflow)


if __name__ == "__main__":
    unittest.main()
