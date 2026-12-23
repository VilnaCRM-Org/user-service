"""Runs a script of this directory inside the process of its self-test."""
import contextlib
import io
import runpy
from pathlib import Path
from types import SimpleNamespace
from unittest import mock


def run_script(name, *arguments, stdin=""):
    """Run the script as `python3 name arguments` would, and return its exit status and output."""
    script = Path(__file__).with_name(name)
    stdout, stderr = io.StringIO(), io.StringIO()
    status = 0
    with (mock.patch("sys.argv", [str(script), *arguments]), mock.patch("sys.stdin", io.StringIO(stdin)),
          contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr)):
        try:
            runpy.run_path(str(script), run_name="__main__")
        except SystemExit as end:
            status = end.code or 0
    return SimpleNamespace(returncode=status, stdout=stdout.getvalue(), stderr=stderr.getvalue())
