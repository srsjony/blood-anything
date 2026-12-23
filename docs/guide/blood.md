# Blood in one page

Blood is a systems language with Rust-like syntax. It is not Rust. The differences that
matter when you write a port:

## Locals

```blood
let i: u64 = 0        // mutable by default; `let mut` is refused
i += 1
```

## Functions

```blood
pub fn port(a: u64, b: u64) -> u64 fails { PortError } {
    if a >= b { a } else { b }
}
```

`fails { E }` lists the failures the function may raise. `?` propagates one, `??` turns one
into a default, `try { ... } catch { ... }` handles one.

## Strings

No `+` on `str`. Interpolate, or append to an owned copy:

```blood
"${a}${b}"
let s = a.clone(); s.push(b)
```

## Option and Result

```blood
let x: Option<u64> = .Some(42)
if x is .Some(v) { v } else { 0 }
```

Write `.Some(x)`, not `Option.Some { value: x }`.

## Closures

```blood
xs.filter { x => x.ok }
```

Not `|x| x.ok`.

## Tests

```blood
test "adds" {
    assert add(2, 3) == 5
}
```

`blood test` runs them and skips what cannot have changed. `blood check` checks types and
ownership; `blood lint` lints.

## Errors

The compiler names the rule: `old_syntax`, `dot_call`, `unhandled_failure`, `type_mismatch`,
`moved_read_param`. Read the message; it usually prints the fix.
