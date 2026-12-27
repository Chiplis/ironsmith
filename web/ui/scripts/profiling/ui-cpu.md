# IronSmith UI CPU benchmark

The comparison uses production builds of `a3fbdae91` and the optimized workspace. Each build ran three times in fresh headless Chrome 159.0.8154.113 sessions at 1440 × 900, DPR 1, on Apple M3 with hardware acceleration (ANGLE Metal). Both builds used the same local WASM, assets, Modern catalog and two-player puzzle. The trial order was optimized, original, original, optimized, optimized, original. The puzzle starts with 27 permanents and seven cards in hand. External HTTPS requests were blocked.

| Workload | CPU s before | CPU s after | Saved | Main ms before | Main ms after | Saved |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Idle board with six playable cards and a flyer (10 seconds) | 3.961 | 3.668 | 7% | 890 | 79 | 91% |
| Same board with reduced motion (3 seconds) | 0.215 | 0.021 | 90% | 99 | 2 | 98% |
| Hover over 12 battlefield cards | 2.442 | 2.095 | 14% | 682 | 546 | 20% |
| Sweep across the hand in both directions | 1.701 | 1.492 | 12% | 477 | 345 | 28% |
| Drag, cast and resolve Memnite | 3.973 | 3.693 | 7% | 859 | 656 | 24% |
| Activate Seal of Fire, target and destroy a creature | 5.176 | 4.732 | 9% | 1220 | 982 | 20% |
| Idle lobby over the live match (3 seconds) | 1.589 | 0.045 | 97% | 252 | 2 | 99% |
| Open, search, scroll and import a Modern deck | 6.349 | 4.083 | 36% | 1852 | 1219 | 34% |
| All measured intervals | 25.470 | 20.031 | 21% | 6354 | 3850 | 39% |
| Interactive intervals only | 19.778 | 15.991 | 19% | 5103 | 3755 | 26% |

Each cell shows the median of three trials. Totals use the median of each run's sum. The complete measured intervals took 38.178 seconds before and 38.207 seconds after. Setup, navigation between scenarios, warmup and benchmark startup are excluded. The catalog exercise requested 775 deck details before and 380 after. The automated player scrolls through ten wheel events with a fixed delay, so the exact number of rows prefetched can vary.

Animated idle varies with compositor scheduling. Its three samples were 3.840, 3.961, 4.006 CPU seconds before and 3.668, 3.241, 4.067 CPU seconds after. Main-thread style recalculations in that interval fell from 899 to 49. The hand keeps the full 96-frame loop at 25 fps. Flying still uses a separate path per card, with a constant shadow blur.

The idle tradeoff is visible in Chrome's GPU process. Its median CPU time rose from 2.262 to 2.796 seconds over ten seconds of animation, offsetting some of the renderer savings. The two sets of total CPU samples overlap. Treat the 7% difference as an estimate for this machine. In a separate trial with six active shield effects, disabling the shadow blur or changing how the canvas copied the effects produced no consistent savings.

Chrome DevTools Protocol reports cumulative process CPU time through `SystemInfo.getProcessInfo`. The benchmark sums CPU time across Chrome processes, including the CPU work of the GPU process. This can exceed elapsed time when threads work in parallel. It does not measure GPU execution time, energy or a system-wide CPU percentage. The main-thread column uses renderer `Performance.getMetrics` task time with `threadTicks`. Timed runs have JS sampling off. Results vary with the browser, machine and deck catalog.

## Reproducing the workload

From `web/ui`, use an environment with the game's local assets, generated WASM, installed UI dependencies and Chrome. Copy this same harness into `scripts/profiling/` on the older revision before running it. Give each build and repeat a fresh output directory. The script creates a production build and symlinks the public assets. Keep the public data unchanged across trials.

```sh
PROFILE_OUTPUT=/tmp/ironsmith-first node scripts/profiling/ui-cpu.mjs
PROFILE_OUTPUT=/tmp/ironsmith-repeat node scripts/profiling/ui-cpu.mjs /tmp/ironsmith-first/app
```

Each output directory includes `metrics.json`. Add `PROFILE_CPU=1` for separate diagnostic runs with a JavaScript profile per scenario. To use bundled Chromium, set `PROFILE_CHANNEL=chromium` on both builds and record the reported graphics backend. The harness checks the starting board, playable lights, spell resolution, opposing creature removal, deck import and resumption of animated lights after closing the lobby.
