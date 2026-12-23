# Porting one function

## Pick the signature

```sh
blood-anything init . --lang python --file original.py --fn max_u64 --sig "(a: u64, b: u64) -> u64"
```

Types: `u8`, `u16`, `u32`, `u64`, `i8`, `i16`, `i32`, `i64`, `f32`, `f64`, `bool`, `str`.
One to three parameters.

## Record

```sh
blood-anything record --cases 64 --seed 1
```

The edge values come first (0, 1, the maximum, powers of two, the boundaries of each width),
then seeded random inputs. `--exhaustive` enumerates the whole domain when it fits.

## Write the port

```blood
pub fn port(a: u64, b: u64) -> u64 fails { PortError }
    ensures { r => r >= a && r >= b }
{
    if a >= b { a } else { b }
}
```

Raise `PortError { message }` for an input the original rejects.

## Check

```sh
blood-anything gate --held-out 200 --held-out-seed 5
blood-anything explain -- 3 4
blood-anything fuzz --count 1000
blood-anything mutate
blood-anything bench
```

## What the statuses mean

- `behavior: pass` — the port matched the original on recorded and held-out inputs.
- `verification: checked` — every accepted clause held at run time on every replayed input.
- There is no `proved`. Blood's contracts are runtime checks.
