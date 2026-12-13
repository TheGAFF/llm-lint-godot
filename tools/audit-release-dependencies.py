"""Audit the release lockfiles using cargo-audit and the reviewed gdstyle pin."""

import hashlib
import subprocess
import tempfile
import urllib.request
from pathlib import Path

GDSTYLE_LOCK_URL = (
    "https://raw.githubusercontent.com/atelico/gdstyle/"
    "e4cd50636ef59eb4a1053ef14cb23e94c1ad6880/Cargo.lock"
)
GDSTYLE_LOCK_SHA256 = "1c0a59097f58fd54f7011575818256549a7bdb7fc35494adb4882e10a68f842c"
GDSTYLE_REVIEWED_ADVISORIES = (
    "RUSTSEC-2026-0204",
    "RUSTSEC-2026-0190",
    "RUSTSEC-2026-0486",
    "RUSTSEC-2026-0649",
    "RUSTSEC-2026-0650",
    "RUSTSEC-2026-0659",
)


def main() -> None:
    root = Path(__file__).resolve().parent.parent
    with urllib.request.urlopen(GDSTYLE_LOCK_URL, timeout=60) as response:
        lock = response.read()
    if hashlib.sha256(lock).hexdigest() != GDSTYLE_LOCK_SHA256:
        raise SystemExit("The upstream gdstyle lockfile differs from the reviewed pin.")

    with tempfile.TemporaryDirectory(prefix="gdstyle-audit-") as scratch:
        gdstyle_lock = Path(scratch) / "Cargo.lock"
        gdstyle_lock.write_bytes(lock)
        audit = ["cargo", "audit", "--deny", "warnings", "--file"]
        subprocess.run([*audit, "Cargo.lock"], cwd=root, check=True)
        # SECURITY.md limits these exceptions to the SHA-pinned upstream lockfile.
        upstream = [*audit, str(gdstyle_lock)]
        for advisory in GDSTYLE_REVIEWED_ADVISORIES:
            upstream.extend(("--ignore", advisory))
        subprocess.run(upstream, cwd=root, check=True)


if __name__ == "__main__":
    main()
