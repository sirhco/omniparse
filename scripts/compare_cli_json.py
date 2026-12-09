#!/usr/bin/env python3
"""Compare omniparse CLI JSON output between two binaries.

Usage: python3 -I scripts/compare_cli_json.py OLD_BIN NEW_BIN DIR

Runs `<bin> --format json <file>` with each binary for every file under DIR
(skipping .DS_Store). Successful runs are compared as parsed JSON values, so
metadata key order (a HashMap in the library) does not matter. When stdout is
not JSON (the CLI failed), the exit code and stderr text are compared instead.

Prints a DIFF block per differing file and a summary line. Exit status: 0 when
nothing differs, 1 when something does, 2 on bad usage.
"""
import json
import os
import subprocess
import sys


def run(binary, path):
    proc = subprocess.run(
        [binary, "--format", "json", path],
        capture_output=True,
        text=True,
        timeout=300,
    )
    try:
        return proc.returncode, json.loads(proc.stdout)
    except json.JSONDecodeError:
        return proc.returncode, ("stderr", proc.stderr.strip())


def main(argv):
    if len(argv) != 4:
        print(__doc__, file=sys.stderr)
        return 2
    old_bin, new_bin, root = argv[1:]
    files = sorted(
        os.path.join(directory, name)
        for directory, _, names in os.walk(root)
        for name in names
        if name != ".DS_Store"
    )
    differing = 0
    for path in files:
        old, new = run(old_bin, path), run(new_bin, path)
        if old != new:
            differing += 1
            print(f"DIFF {path}")
            print(f"  old: {str(old)[:400]}")
            print(f"  new: {str(new)[:400]}")
    print(f"{len(files)} files compared, {differing} differ")
    return 1 if differing else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
