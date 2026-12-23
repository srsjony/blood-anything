# Honesty

What each status means, and what it does not.

## `behavior: pass`

The port returned the same value as the original, or both rejected the input, on every recorded
case and every held-out input the gate drew.

It does not mean the port agrees with the original on inputs nobody ran. Sampling cannot establish
equivalence. That is why every report ends with:

```text
not proved: equivalence with the original
```

## `verification: checked`

Every accepted clause held at run time while the port ran every recorded and held-out input.

`checked` is not `proved`. Blood's `requires` and `ensures` are runtime entry and exit contracts:
they are evaluated when the function is called and when it returns. A clause that held on 264
inputs is evidence about those 264 inputs. It is not a proof about all inputs.

## `verification: unchecked`

Behaviour passed, but no clause was accepted, so the contract check did not run. Run `infer` and
`accept --all` to get `checked`.

## `verification: failed`

A check failed: the recording went stale, the port differed, a clause trapped, the build failed,
the tests failed, or the sources check refused the port.

## What the gate does not check

- **Equivalence.** No sampling does. The held-out inputs reduce the chance a wrong port slips
  through; they do not remove it.
- **Termination.** A port that loops forever on an input the gate never ran is not caught.
- **Performance.** Nothing here measures speed.
- **The original's correctness.** The original is the reference. If it is wrong, the port is
  wrong in the same way.
- **Clause completeness.** `infer` proposes from templates. It can miss a true contract, and it
  can propose a clause that holds on the recording but is not what the function promises. Read
  before you accept.

## The held-out seed

The held-out sample is drawn with a random seed unless `--held-out-seed` fixes it. The seed is
printed so a failure can be replayed exactly:

```sh
blood-anything gate --held-out 200 --held-out-seed 5
```

A fixed seed is reproducible; a random one is harder to game. Both are printed.

## The sources check

`sources` fails when the port is still the generated stub, or when it holds 12 or more integer
literals. The literal count is a heuristic: a legitimate port with many constants can trip it.
When that happens, the detail line says how many literals were counted, and the check is one line
in `src/gate.rs` if you want to change the threshold for your project.
