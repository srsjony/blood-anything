# Contributing

Thanks for helping. Small, focused changes are easiest to review.

## Build and test

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

The selftest needs the Blood compiler on `PATH`:

```sh
blood-anything selftest
```

## What to keep true

- **No claim bigger than the evidence.** Blood's contracts are runtime checks. The strongest
  status is `checked`. Do not add `proved` without a proof system behind it.
- **Every report ends with `not proved: equivalence with the original`.**
- **The port is the user's.** `blood-anything` edits only the block between the contract markers
  in `port.blood`. Do not touch the body.
- **Recorded cases suggest clauses; they never establish them.** `infer` proposes, `accept` is
  the human decision.
- **The gate's checks stay independent.** A failure in one check must not hide another.

## Adding a check

1. Add its name to `CHECKS` in `src/gate.rs`.
2. Compute its status and detail in `gate()`.
3. Add a cheat to `SCENARIOS` in `src/selftest.rs` that must fail on it, and run `selftest`.
4. Document it in `README.md` and `docs/honesty.md`.

## Adding a scalar type

1. Add the variant to `ScalarType` in `src/model.rs`, with `accepts`, `max`, `Display` and
   `FromStr`.
2. Add its parse expression to `parse_expr` in `src/scaffold.rs`.
3. Add edge values in `src/domain.rs`.
4. Extend the selftest with a function over the new type.

## Reporting a bug

Include the command, the output, `blood-anything --version`, `blood --version`, and your OS.
