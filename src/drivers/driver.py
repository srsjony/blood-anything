#!/usr/bin/env python3
"""JSONL driver for blood-anything.

Reads one JSON object per line on stdin: {"args": [...]} and writes one case per line:
{"fn": NAME, "args": [...], "ok": VALUE} or {"fn": NAME, "args": [...], "error": MESSAGE}.

Usage: python3 -I driver.py ORIGINAL_FILE FUNCTION "SIG"
"""
import importlib.util
import json
import struct
import sys


def decode_arg(value):
    """Floats travel as f64:<16 hex digits> so no decimal round-trip can lose a bit."""
    if isinstance(value, str):
        if value.startswith("f64:") and len(value) == 20:
            return struct.unpack(">d", bytes.fromhex(value[4:]))[0]
        if value.startswith("f32:") and len(value) == 12:
            return struct.unpack(">f", bytes.fromhex(value[4:]))[0]
    return value


def encode_result(value):
    if isinstance(value, bool) or isinstance(value, int):
        return value
    if isinstance(value, float):
        return "f64:" + struct.pack(">d", value).hex()
    if isinstance(value, str):
        return value
    return None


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
            raw_args = request.get("args", [])
            args = [decode_arg(a) for a in raw_args]
            value = fn(*args)
            encoded = encode_result(value)
            # Echo the request's own args, not the decoded floats: json.dumps writes a
            # float as decimal text, and the reader's decimal parser can lose a bit.
            if encoded is None:
                out = {
                    "fn": name,
                    "args": raw_args,
                    "error": f"unsupported result type {type(value).__name__}",
                }
            else:
                out = {"fn": name, "args": raw_args, "ok": encoded}
        except Exception as exc:  # noqa: BLE001
            out = {"fn": name, "args": args, "error": f"{type(exc).__name__}: {exc}"}
        sys.stdout.write(json.dumps(out) + "\n")
        sys.stdout.flush()
    return 0


if __name__ == "__main__":
    sys.exit(main())
