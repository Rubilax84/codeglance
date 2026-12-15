import unittest

from cgbench import classify
from cgbench.classify import WHOLE, Span


def bash(command):
    return {"command": command}


class Kind(unittest.TestCase):
    def test_tools(self):
        self.assertEqual(classify.kind("Edit", {}), "edit")
        self.assertEqual(classify.kind("Write", {}), "edit")
        self.assertEqual(classify.kind("Grep", {}), "search")
        self.assertEqual(classify.kind("Glob", {}), "search")
        self.assertEqual(classify.kind("Read", {}), "read")
        self.assertEqual(classify.kind("TodoWrite", {}), "other")

    def test_codeglance_tools(self):
        self.assertEqual(classify.kind("mcp__codeglance__find_symbol", {}), "search")
        self.assertEqual(classify.kind("mcp__codeglance__read_symbol", {}), "read")
        self.assertEqual(classify.kind("mcp__codeglance__board", {}), "other")
        self.assertEqual(classify.kind("mcp__other__find_symbol", {}), "other")

    def test_bash_precedence(self):
        self.assertEqual(classify.kind("Bash", bash("sed -i '' 's/a/b/' x.py && pytest")), "edit")
        self.assertEqual(classify.kind("Bash", bash("perl -pi -e 's/a/b/' x")), "edit")
        self.assertEqual(classify.kind("Bash", bash("git apply fix.diff")), "edit")
        self.assertEqual(classify.kind("Bash", bash("cat >> tests/t.py <<'EOF'\nx\nEOF")), "edit")
        self.assertEqual(classify.kind("Bash", bash("echo x > a.py")), "edit")
        self.assertEqual(classify.kind("Bash", bash("echo x | tee a.py")), "edit")
        self.assertEqual(classify.kind("Bash", bash("cat a.py 2>&1 | head")), "read")
        self.assertEqual(classify.kind("Bash", bash("cat a.py > /dev/null 2>/dev/null")), "read")
        self.assertEqual(classify.kind("Bash", bash("cat a.py &>/dev/null")), "read")
        self.assertEqual(classify.kind("Bash", bash("cat a.py 2>>err.log")), "read")
        self.assertEqual(classify.kind("Bash", bash("grep -rn foo . && cargo test -q")), "check")
        self.assertEqual(classify.kind("Bash", bash(".venv/bin/python -m pytest -q")), "check")
        self.assertEqual(classify.kind("Bash", bash("npm run build")), "check")
        self.assertEqual(classify.kind("Bash", bash("cat a.py | grep foo")), "search")
        self.assertEqual(classify.kind("Bash", bash("git grep foo")), "search")
        self.assertEqual(classify.kind("Bash", bash("find . -name '*.py'")), "search")
        self.assertEqual(classify.kind("Bash", bash("cat a.py | wc -l")), "read")
        self.assertEqual(classify.kind("Bash", bash("git log --oneline -5")), "read")
        self.assertEqual(classify.kind("Bash", bash("git commit -m x")), "other")
        self.assertEqual(classify.kind("Bash", bash("FOO=1 /usr/bin/head -5 a.py")), "read")
        self.assertEqual(classify.kind("Bash", bash("codeglance map tenacity")), "read")
        self.assertEqual(classify.kind("Bash", bash("echo hi")), "other")
        self.assertEqual(classify.kind("Bash", {}), "other")

    def test_is_reading(self):
        self.assertTrue(classify.is_reading("Grep", {}))
        self.assertTrue(classify.is_reading("Read", {}))
        self.assertFalse(classify.is_reading("Edit", {}))


class Segments(unittest.TestCase):
    def test_split_at_operators(self):
        self.assertEqual(classify._segments("a 1 && b | c; d"), [["a", "1"], ["b"], ["c"], ["d"]])

    def test_unbalanced_quote_falls_back(self):
        self.assertEqual(classify._segments("grep 'x a.py"), [["grep", "'x", "a.py"]])

    def test_split_env_and_path(self):
        self.assertEqual(classify._split(["A=1", "/bin/cat", "x"]), ("cat", ["x"]))
        self.assertEqual(classify._split(["A=1"]), ("", []))
        self.assertEqual(classify._split(["--x=1", "y"]), ("--x=1", ["y"]))

    def test_bash_codeglance(self):
        self.assertTrue(classify.is_bash_codeglance("cd x && /p/codeglance find foo"))
        self.assertFalse(classify.is_bash_codeglance("grep codeglance README"))


class Spans(unittest.TestCase):
    def test_read(self):
        self.assertEqual(classify.spans("Read", {"file_path": "/a"}), [Span("/a", 1, 2000)])
        self.assertEqual(classify.spans("Read", {"file_path": "/a", "offset": 10, "limit": 5}), [Span("/a", 10, 14)])
        self.assertEqual(classify.spans("Read", {}), [])

    def test_other_tool(self):
        self.assertEqual(classify.spans("Grep", {"pattern": "x"}), [])

    def test_cat_family(self):
        self.assertEqual(classify.spans("Bash", bash("cat -n a.py b.py")), [Span("a.py", 1, WHOLE), Span("b.py", 1, WHOLE)])

    def test_sed(self):
        self.assertEqual(classify.spans("Bash", bash("sed -n '3,9p' a.py")), [Span("a.py", 3, 9)])
        self.assertEqual(classify.spans("Bash", bash("sed -n '3,$p' a.py")), [Span("a.py", 3, WHOLE)])
        self.assertEqual(classify.spans("Bash", bash("sed -n 7p a.py")), [Span("a.py", 7, 7)])
        self.assertEqual(classify.spans("Bash", bash("sed 's/a/b/' a.py")), [])
        self.assertEqual(classify.spans("Bash", bash("sed '3,9p' a.py")), [])
        self.assertEqual(classify.spans("Bash", bash("sed -n '/x/p' a.py")), [])
        self.assertEqual(classify.spans("Bash", bash("sed -n 3p")), [])

    def test_head(self):
        self.assertEqual(classify.spans("Bash", bash("head a.py")), [Span("a.py", 1, 10)])
        self.assertEqual(classify.spans("Bash", bash("head -n 40 a.py")), [Span("a.py", 1, 40)])
        self.assertEqual(classify.spans("Bash", bash("head -25 a.py")), [Span("a.py", 1, 25)])
        self.assertEqual(classify.spans("Bash", bash("head -n30 a.py")), [Span("a.py", 1, 30)])

    def test_tail(self):
        self.assertEqual(classify.spans("Bash", bash("tail -n +5 a.py")), [Span("a.py", 5, WHOLE)])
        self.assertEqual(classify.spans("Bash", bash("tail -n+6 a.py")), [Span("a.py", 6, WHOLE)])
        self.assertEqual(classify.spans("Bash", bash("tail -n 5 a.py")), [])
        self.assertEqual(classify.spans("Bash", bash("tail a.py")), [])

    def test_cd(self):
        self.assertEqual(classify.spans("Bash", bash("cd src && cat a.py")), [Span("src/a.py", 1, WHOLE)])
        self.assertEqual(classify.spans("Bash", bash("cd /r && cd lib && head -3 a")), [Span("/r/lib/a", 1, 3)])
        self.assertEqual(classify.spans("Bash", bash("cd && cat a")), [Span("a", 1, WHOLE)])

    def test_other_program(self):
        self.assertEqual(classify.spans("Bash", bash("wc -l a.py")), [])


class SearchKey(unittest.TestCase):
    def test_tools(self):
        self.assertEqual(classify.search_key("Grep", {"pattern": "\\bFoo\\b"}), "foo")
        self.assertEqual(classify.search_key("Glob", {"pattern": "**/*.py"}), "**/*.py")
        self.assertEqual(classify.search_key("mcp__codeglance__search_code", {"query": "retry  wait"}), "retry wait")
        self.assertEqual(classify.search_key("mcp__codeglance__find_symbol", {"name": "Foo"}), "foo")
        self.assertEqual(classify.search_key("mcp__codeglance__find_uses", {"names": ["a", "b"]}), "a b")
        self.assertIsNone(classify.search_key("mcp__codeglance__read_symbol", {"name": "Foo"}))
        self.assertIsNone(classify.search_key("Read", {"file_path": "x"}))
        self.assertIsNone(classify.search_key("Grep", {}))

    def test_bash(self):
        self.assertEqual(classify.search_key("Bash", bash('grep -rn "find_ordinal" --include=*.py .')), "find_ordinal")
        self.assertEqual(classify.search_key("Bash", bash("git grep -n Foo")), "foo")
        self.assertEqual(classify.search_key("Bash", bash("find . -name '*.rs'")), "*.rs")
        self.assertEqual(classify.search_key("Bash", bash("cat a | rg x")), "x")
        self.assertIsNone(classify.search_key("Bash", bash("find . -type f")))
        self.assertIsNone(classify.search_key("Bash", bash("grep -r")))
        self.assertIsNone(classify.search_key("Bash", bash("ls")))


class Compare(unittest.TestCase):
    def test_near_identical(self):
        self.assertTrue(classify.near_identical("foo", "foo"))
        self.assertTrue(classify.near_identical("find_ordinal", "find_ordinals"))
        self.assertFalse(classify.near_identical("foo", "foo_bar_baz"))
        self.assertFalse(classify.near_identical("abc", "xyz"))
        self.assertFalse(classify.near_identical("", "x"))

    def test_is_empty(self):
        self.assertTrue(classify.is_empty("  "))
        self.assertTrue(classify.is_empty("No matches found"))
        self.assertTrue(classify.is_empty("Found 0 files"))
        self.assertFalse(classify.is_empty("a.py:3: foo"))

    def test_is_refused(self):
        self.assertFalse(classify.is_refused(False, "permission denied"))
        self.assertTrue(classify.is_refused(True, "PreToolUse:Read hook error: use read_symbol"))
        self.assertTrue(classify.is_refused(True, "Permission to use Bash has been denied"))
        self.assertFalse(classify.is_refused(True, "File does not exist."))


if __name__ == "__main__":
    unittest.main()
