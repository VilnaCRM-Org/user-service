#!/usr/bin/env python3
"""Self-test of check-test-modules.py, run by `make test-modules`."""
import importlib.util
import pathlib
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("check_test_modules", REPO / "scripts/service/check-test-modules.py")
CHECK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CHECK)


class Undeclared(unittest.TestCase):
    def found(self, files):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            for path, text in files.items():
                target = root / path
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_text(text, encoding="utf-8")
            return CHECK.undeclared(root)

    def test_a_declaration_in_any_parent_form_counts(self):
        self.assertEqual(
            self.found(
                {
                    "c/src/lib.rs": "#[cfg(test)]\nmod tests;\n",
                    "c/src/tests.rs": "",
                    "c/src/a.rs": "#[cfg(test)]\nmod tests;\n",
                    "c/src/a/tests.rs": "",
                    "c/src/b/mod.rs": "    pub(crate) mod tests; // the doubles\n",
                    "c/src/b/tests.rs": "",
                }
            ),
            [],
        )

    def test_a_file_that_no_module_declares_is_found(self):
        cases = {
            "no parent": {},
            "parent without the line": {"c/src/a.rs": "fn f() {}\n"},
            "a commented line": {"c/src/a.rs": "// mod tests;\n"},
            "an inline module instead": {"c/src/a.rs": "mod tests {}\n"},
        }
        for case, files in cases.items():
            with self.subTest(case=case):
                self.assertEqual(self.found({**files, "c/src/a/tests.rs": ""}), ["c/src/a/tests.rs"])

    def test_a_path_attribute_declares_the_file_it_names(self):
        self.assertEqual(
            self.found(
                {
                    "c/src/lib.rs": '#[cfg(test)]\n#[path = "a/tests.rs"]\nmod checks;\n',
                    "c/src/a/tests.rs": "",
                }
            ),
            [],
        )

    def test_a_declaration_redirected_by_a_path_does_not_declare_the_default_file(self):
        files = {"c/src/a.rs": '#[path = "other.rs"]\n#[cfg(test)]\nmod tests;\n', "c/src/a/tests.rs": ""}
        self.assertEqual(self.found(files), ["c/src/a/tests.rs"])

    def test_a_declaration_inside_a_block_comment_does_not_count(self):
        files = {"c/src/a.rs": "/*\n#[cfg(test)]\nmod tests;\n*/\n", "c/src/a/tests.rs": ""}
        self.assertEqual(self.found(files), ["c/src/a/tests.rs"])

    def test_a_comment_opener_inside_a_string_hides_nothing(self):
        files = {"c/src/a.rs": 'const ANY: &str = "*/*";\nconst T: &str = "text/*";\nmod tests;\n/* end */\n'}
        self.assertEqual(self.found({**files, "c/src/a/tests.rs": ""}), [])

    def test_a_declaration_inside_a_string_does_not_count(self):
        for case, text in {
            "a string over several lines": 'const S: &str = "\nmod tests;\n";\n',
            "a raw string with a quote": 'const S: &str = r#"a "\nmod tests;\n"#;\n',
        }.items():
            with self.subTest(case=case):
                self.assertEqual(self.found({"c/src/a.rs": text, "c/src/a/tests.rs": ""}), ["c/src/a/tests.rs"])

    def test_a_quote_character_opens_no_string(self):
        files = {"c/src/a.rs": "const Q: char = '\"';\nmod tests;\n// \"\n", "c/src/a/tests.rs": ""}
        self.assertEqual(self.found(files), [])

    def test_files_outside_a_source_tree_are_left_alone(self):
        self.assertEqual(self.found({"c/tests/a/tests.rs": "", "target/src/tests.rs": ""}), [])

    def test_this_repository_has_none(self):
        self.assertEqual(CHECK.undeclared(REPO), [])


if __name__ == "__main__":
    unittest.main()
