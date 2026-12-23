---
name: blood-anything
description: Port a function to Blood with blood-anything. Use when a task asks to rewrite Python or another language in Blood, verify a Blood port against the original, record a function's behavior, mine or install requires/ensures clauses, or run the porting gate.
---

# blood-anything

Port one pure function to [Blood](https://github.com/anomalyco/blood) and check the port against
the original. The tool records the original, replays the recording through the Blood port, mines
contracts, and gates the result.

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

## What you edit

Only `blood/src/port.blood`. The signature is fixed; the body is yours. The block between
`// blood-anything:contracts-begin` and `// blood-anything:contracts-end` is managed by
`accept`; do not hand-edit it.

The port raises `PortError { message }` for an input the original rejects:

```blood
pub fn port(a: u64, b: u64) -> u64 fails { PortError }
    ensures { r => r >= a && r >= b }
{
    if b == 0 { fail PortError { message: "division by zero" } }
    a / b
}
```

## Reading the gate

```text
behavior: pass
verification: checked

recording  pass  64 cases, original unchanged since recording
behavior   pass  64/64 recorded cases match
held-out   pass  200/200 fresh inputs match (seed 5)
contracts  pass  4 accepted clauses held on 264 replayed inputs
build      pass  blood build succeeded
tests      pass  24 passed, 0 failed, 0 refused
sources    pass  port implemented, 6 integer literals

not proved: equivalence with the original
```

- `behavior: pass` — the port matched the original on recorded and held-out inputs.
- `verification: checked` — every accepted clause held at run time on every replayed input.
- There is no `proved`. Blood's contracts are runtime checks.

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

## Rules

- Never hard-code the recording. The `held-out` and `sources` checks exist to catch it.
- Read a clause before you accept it. `infer` proposes from templates; it can be wrong.
- Do not claim more than `checked`. Say "checked on N recorded and M held-out inputs", not
  "proved".
- Use `explain` to debug a single input; use `fuzz` to look for mismatches beyond the recording.
