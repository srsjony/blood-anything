# Examples

Two worked ports. Each directory is a complete `blood-anything` project: run the commands from
inside it with the `blood` compiler on `PATH`.

## `max`

`max_u64(a, b)` returns the larger of two unsigned 64-bit integers.

```sh
cd max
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

not proved: equivalence with the original
```

The four accepted clauses were mined from the recording:

```blood
ensures { r => r >= a }
ensures { r => r >= b }
ensures { r => r == a || r == b }
ensures { r => r >= a && r >= b }
```

## `div`

`div_u64(a, b)` divides, and raises `ZeroDivisionError` when `b` is zero.

```sh
cd div
blood-anything gate --held-out 200 --held-out-seed 5
```

```text
behavior: pass
verification: checked

recording  pass  64 cases, original unchanged since recording
behavior   pass  64/64 recorded cases match
held-out   pass  200/200 fresh inputs match (seed 5)
contracts  pass  2 accepted clauses held on 264 replayed inputs (guards refused inputs the original rejected)
build      pass  blood build succeeded
tests      pass  24 passed, 0 failed, 0 refused
sources    pass  port implemented, 8 integer literals

not proved: equivalence with the original
```

This example shows the `requires` path. `infer` proposed `requires b != 0` because every recorded
input with `b == 0` made the original raise. The port keeps the guard and also raises `PortError`:

```blood
pub fn port(a: u64, b: u64) -> u64 fails { PortError }
    requires b != 0
    ensures { r => r <= a }
{
    if b == 0 { fail PortError { message: "division by zero" } }
    a / b
}
```

When the guard refuses `b == 0`, Blood traps with `requires_violation`. The gate counts that as a
match, because the original rejected the same input. A trap on an input the original answered
would be a violation.

## `clamp`

`clamp_i64(x, lo, hi)` clamps `x` into `[lo, hi]`, and raises `ValueError` when `lo > hi`.
This example exercises signed integers and a signed `requires` clause.

```sh
cd clamp
blood-anything gate --held-out 100 --held-out-seed 5
```

```text
behavior: pass
verification: checked

recording  pass  64 cases, original unchanged since recording
behavior   pass  64/64 recorded cases match
held-out   pass  100/100 fresh inputs match (seed 5)
contracts  pass  1 accepted clauses held on 164 replayed inputs (guards refused inputs the original rejected)
build      pass  blood build succeeded
tests      pass  24 passed, 0 failed, 0 refused
sources    pass  port implemented, 8 integer literals

not proved: equivalence with the original
```

`infer` proposed `requires lo <= hi` because every recorded input with `lo > hi` made the
original raise. The port keeps the guard and raises `PortError` too.

## Reproducing

Both directories were produced by the commands in the main README:

```sh
blood-anything init . --lang python --file original.py --fn max_u64 --sig "(a: u64, b: u64) -> u64"
blood-anything record --cases 64 --seed 1
blood-anything scaffold
blood-anything infer
blood-anything accept --all
# write the port in blood/src/port.blood
blood-anything gate --held-out 200 --held-out-seed 5
```
