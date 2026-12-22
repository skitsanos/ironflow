from __future__ import annotations

import json
import os
import re
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path


REPOSITORY = Path(__file__).resolve().parents[2]
HOOKS = REPOSITORY / ".codex" / "hooks"
PROTECT_PATHS = HOOKS / "protect_paths.py"
SESSION_CONTEXT = HOOKS / "session_context.py"


def run_hook(script: Path, payload: dict[str, object]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["python3", str(script)],
        input=json.dumps(payload),
        text=True,
        capture_output=True,
        check=False,
        cwd=REPOSITORY,
    )


def patch_payload(path: str) -> dict[str, object]:
    return {
        "tool_name": "apply_patch",
        "tool_input": {"command": f"*** Begin Patch\n*** Update File: {path}\n*** End Patch\n"},
    }


class ProtectPathsTests(unittest.TestCase):
    def assert_blocked(self, path: str) -> None:
        result = run_hook(PROTECT_PATHS, patch_payload(path))
        self.assertEqual(result.returncode, 0, result.stderr)
        output = json.loads(result.stdout)
        hook = output["hookSpecificOutput"]
        self.assertEqual(hook["permissionDecision"], "deny")
        self.assertIn(path, hook["permissionDecisionReason"])

    def test_blocks_environment_and_secret_paths(self) -> None:
        for path in (".env", "config/.env.local", "secrets/token.txt", ".git/config"):
            with self.subTest(path=path):
                self.assert_blocked(path)

    def test_blocks_private_key_extensions(self) -> None:
        for path in ("server.pem", "certs/private.key", "bundle.p12", "bundle.pfx", "id_rsa", ".ssh/id_ed25519"):
            with self.subTest(path=path):
                self.assert_blocked(path)

    def test_allows_source_and_environment_template(self) -> None:
        for path in ("src/main.rs", ".env.example", "docs/security.md"):
            with self.subTest(path=path):
                result = run_hook(PROTECT_PATHS, patch_payload(path))
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout, "")

    def test_ignores_other_tool_names(self) -> None:
        payload = patch_payload(".env")
        payload["tool_name"] = "Bash"
        result = run_hook(PROTECT_PATHS, payload)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_checks_move_destinations(self) -> None:
        payload = patch_payload("src/ordinary.rs")
        payload["tool_input"] = {"command": "*** Begin Patch\n*** Update File: src/ordinary.rs\n*** Move to: .env\n*** End Patch\n"}
        result = run_hook(PROTECT_PATHS, payload)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["hookSpecificOutput"]["permissionDecision"], "deny")

    def test_malformed_patch_payload_is_denied_without_echoing_content(self) -> None:
        for tool_input in (None, [], "private payload", {}, {"command": "private payload"}):
            with self.subTest(tool_input=tool_input):
                result = run_hook(PROTECT_PATHS, {"tool_name": "apply_patch", "tool_input": tool_input})
                self.assertEqual(result.returncode, 0, result.stderr)
                output = json.loads(result.stdout)
                self.assertEqual(output["hookSpecificOutput"]["permissionDecision"], "deny")
                self.assertNotIn("private payload", result.stdout + result.stderr)

    @unittest.skipUnless(hasattr(os, "symlink"), "symlinks are unavailable")
    def test_resolves_protected_targets_without_reading_their_contents(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            try:
                (root / "alias").symlink_to(root / ".env")
                (root / "credentials").symlink_to(root / "secrets", target_is_directory=True)
            except OSError as error:
                self.skipTest(f"symlink creation is unavailable: {error}")
            for path in ("alias", "credentials/token.txt"):
                payload = patch_payload(path)
                payload["cwd"] = temporary
                result = run_hook(PROTECT_PATHS, payload)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(json.loads(result.stdout)["hookSpecificOutput"]["permissionDecision"], "deny")

    def test_accepts_absolute_and_relative_source_paths(self) -> None:
        for path in (str(REPOSITORY / "src/main.rs"), "src/../src/main.rs"):
            result = run_hook(PROTECT_PATHS, patch_payload(path))
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout, "")


class ProtectFileToolTests(unittest.TestCase):
    """Claude Code names one edited file per call instead of sending a patch."""

    def decision(self, payload: dict[str, object]) -> str | None:
        result = run_hook(PROTECT_PATHS, payload)
        self.assertEqual(result.returncode, 0, result.stderr)
        if not result.stdout:
            return None
        return json.loads(result.stdout)["hookSpecificOutput"]["permissionDecision"]

    def test_blocks_protected_files_for_every_file_tool(self) -> None:
        tools = {"Edit": "file_path", "Write": "file_path", "MultiEdit": "file_path", "NotebookEdit": "notebook_path"}
        for tool, field in tools.items():
            for path in (".env", "config/.env.local", "secrets/token.txt", ".git/config", "certs/private.key", "id_rsa"):
                for spelled in (path, str(REPOSITORY / path)):
                    with self.subTest(tool=tool, path=spelled):
                        self.assertEqual(self.decision({"tool_name": tool, "tool_input": {field: spelled}}), "deny")

    def test_allows_source_and_environment_template(self) -> None:
        for path in ("src/main.rs", ".env.example", str(REPOSITORY / "docs/security.md")):
            with self.subTest(path=path):
                self.assertIsNone(self.decision({"tool_name": "Write", "tool_input": {"file_path": path}}))

    @unittest.skipUnless(hasattr(os, "symlink"), "symlinks are unavailable")
    def test_resolves_protected_targets(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            alias = Path(temporary) / "alias"
            alias.symlink_to(Path(temporary) / ".env")
            for path in ("alias", str(alias)):
                payload = {"tool_name": "Edit", "tool_input": {"file_path": path}, "cwd": temporary}
                with self.subTest(path=path):
                    self.assertEqual(self.decision(payload), "deny")

    def test_missing_path_is_denied_without_echoing_content(self) -> None:
        for tool_input in (None, "private payload", {}, {"content": "private payload"}, {"file_path": ""}):
            with self.subTest(tool_input=tool_input):
                result = run_hook(PROTECT_PATHS, {"tool_name": "Write", "tool_input": tool_input})
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(json.loads(result.stdout)["hookSpecificOutput"]["permissionDecision"], "deny")
                self.assertNotIn("private payload", result.stdout + result.stderr)


class SessionContextTests(unittest.TestCase):
    def test_reports_secret_safe_repository_context(self) -> None:
        result = run_hook(SESSION_CONTEXT, {"cwd": str(REPOSITORY)})
        self.assertEqual(result.returncode, 0, result.stderr)
        output = json.loads(result.stdout)
        hook = output["hookSpecificOutput"]
        self.assertEqual(hook["hookEventName"], "SessionStart")
        self.assertIn("IronFlow session context", hook["additionalContext"])
        self.assertIn("docs/issues/README.md", hook["additionalContext"])
        self.assertIn("generated", hook["additionalContext"])
        self.assertNotIn(".env", hook["additionalContext"])


class ConfigurationTests(unittest.TestCase):
    def test_project_config_enables_stable_hooks(self) -> None:
        config = tomllib.loads((REPOSITORY / ".codex" / "config.toml").read_text())
        self.assertIs(config["features"]["hooks"], True)

    def test_hook_manifest_references_existing_repo_scripts(self) -> None:
        manifest = json.loads((REPOSITORY / ".codex" / "hooks.json").read_text())
        commands = [
            hook["command"]
            for groups in manifest["hooks"].values()
            for group in groups
            for hook in group["hooks"]
        ]
        self.assertTrue(commands)
        self.assertTrue(all("git rev-parse --show-toplevel" in command for command in commands))
        self.assertTrue(any("session_context.py" in command for command in commands))
        self.assertTrue(any("protect_paths.py" in command for command in commands))

    def test_claude_settings_run_the_shared_guard(self) -> None:
        # A hook command that names a missing script fails open, so run it as configured.
        settings = json.loads((REPOSITORY / ".claude" / "settings.json").read_text())
        for tool, field in (("Edit", "file_path"), ("Write", "file_path"), ("NotebookEdit", "notebook_path")):
            commands = [
                hook["command"]
                for group in settings["hooks"]["PreToolUse"]
                if re.fullmatch(group["matcher"], tool)
                for hook in group["hooks"]
            ]
            self.assertTrue(commands, tool)
            for command in commands:
                result = subprocess.run(
                    ["sh", "-c", command],
                    input=json.dumps({"tool_name": tool, "tool_input": {field: "server.pem"}}),
                    text=True,
                    capture_output=True,
                    check=False,
                    env={**os.environ, "CLAUDE_PROJECT_DIR": str(REPOSITORY)},
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn('"deny"', result.stdout)


if __name__ == "__main__":
    unittest.main()
