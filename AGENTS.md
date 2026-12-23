# blood-anything for coding agents

You are porting one pure function to [Blood](https://github.com/anomalyco/blood). This file is
the short version; `blood-anything guide` prints the long one.

## The loop

```sh
blood-anything init max --lang python --file original.py --fn max_u64 --sig "(a: u64, b: u64) -> u64"
cd max
blood-anything record --cases 64 --seed 1
blood-anything scaffold
blood-anything infer
blood-anything accept --all
# write the port in blood/src/port.blood
blood-anything gate --held-out 200 --held-out-seed 5
```

You are done when `gate` prints `behavior: pass` and `verification: checked`.

## What you edit

Only `blood/src/port.blood`. The signature is fixed. The block between
`// blood-anything:contracts-begin` and `// blood-anything:contracts-end` is managed by
`accept`; do not hand-edit it.

```blood
pub fn port(a: u64, b: u64) -> u64 fails { PortError }
    ensures { r => r >= a && r >= b }
{
    if a >= b { a } else { b }
}
```

Raise `PortError { message }` for an input the original rejects:

```blood
if b == 0 { fail PortError { message: "division by zero" } }
```

## Ten rules that prevent most mistakes

1. **Blood is not Rust.** No `let mut` (locals are mutable by default), no `|x|` closures
   (use `{ x => ... }`), no `+` on `str` (use `"${a}${b}"`), no `Option.Some { value: x }`
   (write `.Some(x)`).
2. **`blood test` is the only check you need in the inner loop.** It skips what cannot have
   changed. Run `blood check` and `blood lint` once at the end.
3. **Read the compiler error.** It names the rule (`old_syntax`, `dot_call`,
   `unhandled_failure`) and usually prints the fix.
4. **`?` propagates a failure.** A function that uses `?` needs `fails { ... }` in its
   signature, or a `try { ... } catch { ... }` around it.
5. **`std.text.upper(s)`**, not `s.to_upper()`. Methods exist only where the standard
   library defines them.
6. **Never hard-code the recording.** `held-out` and `sources` catch it.
7. **Read a clause before you accept it.** `infer` proposes from templates; it can be wrong.
8. **`blood-anything explain -- 3 4`** shows both sides for one input. Use it to debug.
9. **`blood-anything fuzz --count 1000`** looks for mismatches beyond the recording.
10. **Do not claim more than `checked`.** Say "checked on N recorded and M held-out inputs",
    not "proved".

## When a check fails

| Check | Fix |
| --- | --- |
| `recording` | the original changed: run `record` again |
| `behavior` | `blood-anything explain -- N M` shows both sides for one input |
| `held-out` | a fresh input differs: fix the port, then re-run `gate` |
| `contracts` | a clause trapped: read the clause, fix the port or drop the clause |
| `build` | `blood build` in `blood/` prints the error |
| `tests` | `blood test` in `blood/` prints the failing case |
| `sources` | the port is the stub, or it hard-codes the recording |

## Types

`u8`, `u16`, `u32`, `u64`, `i8`, `i16`, `i32`, `i64`, `f32`, `f64`, `bool`, `str`, one to
three parameters.

Floats and strings travel as exact bit patterns and hex bytes on the wire, so a comparison
never loses a bit.

## MCP

`blood-anything -C <dir> mcp` runs a stdio MCP server with ten tools: `status`, `record`,
`scaffold`, `infer`, `accept`, `compare`, `gate`, `explain`, `fuzz`, `doctor`.
`blood-anything mcp --config` prints the client configuration.
