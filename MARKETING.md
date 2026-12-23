# Marketing kit for blood-anything

Copy-paste posts for the places where the repo should be announced. Each one is written to
be posted as-is. The repo URL is https://github.com/srsjony/blood-anything

## X (Twitter)

**Single post**

```
blood-anything: port one function to Blood, compare it against the original, and gate the result.

- records the original's behavior, replays it against the Blood port
- mines requires/ensures clauses, installs the ones you accept
- held-out inputs, mutation testing, benchmarks, MCP

https://github.com/srsjony/blood-anything
```

**Thread (4 posts)**

1. I built blood-anything: port one function to Blood, compare it against the original, and gate the result. It records the original's behavior, replays it against the Blood port, and tells you exactly where the two differ. https://github.com/srsjony/blood-anything

2. Blood's requires/ensures are runtime contracts, not a proof system. So this tool never says "proved". It says checked: every accepted clause held while the port ran every recorded and held-out input. Smaller claim, but it can back it with evidence.

3. 19 commands: record, scaffold, infer, accept, gate, explain, fuzz, mutate, bench, mcp, guide. 12 types: u8-u64, i8-i64, f32, f64, bool, str. 7 gate checks. 3 worked examples. Verified against Blood 0.0.20: selftest 4/4, 28 unit tests.

4. Install: cargo install --path . then blood-anything selftest. MIT licensed. Unofficial, not affiliated with Anomaly. https://github.com/srsjony/blood-anything

## Reddit

**r/ProgrammingLanguages**

Title: `blood-anything: port a function to Blood, compare it against the original, gate the result`

```
I built a small Rust CLI for porting one pure function to Blood (https://github.com/anomalyco/blood) and checking the port.

The loop: record the original's behavior on sampled inputs, write the Blood port, replay the recording against it, mine requires/ensures clauses from the recording, install the ones you accept, and gate the result.

What the gate checks: recording freshness, behavior on recorded cases, held-out inputs the recording never saw, contracts at run time, build, tests, and a sources check that refuses a hard-coded answer table.

Blood's requires/ensures are runtime contracts, not a proof system, so the tool never says "proved". It says "checked": every accepted clause held while the port ran every recorded and held-out input.

Also: mutation testing (plant mistakes in the port, a survivor is a gap in the checks), a benchmark that separates startup from the calls, a stdio MCP server, and an agent guide.

19 commands, 12 types (u8-u64, i8-i64, f32, f64, bool, str), 3 worked examples, 28 unit tests, selftest 4/4 against Blood 0.0.20.

https://github.com/srsjony/blood-anything

MIT. Unofficial, not affiliated with Anomaly.
```

**r/rust**

Title: `blood-anything: a Rust CLI that ports a function to Blood and gates the result`

```
A Rust CLI for porting one pure function to Blood and checking the port against the original.

- record: sample inputs, run the original twice, refuse nondeterminism
- scaffold: a Blood package, harness, tests, and a port stub
- infer/accept: mine requires/ensures clauses from the recording
- gate: recording, behavior, held-out, contracts, build, tests, sources
- mutate: plant mistakes in the port; a survivor is a gap in the checks
- bench: original vs port, startup separated from the calls
- mcp: a stdio MCP server with ten tools

Floats travel as exact bit patterns and strings as hex bytes, because serde_json's float parser is not correctly rounded and a decimal round-trip loses a bit.

https://github.com/srsjony/blood-anything
```

## Hacker News (Show HN)

Title: `Show HN: blood-anything – port a function to Blood, compare it, gate the result`

```
blood-anything records what a function does, replays that recording against a Blood port, and gates the result.

Blood's requires/ensures are runtime contracts, not a proof system, so the tool never says "proved". It says "checked": every accepted clause held while the port ran every recorded and held-out input.

The gate runs seven checks: recording freshness, behavior on recorded cases, held-out inputs the recording never saw, contracts at run time, build, tests, and a sources check that refuses a hard-coded answer table. There is also mutation testing (plant mistakes in the port; a survivor is a gap in the checks), a benchmark that separates startup from the calls, a stdio MCP server, and an agent guide.

19 commands, 12 types, 3 worked examples, 28 unit tests, selftest 4/4 against Blood 0.0.20.

https://github.com/srsjony/blood-anything
```

## Dev.to

Title: `Port a function to Blood and gate the result with blood-anything`

```markdown
Blood is a young systems language. Porting a function to it by hand is easy to get subtly wrong: the port compiles, the tests pass, and one edge case still differs.

blood-anything records what the original does, replays that recording against the Blood port, and gates the result.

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

## What the gate checks

| Check | Fails when |
| --- | --- |
| recording | the original or the signature changed since record |
| behavior | any recorded case differs |
| held-out | any fresh input differs |
| contracts | any accepted clause traps, or none is accepted |
| build | blood build fails |
| tests | the generated Blood tests fail |
| sources | the port is the stub, or it hard-codes the recording |

## Why "checked", not "proved"

Blood's requires and ensures are runtime contracts. A clause that held on 264 inputs is evidence about those 264 inputs, not a proof about all inputs. So the tool reports checked, and every report ends with `not proved: equivalence with the original`.

https://github.com/srsjony/blood-anything
```

## GitHub

- Announcement discussion: https://github.com/srsjony/blood-anything/discussions/1
- Release: https://github.com/srsjony/blood-anything/releases/tag/v0.1.0
- Profile README: https://github.com/srsjony/srsjony

## Where these were posted

| Place | Status | URL |
| --- | --- | --- |
| X | posted | https://x.com/SrsJony/status/2135807170465898593 |
| r/coolgithubprojects | posted | https://www.reddit.com/r/coolgithubprojects/comments/1ys0yk6/ |
| GitHub Discussions | posted | https://github.com/srsjony/blood-anything/discussions/1 |
| GitHub profile README | updated | https://github.com/srsjony/srsjony |
| GitHub release v0.1.0 | published with the macOS arm64 binary | https://github.com/srsjony/blood-anything/releases/tag/v0.1.0 |
| r/rust | removed by moderators (self-promotion rule) | https://www.reddit.com/r/rust/comments/1ys0p3p/ |
| r/ProgrammingLanguages | not posted: the subreddit bans AI-built projects with a permanent ban | |
| r/SideProject | queued: Reddit rate limit, 8 minutes | |
| Hacker News | not posted: not signed in | |
| Dev.to | not posted: needs a new account and a GitHub OAuth grant | |
| LinkedIn | not posted: not signed in | |

### Notes on the removals

- r/rust removed the post within 3 minutes. The subreddit's self-promotion rule does not
  allow a project launch post from a new account.
- r/ProgrammingLanguages shows an explicit notice: "projects built using an LLM/AI are not
  welcomed and sharing such projects will result in a permanent ban." The draft was closed
  without posting.
- r/coolgithubprojects requires an AI disclosure in the body, which the post includes.
