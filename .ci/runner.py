"""Local pipeline driver. The installed hook verifies each outgoing tip in a clean clone."""
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path.cwd()
CI = ROOT / ".ci"
CACHE = ROOT / ".local-ci"
SOURCE = Path(os.environ.get("CI_SOURCE_ROOT", ROOT))
PWSH = os.environ.get("CI_PWSH", "pwsh")
MARKER = "# local-ci pre-push v1"


def run(*args, cwd=ROOT, **kwargs):
    print("+", *args, flush=True)
    subprocess.run(args, cwd=cwd, check=True, **kwargs)


def read(*args, cwd=ROOT):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def require(*names):
    missing = [name for name in names if not shutil.which(name)]
    if missing:
        raise SystemExit("Missing tools: " + ", ".join(missing))


def git_dir():
    return Path(read("git", "rev-parse", "--path-format=absolute", "--git-common-dir"))


def install():
    # The common Git directory covers linked worktrees. Never edit a shared hooksPath.
    hook = git_dir() / "hooks" / "pre-push"
    active = Path(read("git", "rev-parse", "--git-path", "hooks")).resolve()
    if active != hook.parent:
        raise SystemExit("Custom hooksPath detected. Chain the local CI hook explicitly.")
    hook.parent.mkdir(exist_ok=True)
    previous = hook.with_name("pre-push.before-local-ci")
    if hook.is_symlink():
        raise SystemExit("Refusing to replace a symlinked pre-push hook.")
    if hook.exists() and MARKER.encode() not in hook.read_bytes():
        if previous.exists():
            raise SystemExit("Previous hook backup already exists. Resolve before installing.")
        shutil.copy2(hook, previous)
    # Use the installed driver to select commits, never a dirty working file.
    driver = hook.with_name("local-ci.py")
    shutil.copyfile(__file__, driver)
    import shlex
    shell = lambda path: shlex.quote(Path(path).as_posix())
    body = (f"#!/bin/sh\n{MARKER}\nexport CI_PWSH={shell(PWSH)}\n"
            f'exec {shell(sys.executable)} {shell(driver)} --pre-push "$@"\n')
    with tempfile.NamedTemporaryFile(dir=hook.parent, delete=False) as tmp:
        tmp.write(body.encode())
    Path(tmp.name).chmod(0o755)
    os.replace(tmp.name, hook)
    print("Installed", hook)


def clone(source, destination, revision):
    run("git", "clone", "--quiet", "--shared", "--config", "core.autocrlf=false", "--no-checkout", "--", source, destination)
    run("git", "-c", "advice.detachedHead=false", "checkout", "--quiet", "--detach", revision,
        cwd=destination)


def pre_push():
    data = sys.stdin.buffer.read()
    tips = {}
    for line in data.decode("utf-8").splitlines():
        _, oid, _, _ = line.split()
        if not re.fullmatch(r"(?:[0-9a-f]{40}|[0-9a-f]{64})", oid):
            raise SystemExit("Invalid outgoing object ID")
        if int(oid, 16):
            tips[read("git", "rev-parse", "--verify", oid + "^{commit}")] = None
    saved = os.environ.copy()
    for name in read("git", "rev-parse", "--local-env-vars").splitlines():
        os.environ.pop(name, None)
    for name in ("GH_TOKEN", "GITHUB_TOKEN", "CLOUDFLARE_API_TOKEN", "CLOUDFLARE_API_KEY",
                 "DATABASE_URL", "TEST_DATABASE_URL", "TEST_NATIVE_VERIFIER_URL"):
        os.environ.pop(name, None)
    source = git_dir().parent
    for sha in tips:
        with tempfile.TemporaryDirectory(prefix="verify-") as temporary:
            target = Path(temporary) / source.name
            clone(ROOT, target, sha)
            if (target / "ci.ps1").is_symlink() or not (target / "ci.ps1").is_file():
                raise SystemExit(f"{sha} has no ci.ps1. Bring the pipeline onto this branch first.")
            os.environ["CI_SOURCE_ROOT"] = str(source)
            os.environ["CI_VERIFIED_TIP"] = sha
            evidence = git_dir() / "local-ci" / sha
            evidence.mkdir(parents=True, exist_ok=True)
            print("Verification log:", evidence / "verify.log", flush=True)
            cmd = [PWSH, "-NoProfile", "-File", "./ci.ps1", "verify"]
            try:
                with (evidence / "verify.log").open("wb") as log, subprocess.Popen(
                    cmd, cwd=target, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                    stderr=subprocess.STDOUT
                ) as child:
                    for line in child.stdout:
                        log.write(line)
                        sys.stderr.buffer.write(line)
                        sys.stderr.flush()
                    if child.wait():
                        raise SystemExit(f"Verification failed for {sha}")
            finally:
                for folder in (".qa/lighthouse", "playwright-report", "test-results"):
                    reports = target / folder
                    if reports.is_dir() and not reports.is_symlink():
                        shutil.copytree(reports, evidence / folder, dirs_exist_ok=True, symlinks=True)
            if read("git", "rev-parse", "HEAD", cwd=target) != sha:
                raise SystemExit("Checked revision changed during verification")
            run("git", "diff", "--exit-code", "--quiet", "HEAD", "--", cwd=target)
    previous = Path(__file__).with_name("pre-push.before-local-ci")
    if previous.exists():
        with tempfile.TemporaryDirectory(prefix="hook-input-") as temporary:
            refs = Path(temporary) / "refs"
            refs.write_bytes(data)
            subprocess.run(["git", "hook", "run", "--allow-unknown-hook-name",
                            "--to-stdin=" + str(refs), previous.name, "--", *sys.argv[2:]],
                           env=saved, check=True)


def workflows():
    # Only reviewed workflow files may execute. Compare normalized bytes so YAML
    # aliases, quoted event names and alternate extensions cannot evade the policy.
    import hashlib
    import json
    policy = json.loads((CI / "workflows.json").read_text())
    actual = {}
    for path in (ROOT / ".github/workflows").glob("*"):
        if path.suffix.lower() in (".yaml", ".yml"):
            if path.is_symlink():
                raise SystemExit("Workflow symlinks are prohibited")
            actual[path.name] = hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).hexdigest()
    if actual != policy:
        raise SystemExit("Unreviewed GitHub workflow change. Inspect triggers and jobs before updating .ci/workflows.json.")


def main():
    if sys.argv[1:2] == ["--pre-push"]:
        return pre_push()
    if len(sys.argv) < 2:
        raise SystemExit("Usage: ./ci.ps1 setup|doctor|check|verify|audit|deploy preview|deploy production")
    os.environ.pop("CI_SOURCE_ROOT", None)
    os.environ.update(CI="true", WRANGLER_SEND_METRICS="false", PYTHONDONTWRITEBYTECODE="1")
    sys.modules["runner"] = sys.modules[__name__]
    import pipeline
    command, *args = sys.argv[1:]
    workflows()
    CACHE.mkdir(exist_ok=True)
    if command == "setup" and not args:
        pipeline.setup()
        install()
    elif command in ("doctor", "check", "verify", "audit") and not args:
        getattr(pipeline, command)()
    elif command == "deploy" and args in (["preview"], ["production"]) and hasattr(pipeline, "deploy"):
        pipeline.verify()
        if args == ["production"]:
            pipeline.audit()
        pipeline.deploy(*args)
    elif command == "ios" and hasattr(pipeline, "ios"):
        pipeline.ios(args)
    else:
        raise SystemExit("Unsupported operation for this project")
    print("Passed:", command)


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(f"Failed ({error.returncode}): {error.cmd[0]}")
