# IronSmith UI CPU benchmark

## Animated battlefield and GPU process

This follow-up compares the previous optimization in `5ec579d9e` with the card filter changes. It uses the same hardware and puzzle as the full benchmark below. Each of six fresh Chrome sessions measured two consecutive 10-second intervals after warmup. The order was previous, updated, updated, previous, previous, updated. The figures below are medians of the three 20-second totals for each build.

| CPU time during 20 seconds of idle gameplay | Previous | Updated | Change |
| --- | ---: | ---: | ---: |
| Chrome GPU process | 5.205 s | 3.086 s | −40.7% |
| All Chrome processes | 6.953 s | 4.567 s | −34.3% |
| Renderer main thread | 0.177 s | 0.183 s | +0.006 s |

GPU process CPU time ranged from 4.841 to 5.593 seconds before and 2.778 to 3.103 seconds after. Main-thread samples overlapped. The GPU process number counts CPU work coordinating rendering. It cannot tell us how busy the GPU hardware was.

Cards used to apply brightness and saturation filters at their neutral values even while idle. Damage and control changes now apply their filters only during the flash. Power/toughness and group badges retain their tinted backgrounds without blurring the scene underneath them.

Separate 2.4-second Chrome traces recorded 60 frames each. Chrome's `DirectRenderer::DrawRenderPass` count fell from 3,643 to 523, or 60.7 to 8.7 passes per frame. The six animated glows, flying card and shadow kept their existing timing. The benchmark checks the glow, flight, shadow position and opacity at the boundaries of both intervals.

Use `PROFILE_IDLE=1` with the commands below to repeat the idle comparison. Add the `table` and `warm` values in each run's `metrics.json` before taking medians. The `GPU` and `cpu` fields are in milliseconds.

## Full benchmark before the card filter changes

The comparison uses production builds of `a3fbdae91` and `5ec579d9e`. Each build ran three times in fresh headless Chrome 159.0.8154.113 sessions at 1440 × 900, DPR 1, on Apple M3 with hardware acceleration (ANGLE Metal). Both builds used the same local WASM, assets, Modern catalog and two-player puzzle. The trial order was optimized, original, original, optimized, optimized, original. The puzzle starts with 27 permanents and seven cards in hand. External HTTPS requests were blocked.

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
