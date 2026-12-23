<p align="center">
  <img src="docs/assets/logo.png" width="120" height="120" alt="blood-anything: a droplet with a checkmark">
</p>

<h1 align="center">blood-anything</h1>

<p align="center"><b>Port it. Compare it. Check it.</b></p>

<p align="center">
<a href="https://github.com/srsjony/blood-anything/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/srsjony/blood-anything/ci.yml?branch=main&style=flat&colorA=111111&colorB=d7263c&label=CI" alt="CI status"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-111111?style=flat&colorA=111111&colorB=d7263c" alt="MIT license"></a>
<a href="https://github.com/anomalyco/blood"><img src="https://img.shields.io/badge/for-Blood-111111?style=flat&colorA=111111&colorB=d7263c" alt="Built for Blood"></a>
</p>

<p align="center"><sub>Unofficial. Not affiliated with or endorsed by Anomaly.</sub></p>

`blood-anything` is a small Rust CLI for porting one pure function to [Blood](https://github.com/anomalyco/blood) and checking the port. You record the original function (Python, or any executable that speaks the JSONL case protocol), write the Blood port by hand, replay recorded and held-out inputs against it, mine the recording for candidate `requires`/`ensures` clauses, install the ones you accept, and gate the result.

Scope is deliberately narrow: pure deterministic functions over `u8`, `u16`, `u32`, `u64`, `i8`, `i16`, `i32`, `i64`, `f32`, `f64`, `bool` and `str`, with one to three arguments.

## Why this exists

Blood's `requires` and `ensures` are **runtime** entry and exit contracts, not a static proof system. That changes what a porting tool should claim. `blood-anything` never says "proved". It says **checked**: every accepted clause held while the port ran every recorded and held-out input. That is a smaller claim, and it is one the tool can actually back with evidence.

## Try it without a Blood install

`selftest` needs the `blood` compiler on `PATH` (it really builds and runs the port). It runs one honest port and three cheats through the gate:

```sh
blood-anything selftest
```

```text
scenario   must fail    failed                   result
honest     none         none                     ok
wrong      behavior     behavior, held-out, contracts, tests ok
table      sources      behavior, held-out, contracts, tests, sources ok
stub       sources      behavior, held-out, tests, sources ok

4 of 4 scenarios behaved as expected
not proved: equivalence with the original
```

Each cheat (a wrong function, a hard-coded answer table, the untouched stub) must fail on the named check.

## Install

Building needs Rust 1.75 or newer. Python originals need `python3` on `PATH`; the gate needs the `blood` compiler.

```sh
cargo install --path .
# or from a clone:
cargo build --release
```

Install Blood from [anomalyco/blood](https://github.com/anomalyco/blood):

```sh
curl -fsSLO https://github.com/anomalyco/blood/raw/HEAD/tools/install/install.sh && sh install.sh
export PATH="$HOME/.blood/bin:$PATH"
blood --version
```

## Commands

Global options: `-C <DIR>` (project directory), `--worker <NAME>` (`local` or `fake`), `--json`. Exit codes: 0 pass, 1 a check failed, 2 usage or configuration error, 3 the Blood compiler is unavailable.

| Command | What it does | Flags |
| --- | --- | --- |
| `init <DIR>` | Write `blood-anything.toml` | `--lang python\|cmd`, `--file`, `--fn`, `--sig "(a: u64, b: u64) -> u64"` |
| `record` | Write `cases.jsonl` and the lock | `--cases N` (default 256, at most 2^20), `--seed N`, `--exhaustive` |
| `scaffold` | Generate the `blood/` workspace | `--force` |
| `compare` | Replay recorded cases against the port | `--case N`, `--show N` |
| `infer` | Mine candidate contracts from the recording | |
| `accept <id...>` | Install and freeze clauses | `--all` |
| `gate` | Run every check | `--simulated`, `--held-out N`, `--held-out-seed N`, `--show N` |
| `explain` | Show what both sides do for one input | `--case N` or `-- ARGS...` |
| `fuzz` | Fresh inputs through both sides | `--count N`, `--seed N`, `--show N` |
| `status` | Where the project stands | |
| `audit` | The history of record, accept and gate runs | |
| `report` | Write `REPORT.md` and a PR card | `--no-card` |
| `mutate` | Plant mistakes in the port; the gate must catch each one | `--held-out N`, `--limit N` |
| `bench` | Time the original against the port | `--rounds N` |
| `mcp` | Stdio MCP server so a coding agent can drive the tool | `--config` |
| `doctor` | Check tools and worker | |
| `selftest` | Honest port plus cheats | `--only NAME` |

## A full run

```sh
blood-anything init max --lang python --file original.py --fn max_u64 --sig "(a: u64, b: u64) -> u64"
cd max
cat > original.py <<'EOF'
def max_u64(a, b):
    return a if a >= b else b
EOF
blood-anything record --cases 64 --seed 1
blood-anything scaffold
blood-anything infer
blood-anything accept --all
# write the port in blood/src/port.blood, then:
blood-anything gate --held-out 200 --held-out-seed 5
```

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

held-out: 200 inputs, seed 5 (fixed)
not proved: equivalence with the original
```

## What the gate checks

| Check | Fails when |
| --- | --- |
| `recording` | `cases.jsonl` is missing, or the original or the signature changed since `record` |
| `behavior` | any recorded case differs from the original |
| `held-out` | any fresh input differs from the original |
| `contracts` | any accepted clause traps on any replayed input, or no clause is accepted |
| `build` | `blood build` fails |
| `tests` | the generated Blood tests fail |
| `sources` | the port is still the stub, or it holds 12+ integer literals (a hard-coded table) |

`behavior` and `verification` are separate statuses:

- `behavior: pass|fail` — the port agrees with the original on recorded and held-out inputs.
- `verification: checked|unchecked|failed|skipped` — whether the accepted clauses held at run time.

`gate --simulated` skips only the contract check. A port with no accepted clause fails `contracts` with exit 1.

## Stronger than a sample

Three checks go past "it matched on the inputs I ran":

- **`mutate`** plants small mistakes in the port (`>=` becomes `>`, `==` becomes `!=`, a
  constant changes) and rebuilds. A mutant that still passes every recorded and held-out case
  is a *survivor*: the checks did not notice that edit. `mutate` reports each one and exits 1
  while any survive.
- **`bench`** times the original against the port. Startup is reported separately from the
  calls, because a whole process per round is mostly startup; the per-case number is the
  difference between one case and every case.
- **`fuzz`** pushes fresh inputs through both sides beyond the recording, and prints the seed
  so a mismatch can be replayed.

## MCP

`blood-anything -C <dir> mcp` runs a stdio Model Context Protocol server with ten tools:
`status`, `record`, `scaffold`, `infer`, `accept`, `compare`, `gate`, `explain`, `fuzz`,
`doctor`. `blood-anything mcp --config` prints the client configuration:

```json
{"mcpServers":{"blood-anything":{"command":"blood-anything","args":["-C","/absolute/path/to/project","mcp"]}}}
```

## For coding agents

`AGENTS.md` is the short brief: the loop, what to edit, ten rules that prevent most mistakes,
and what each failing check means. `skills/blood-anything/SKILL.md` is the same material as a
loadable skill. `blood-anything guide` prints the long version.

## What is and is not checked

- Blood's `requires`/`ensures` are runtime contracts. A `checked` clause held on every input the gate ran. It is not a proof, and it says nothing about inputs nobody ran.
- `not proved: equivalence with the original` ends every report, because no sampling can establish it.
- The held-out seed is random unless you pass `--held-out-seed`; it is printed so a failure can be replayed.
- `infer` proposes clauses from the recording. Recorded cases suggest contracts; they never establish them. Read each clause before you accept it.
- The port is yours. `blood-anything` never edits the body of `port.blood`; it only replaces the block between the `blood-anything:contracts-begin` and `blood-anything:contracts-end` markers.

## Layout of a project

```text
max/
  blood-anything.toml      # signature, original file, workers
  blood-anything.lock      # hashes binding the recording to the original
  cases.jsonl              # one recorded call per line
  contracts.toml           # candidate, accepted and checked clauses
  original.py              # the original function
  blood/
    package.blood          # the generated Blood package
    src/port.blood         # your port: the only file you edit
    src/harness.blood      # generated: stdin -> port -> stdout
    src/port_tests.blood   # generated: recorded cases as Blood tests
    audit.jsonl            # every record, accept and gate result
```

## The case protocol

`record` speaks JSONL to the original. A `cmd` original is any executable that reads one request per line on stdin and writes one case per line on stdout:

```json
{"args": [3, 4]}
{"fn": "max_u64", "args": [3, 4], "ok": 4}
{"fn": "max_u64", "args": [1, 0], "error": "ValueError: ..."}
```

`lang = "python"` uses the embedded driver, which imports the file and calls the function.

## Workers

- `local` (default) runs the `blood` compiler on this machine.
- `fake` runs nothing; it exists so configuration can be tested without a compiler.

Set a worker per project in `blood-anything.toml`:

```toml
[worker]
kind = "local"
blood = "/path/to/blood"
```

## CI

The workflow definition lives in [`ci/ci.yml.template`](ci/ci.yml.template): build, test,
clippy, fmt, and the selftest against a real Blood install. GitHub only accepts a workflow
file from a token with the `workflow` scope, so enable it once from a clone:

```sh
gh auth refresh -h github.com -s workflow
sh ci/enable-ci.sh
```

`sh ci/enable-ci.sh` copies the template to `.github/workflows/ci.yml`, commits, and pushes.

## Privacy

`blood-anything` runs on your machine. It sends no code, recordings or results anywhere, collects no telemetry, and needs no account. What reaches the network is what you run: Cargo when you build, and Blood when it updates.

## License

MIT. See [LICENSE](LICENSE). Blood is MIT licensed by Anomaly; this project is unofficial and not affiliated with or endorsed by them.
