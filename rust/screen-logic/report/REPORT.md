## `screen-logic` in Rust

![screen-logic report card](card.svg)

| | |
| --- | --- |
| Unit | `verify/reference/settings-draft.ts` (TypeScript/JavaScript) |
| Comparison | exact |
| Recorded cases matched | 1424 / 1424 |
| Speedup, call included | 10x slower (geometric mean) |
| Fallback to the original | 0.0% (0 of 1424 recorded cases) |
| Switched on | off |
| End state | not chosen |

Note: error messages not compared: 21 recorded errors checked by class only ('record --messages' compares the text too)

| Function | Cases | Original per call | Rust per call | Speedup |
| --- | ---: | ---: | ---: | ---: |
| `visibleOrder` | 202 | 42 ns | 514 ns | 12x slower |
| `draftDirty` | 206 | 20 ns | 519 ns | 26x slower |
| `moveFavorite` | 212 | 57 ns | 499 ns | 8.8x slower |
| `savePayload` | 204 | 48 ns | 904 ns | 19x slower |
| `backupMappings` | 200 | 227 ns | 1.7 µs | 7.4x slower |
| `backupUnavailable` | 200 | 185 ns | 894 ns | 4.8x slower |
| `restoreEnabled` | 200 | 176 ns | 1.1 µs | 6.2x slower |

Measured with `rust-anything report` on Apple M5 Pro, 15 cores, macOS: `diff` replays every recorded case, `bench` times them on both sides as callers call them. Reproduce: `rust-anything diff` and `rust-anything bench` in the crate folder.
