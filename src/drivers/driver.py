#!/usr/bin/env python3
"""JSONL driver for blood-anything.

Reads one JSON object per line on stdin: {"args": [...]} and writes one case per line:
{"fn": NAME, "args": [...], "ok": VALUE} or {"fn": NAME, "args": [...], "error": MESSAGE}.

Usage: python3 -I driver.py ORIGINAL_FILE FUNCTION "SIG"
"""
import importlib.util
import json
import sys


def load_function(path, name):
    spec = importlib.util.spec_from_file_location("blood_anything_original", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    fn = getattr(module, name, None)
    if fn is None:
        raise RuntimeError(f"{path} has no function {name!r}")
    return fn


def main():
    if len(sys.argv) < 4:
        print("usage: driver.py FILE FUNCTION SIG", file=sys.stderr)
        return 2
    path, name, sig = sys.argv[1], sys.argv[2], sys.argv[3]
    try:
        fn = load_function(path, name)
    except Exception as exc:  # noqa: BLE001
        print(f"driver: {exc}", file=sys.stderr)
        return 2

    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        args = []
        try:
            request = json.loads(line)
            args = request.get("args", [])
            value = fn(*args)
            if isinstance(value, bool) or isinstance(value, int):
                out = {"fn": name, "args": args, "ok": value}
            else:
                out = {
                    "fn": name,
                    "args": args,
                    "error": f"unsupported result type {type(value).__name__}",
                }
        except Exception as exc:  # noqa: BLE001
            out = {"fn": name, "args": args, "error": f"{type(exc).__name__}: {exc}"}
        sys.stdout.write(json.dumps(out) + "\n")
        sys.stdout.flush()
    return 0


if __name__ == "__main__":
    sys.exit(main())
