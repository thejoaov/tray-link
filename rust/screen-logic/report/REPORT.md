## `screen-logic` in Rust

![screen-logic report card](card.svg)

| | |
| --- | --- |
| Unit | `verify/reference/settings-draft.ts` (TypeScript/JavaScript) |
| Comparison | exact |
| Recorded cases matched | 824 / 824 |
| Speedup, call included | 10x slower (geometric mean) |
| Fallback to the original | 0.0% (0 of 824 recorded cases) |
| Switched on | off |
| End state | not chosen |

| Function | Cases | Original per call | Rust per call | Speedup |
| --- | ---: | ---: | ---: | ---: |
| `visibleOrder` | 202 | 41 ns | 520 ns | 13x slower |
| `draftDirty` | 206 | 84 ns | 524 ns | 6.2x slower |
| `moveFavorite` | 212 | 51 ns | 469 ns | 9.2x slower |
| `savePayload` | 204 | 50 ns | 828 ns | 17x slower |

Measured with `rust-anything report` on Apple M5 Pro, 15 cores, macOS: `diff` replays every recorded case, `bench` times them on both sides as callers call them. Reproduce: `rust-anything diff` and `rust-anything bench` in the crate folder.
