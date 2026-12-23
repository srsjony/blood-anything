# The loop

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

## Each step

1. **init** writes `blood-anything.toml`: the original file, the function name, the signature.
2. **record** samples inputs, runs the original twice, refuses nondeterminism, writes
   `cases.jsonl` and `blood-anything.lock`.
3. **scaffold** writes `blood/`: package, harness, tests, and a `port.blood` stub.
4. **infer** mines candidate clauses from the recording.
5. **accept** installs the clauses you choose into `port.blood`.
6. **gate** runs every check and prints two statuses.

## What you edit

Only `blood/src/port.blood`. The signature is fixed. The block between
`// blood-anything:contracts-begin` and `// blood-anything:contracts-end` is managed by
`accept`; do not hand-edit it.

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
