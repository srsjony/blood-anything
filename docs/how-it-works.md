# How it works

`blood-anything` is a loop: record what the original does, write the port, replay, check.

## The loop

```text
init  ->  record  ->  scaffold  ->  (write port.blood)  ->  compare  ->  infer  ->  accept  ->  gate
```

1. **init** writes `blood-anything.toml`: the original file, the function name, and the signature.
2. **record** samples inputs from the signature's domain, runs the original on each, and writes
   `cases.jsonl` plus `blood-anything.lock`. It runs the inputs twice (the second pass reversed)
   and refuses to record a function whose answers differ between passes.
3. **scaffold** writes `blood/`: a Blood package, the harness, the tests, and a `port.blood` stub
   that carries the accepted clauses.
4. You write the port in `blood/src/port.blood`. Nothing else in `blood/` is yours to edit.
5. **compare** builds the package and replays the recording through the harness.
6. **infer** mines the recording for candidate `requires` and `ensures` clauses.
7. **accept** installs the clauses you choose into `port.blood`, between the marker lines.
8. **gate** runs every check and prints two statuses.

## Inputs

A signature is `(name: type, ...) -> type`, with one to three parameters and the types `u8`,
`u16`, `u32`, `u64`, `bool`.

`record --cases N` takes the edge values first (0, 1, the maximum, the maximum minus one, powers of
two, and the boundaries of each width), then fills the rest with seeded random inputs, deduplicated.
`--exhaustive` enumerates the whole domain when it fits in 2^20 inputs.

Held-out inputs are drawn fresh at gate time from the same domain, excluding anything recorded.
The seed is random unless `--held-out-seed` fixes it, and it is always printed.

## The harness

`blood/src/harness.blood` is generated. It reads one input per line on stdin, calls `port`, and
writes one response per line:

```text
ok 4
err division by zero
```

A port that traps (a contract violation, an overflow, a failed assertion) ends the process. The
runner records the remaining inputs as `trap`, then re-runs them one at a time to find the
violators.

## Contracts

Blood checks `requires` on entry and `ensures { r => ... }` on exit, at run time. A violation
traps with `requires_violation` or `ensures_violation` and names the function.

`infer` proposes clauses from templates:

- `requires` candidates are emitted only when at least one recorded input violated the predicate
  and **every** such input made the original raise. A predicate that some successful input
  violates is never proposed.
- `ensures` candidates are emitted only when **every** recorded result satisfies them.
- Arithmetic clauses (`a + b`, `a * b`) are proposed only when the operation cannot overflow on
  the recorded inputs, because a clause that traps at `u64::MAX` would blame the port for the
  original's own arithmetic.

Candidates are suggestions. `accept` is the human decision. `gate` then runs every accepted
clause against every recorded and held-out input.

## Statuses

`behavior` answers: does the port agree with the original on the inputs checked?

`verification` answers: did the accepted clauses hold while it did?

| Status | Meaning |
| --- | --- |
| `checked` | every check passed and every accepted clause held on every replayed input |
| `unchecked` | behaviour passed, no clause was accepted |
| `failed` | a check failed |
| `skipped` | `--simulated` skipped the contract check |

There is no `proved`. Blood's contracts are runtime checks, so the strongest claim available is
that they held on the inputs that ran.

## The sources check

A port that hard-codes the recording would pass `behavior` and `held-out` for the recorded inputs
and fail on fresh ones. Two guards catch it:

- `sources` fails when the port is still the generated stub, or when it contains 12 or more
  integer literals.
- `held-out` draws inputs the recording never saw, so a table that only covers recorded inputs
  fails there.

## Mutation testing

`mutate` plants small mistakes in the port body and rebuilds. A mutant that still passes every
recorded and held-out case is a *survivor*: the checks did not notice that edit. A survivor
means the recording or the clauses are too weak there, and the fix is more cases or a tighter
clause, not a different port.

## Benchmarking

`bench` times the original against the port. A whole process per round is mostly startup, so
it reports startup and the calls separately: the calls are the difference between one case and
every case.

## MCP

`mcp` runs a stdio Model Context Protocol server. Each tool runs as a subprocess of the same
binary, so its output is captured and never leaks into the JSON-RPC stream.

## Files

| File | Written by | Meaning |
| --- | --- | --- |
| `blood-anything.toml` | `init` | signature, original, workers |
| `blood-anything.lock` | `record` | hashes binding the recording to the original |
| `cases.jsonl` | `record` | one recorded call per line |
| `contracts.toml` | `infer`, `accept`, `gate` | candidate, accepted and checked clauses |
| `blood/src/port.blood` | you, `scaffold`, `accept` | the port |
| `blood/src/harness.blood` | `scaffold` | stdin to port to stdout |
| `blood/src/port_tests.blood` | `scaffold` | recorded cases as Blood tests |
| `blood/audit.jsonl` | every command | the history |
| `REPORT.md` | `report` | a readable summary |
