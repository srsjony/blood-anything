# Command reference

Global options: `-C <DIR>`, `--worker <NAME>`, `--json`.

Exit codes: `0` pass, `1` a check failed, `2` usage or configuration error, `3` the Blood compiler
is unavailable.

## init

```sh
blood-anything init <DIR> --lang python --file original.py --fn max_u64 --sig "(a: u64, b: u64) -> u64"
```

Writes `blood-anything.toml`. `--lang` is `python` or `cmd`. `--file` defaults to `original.py`
or `original.sh`. `--fn` and `--sig` are required.

## record

```sh
blood-anything -C max record --cases 256 --seed 0
blood-anything -C max record --exhaustive
```

Samples inputs, runs the original twice (the second pass reversed), refuses nondeterminism, and
writes `cases.jsonl` and `blood-anything.lock`.

`--cases` is 1 to 2^20. `--exhaustive` enumerates the whole domain when it fits in 2^20 inputs.

## scaffold

```sh
blood-anything -C max scaffold
blood-anything -C max scaffold --force
```

Writes `blood/package.blood`, `blood/src/harness.blood`, `blood/src/port_tests.blood`, and
`blood/src/port.blood` when it is missing. `--force` rewrites the generated files and the port
stub. It never touches the body of an existing port unless the port is still the stub.

## compare

```sh
blood-anything -C max compare
blood-anything -C max compare --case 4
```

Builds the package and replays the recording. `--case N` replays one case by its 1-based line
number. `--show N` limits how many mismatches print.

## infer

```sh
blood-anything -C max infer
```

Mines the recording for candidate clauses and appends new ones to `contracts.toml`.

## accept

```sh
blood-anything -C max accept --all
blood-anything -C max accept c1 c3
```

Moves candidates to accepted, freezes the accepted digest, and installs the clauses into
`port.blood` between the marker lines.

## gate

```sh
blood-anything -C max gate
blood-anything -C max gate --held-out 200 --held-out-seed 5
blood-anything -C max gate --simulated
```

Runs every check: `recording`, `behavior`, `held-out`, `contracts`, `build`, `tests`, `sources`.

`--held-out N` is 1 to 2^20; the default is every unrecorded input when the domain is small,
otherwise 10,000. `--held-out-seed N` fixes the sample. `--simulated` skips the contract check.

## explain

```sh
blood-anything -C max explain --case 4
blood-anything -C max explain -- 3 4
```

Shows what the original and the port do for one input, and whether they match. With an argument
list, the original is evaluated live.

## fuzz

```sh
blood-anything -C max fuzz --count 1000 --seed 3
```

Fresh inputs through both sides, beyond the recording. Prints the seed and the first mismatches.

## status

```sh
blood-anything -C max status
```

Where the project stands: cases, port state, clauses.

## audit

```sh
blood-anything -C max audit
```

The history of `record`, `accept` and `gate` runs from `blood/audit.jsonl`.

## report

```sh
blood-anything -C max report
```

Writes `REPORT.md` and `REPORT.card.txt` from the last gate.

## mutate

```sh
blood-anything -C max mutate
blood-anything -C max mutate --held-out 100 --limit 5
```

Plants small mistakes in the port body (`>=` becomes `>`, `==` becomes `!=`, a constant
changes), rebuilds, and replays. A mutant that still passes every recorded and held-out case
is a *survivor*: the checks did not notice that edit. Exits 1 while any survive.

## bench

```sh
blood-anything -C max bench --rounds 5
```

Times the original against the port. Startup is reported separately from the calls, because a
whole process per round is mostly startup; the per-case number is the difference between one
case and every case.

## mcp

```sh
blood-anything -C max mcp
blood-anything mcp --config
```

Runs a stdio Model Context Protocol server with ten tools: `status`, `record`, `scaffold`,
`infer`, `accept`, `compare`, `gate`, `explain`, `fuzz`, `doctor`. `--config` prints the
client configuration.

## guide

```sh
blood-anything guide
blood-anything guide blood
blood-anything guide errors
blood-anything guide porting
```

Prints the pages that teach an agent this tool and Blood.

## doctor

```sh
blood-anything doctor
blood-anything -C max doctor
```

Checks `blood`, `python3` and `rustc`, and reports the project and worker.

## selftest

```sh
blood-anything selftest
blood-anything selftest --only wrong
```

Runs one honest port and three cheats through the gate. Needs `blood` on `PATH`.
