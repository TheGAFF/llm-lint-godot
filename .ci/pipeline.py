"""Run the same native archive smoke tests on Windows and isolated Linux."""
import hashlib
import json
import os
from pathlib import Path
import sys
import tarfile
import tempfile

from runner import ROOT, SOURCE, PWSH, read, require, run

PODMAN = ["wsl.exe", "-d", "podman-machine-default", "--", "podman"]
IMAGE = "localhost/llm-lint-ci:1.99.0"
PRIVATE = (ROOT / "tools/private-release/release.py").exists()


def doctor():
    tools = SOURCE / ".verification"
    paths = [tools / "release-skill-tooling", tools / "public-release-tools/bin"]
    os.environ["PATH"] += os.pathsep + os.pathsep.join(map(str, paths))
    require("cargo", "rustc", "git", "wsl.exe", "gitleaks", "cargo-audit")
    if not read("rustc", "--version").startswith("rustc 1.99.0 "):
        raise SystemExit("Install the pinned Rust toolchain")
    run(*PODMAN, "info", "--format", "{{.Version.Version}}")


def setup():
    doctor()
    run("cargo", "fetch", "--locked")
    run(*PODMAN, "build", "-t", IMAGE, ".ci")


def check():
    if PRIVATE:
        release = ROOT / "tools/private-release"
        template = (release / "public-ci.yml.in").read_text(encoding="utf-8")
        policy = json.loads((release / "public-workflows.json").read_text())
        if policy != {"ci.yml": hashlib.sha256(template.encode()).hexdigest()}:
            raise SystemExit("Review changes to the public tag workflow before updating its digest.")
    run("cargo", "fmt", "--all", "--", "--check")
    run("cargo", "clippy", "--locked", "--all-targets", "--", "-D", "warnings")


def audit():
    doctor()
    run("gitleaks", "git", "--log-opts=--all", "--redact=100", "--no-banner")
    run(sys.executable, "tools/audit-release-dependencies.py")
    if not PRIVATE:
        run(sys.executable, "tools/verify-public-release.py", "--history")


def linux():
    run(*PODMAN, "build", "-t", IMAGE, ".ci")
    # Do not mount the host workspace or pass GitHub credentials into the container.
    with tempfile.TemporaryFile() as stream:
        with tarfile.open(fileobj=stream, mode="w") as archive:
            for name in read("git", "ls-files", "-z", "--cached", "--others", "--exclude-standard").split("\0"):
                if name and Path(name).is_file():
                    archive.add(name, name, recursive=False)
        stream.seek(0)
        run(*PODMAN, "run", "--rm", "-i", "--volume", "llm-lint-ci-cache:/cache", IMAGE, stdin=stream)


def verify():
    doctor()
    if os.environ.get("CI_VERIFIED_TIP"):
        os.environ["CARGO_TARGET_DIR"] = str(SOURCE / "target/local-ci")
    if PRIVATE:
        run(sys.executable, "-B", "-m", "unittest", "discover", "-s", "tools/private-release")
    check()
    run("cargo", "package", "--locked")
    run(PWSH, "-NoProfile", "-File", "tools/build-release.ps1", "-Target", "x86_64-pc-windows-msvc")
    linux()
    audit()
