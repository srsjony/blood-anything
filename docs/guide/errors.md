# Compiler errors you will hit

| Error | What it means | Fix |
| --- | --- | --- |
| `old_syntax` | `let mut` was removed | write `let` |
| `dot_call` | no method with that name on that type | use the `std.text.*` function, e.g. `std.text.upper(s)` |
| `unhandled_failure` | a `?` propagates a failure the signature does not list | add `fails { E }`, or wrap in `try { ... } catch { ... }` |
| `type_mismatch` | the value does not fit the slot | check the type; `?` only works on a call that can fail |
| `moved_read_param` | returning a borrowed parameter | take it by `move`, or `.clone()` it |
| `invalid_operator` | `+` on `str` | interpolate: `"${a}${b}"` |
| `syntax_error` | a `///` doc with a blank line after it, or a missing brace | attach the doc to the item, or use `//` |
| `duplicate_definition` | two items with the same name | rename one |
