import json
import re
import unittest
from pathlib import Path

from cgbench import arms, isolation
from cgbench.transcript import Call, Transcript

SETUP = Path(__file__).resolve().parents[2] / "docs" / "setup.md"
BINARY = Path("/b/codeglance")
CODEGLANCE_TOOLS = ["mcp__codeglance__find_symbol"]


def init(tools=("Read",), servers=(), sandbox=True, **extra):
    return {"tools": list(tools), "mcp_servers": list(servers), "sandbox_enabled": sandbox,
            "plugins": [{"name": "verbs", "path": "builtin"}], **extra}


def hook(event):
    return {"subtype": "hook_started", "hook_event": event}


ON_INIT = init(tools=["Read", *CODEGLANCE_TOOLS], servers=[{"name": "codeglance", "status": "connected"}])
ON_HOOKS = [hook("SessionStart"), hook("PreToolUse")]


class Off(unittest.TestCase):
    def test_clean(self):
        calls = [Call("1", "Bash", {}, 0, False, 0, result="/repos/codeglance-bench-repos/.deps/x")]
        self.assertEqual(isolation.problems(Transcript(init=init(), calls=calls), "off"), [])

    def test_each_problem(self):
        t = Transcript(init=init(tools=["Read", *CODEGLANCE_TOOLS], servers=[{"name": "x", "status": "connected"}]),
                       hooks=[hook("PreToolUse")], texts=["I will use CodeGlance"])
        found = isolation.problems(t, "off")
        self.assertEqual(len(found), 4, found)

    def test_mention_in_a_result(self):
        calls = [Call("1", "Bash", {}, 0, False, 0, result="/opt/homebrew/bin/codeglance")]
        self.assertEqual(isolation.problems(Transcript(init=init(), calls=calls), "off"),
                         ["off arm's transcript names codeglance"])


class On(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(isolation.problems(Transcript(init=ON_INIT, hooks=ON_HOOKS), "on"), [])

    def test_hook_event_fallbacks(self):
        hooks = [{"hook_event_name": "SessionStart"}, {"hook_name": "PreToolUse:Read"}]
        self.assertEqual(isolation.problems(Transcript(init=ON_INIT, hooks=hooks), "on"), [])

    def test_each_problem(self):
        t = Transcript(init=init(servers=[{"name": "codeglance", "status": "failed"}]), hooks=[hook("SessionStart"), {}])
        found = isolation.problems(t, "on")
        self.assertEqual(found, ["on arm's codeglance server is 'failed'", "on arm has no codeglance tool",
                                 "on arm's hooks never ran for ['PreToolUse']",
                                 "on arm ran hooks codeglance has none for: ['']"])

    def test_a_foreign_hook(self):
        hooks = [*ON_HOOKS, hook("PostToolUse"), hook("Stop"), hook("Notification")]
        self.assertEqual(isolation.problems(Transcript(init=ON_INIT, hooks=hooks), "on"),
                         ["on arm ran hooks codeglance has none for: ['Notification', 'Stop']"])


class Common(unittest.TestCase):
    def test_no_init(self):
        self.assertEqual(isolation.problems(Transcript(), "on"), ["no init event"])

    def test_each_problem(self):
        bad = init(tools=["Read", "WebSearch"], sandbox=None, skills=["s"], slash_commands=["c"],
                   plugins=[{"name": "p", "path": "/x"}, {"name": "verbs", "path": "builtin"}])
        found = isolation.problems(Transcript(init=bad), "off")
        self.assertEqual(found, ["sandbox is not enabled", "skills loaded: ['s']", "commands loaded: ['c']",
                                 "plugins loaded: ['p']", "disallowed tools offered: ['WebSearch']"])

    def test_sandbox_must_be_true_not_truthy(self):
        self.assertIn("sandbox is not enabled", isolation.problems(Transcript(init=init(sandbox="yes")), "off"))


class Arms(unittest.TestCase):
    def test_hooks_match_the_documented_install(self):
        text = SETUP.read_text()
        block = re.search(r"```json\n(\{\n  \"hooks\".*?)\n```", text, re.S).group(1)
        documented = json.loads(block.replace("codeglance hook", f"{BINARY} hook"))["hooks"]
        self.assertEqual(arms.hooks(BINARY), documented)

    def test_off_settings(self):
        settings = arms.settings("off", BINARY)
        self.assertNotIn("hooks", settings)
        self.assertNotIn("mcp__codeglance", settings["permissions"]["allow"])
        self.assertIn("Read(~/.claude/**)", settings["permissions"]["deny"])
        self.assertTrue(settings["sandbox"]["enabled"])
        self.assertEqual(settings["sandbox"]["network"]["allowedDomains"], [])
        self.assertFalse(settings["sandbox"]["allowUnsandboxedCommands"])
        self.assertEqual(arms.mcp_config("off", BINARY), {"mcpServers": {}})

    def test_on_settings_differ_only_in_codeglance(self):
        on, off = arms.settings("on", BINARY), arms.settings("off", BINARY)
        self.assertEqual(set(on) - set(off), {"hooks"})
        self.assertEqual(set(on["permissions"]["allow"]) - set(off["permissions"]["allow"]), {"mcp__codeglance"})
        self.assertEqual({k: v for k, v in on.items() if k not in ("hooks", "permissions")},
                         {k: v for k, v in off.items() if k != "permissions"})
        self.assertEqual(arms.mcp_config("on", BINARY)["mcpServers"]["codeglance"]["command"], str(BINARY))

    def test_unknown_arm(self):
        with self.assertRaises(ValueError):
            arms.settings("both", BINARY)
        with self.assertRaises(ValueError):
            arms.mcp_config("both", BINARY)


if __name__ == "__main__":
    unittest.main()
