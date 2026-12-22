"""Local-only integration tests for installation, verification and failure handling."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

HERE = Path(__file__).resolve().parent


class PipelineTests(unittest.TestCase):
    def setUp(self):
        self.path = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="ci-test-")))
        self.repo = self.path / "dirty checkout"
        self.repo.mkdir()
        self.remote = self.path / "local.git"
        self.env = dict(os.environ, GIT_ALLOW_PROTOCOL="file", GIT_CONFIG_NOSYSTEM="1",
                        GIT_CONFIG_GLOBAL=os.devnull, CI_TEST_FILE=str(self.path / "events"))
        self.git("init", "-q", "-b", "main")
        self.git("init", "-q", "--bare", str(self.remote))
        self.git("remote", "add", "origin", self.remote.as_posix())
        self.git("config", "user.name", "Local test")
        self.git("config", "user.email", "test@example.invalid")
        shutil.copyfile(HERE.parent / "ci.ps1", self.repo / "ci.ps1")
        ci = self.repo / ".ci"
        ci.mkdir()
        shutil.copyfile(HERE / "runner.py", ci / "runner.py")
        (ci / "workflows.json").write_text("{}")
        (ci / "pipeline.py").write_text("""
import os
from pathlib import Path
def setup(): pass
def record(message):
    with open(os.environ['CI_TEST_FILE'], 'a') as log:
        print(message, file=log)
def verify():
    value=Path('input').read_text()
    record(value)
    if value == 'missing':
        from runner import require
        require('ci-missing-runtime-457')
    if value == 'interrupt':
        raise KeyboardInterrupt()
    if value == 'bad':
        raise SystemExit(1)
def audit(): record('audit')
def deploy(target): record(target)
""")
        hook = self.repo / ".git/hooks/pre-push"
        hook.write_text('#!/bin/sh\ncat > "$CI_TEST_FILE.refs"\n', newline="\n")
        hook.chmod(0o755)
        self.ci("setup")
        self.ci("setup")

    def execute(self, *command, fails=False):
        proc = subprocess.run(command, cwd=self.repo, env=self.env, stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, text=True, errors="replace")
        self.assertEqual(proc.returncode != 0, fails, proc.stdout)
        return proc.stdout.strip()

    def git(self, *args, **kwargs):
        return self.execute("git", *args, **kwargs)

    def ci(self, *args, **kwargs):
        return self.execute("pwsh", "-NoProfile", "-File", "./ci.ps1", *args, **kwargs)

    def commit(self, value):
        (self.repo / "input").write_text(value)
        self.git("add", ".")
        self.git("commit", "-qm", value)
        return self.git("rev-parse", "HEAD")

    def test_outgoing_tips_and_preserved_hook(self):
        good = self.commit("good")
        self.git("tag", "-a", "test", "-m", "tag")
        self.commit("bad")
        (self.repo / "input").write_text("dirty")
        self.git("push", "origin", good + ":refs/heads/other", "refs/tags/test")
        self.assertIn(good, (self.path / "events.refs").read_text())
        self.git("push", "origin", "main", fails=True)
        self.assertNotIn("refs/heads/main", self.git("ls-remote", "origin"))
        self.assertEqual((self.path / "events").read_text().splitlines(), ["good", "bad"])
        self.assertEqual((self.repo / "input").read_text(), "dirty")
        self.assertTrue((self.repo / ".git/local-ci" / good / "verify.log").exists())
        self.git("push", "origin", ":refs/heads/other")
        self.assertEqual((self.path / "events").read_text().splitlines(), ["good", "bad"])

    def test_guard_and_deployment_order(self):
        self.commit("good")
        self.ci("deploy", "preview")
        self.ci("deploy", "production")
        self.commit("bad")
        self.ci("deploy", "production", fails=True)
        self.assertEqual((self.path / "events").read_text().splitlines(),
                         ["good", "preview", "good", "audit", "production", "bad"])
        workflows = self.repo / ".github/workflows"
        workflows.mkdir(parents=True)
        (workflows / "ordinary.yaml").write_text("'on': [push]")
        self.assertIn("Unreviewed", self.ci("verify", fails=True))

    def test_missing_tool_and_interrupt_block_push(self):
        for value in ("missing", "interrupt"):
            self.commit(value)
            self.git("push", "origin", "main", fails=True)
            self.assertEqual(self.git("ls-remote", "origin"), "")
        self.assertEqual((self.path / "events").read_text().splitlines(), ["missing", "interrupt"])


if __name__ == "__main__":
    unittest.main()
