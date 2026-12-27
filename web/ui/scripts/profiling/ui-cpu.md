# IronSmith UI CPU benchmark

## Crowded battlefield with 20 flyers

The new benchmark puts 32 permanents on each side of the table. All 64 fit without scrolling. Twenty creatures fly with independent shadows and ten of the eleven cards in hand have animated playable glows. The benchmark checks that each glow, creature and shadow moves and each shadow changes opacity in both measurement windows.

The comparison uses production builds of `78e7fc8ee` and the updated battlefield camera on Apple M3, Chrome 159.0.8154.113, ANGLE Metal, 1440 × 900 at DPR 1. Both use local assets and block external requests for card art. Each fresh headless Chrome session settles for 15 seconds before two consecutive 10-second samples. The order was previous, updated, updated, previous, previous, updated.

| Median of three 20-second runs | Previous | Updated |
| --- | ---: | ---: |
| GPU process CPU per drawn frame | 14.90 ms | 8.63 ms |
| GPU process CPU time | 3.256 s | 1.587 s |
| All Chrome processes CPU time | 5.206 s | 3.285 s |
| Compositor frames drawn | 220 | 178 |

**GPU process CPU per frame fell 42.1%.** Chrome drew 236, 185 and 220 frames before and 178, 174 and 502 after. Both versions target 25 fps, but only one run sustained that rate. The unequal frame counts make the raw CPU totals less useful for estimating savings. Each per-frame figure is the median of the three individual ratios. The harness counts Chrome compositor `DrawFrame` events without adding an animation loop to the page.

To control for startup differences, a second comparison switched only the camera wrapper between `preserve-3d` and `flat` within each of two loaded matches. Each match used four pairs of five-second windows, allowing 950 ms to settle before each window. The second match reversed the order. All eight pairs used less GPU process CPU time with the change.

| Same-match totals over 40 seconds per setting | Previous | Updated | Change |
| --- | ---: | ---: | ---: |
| GPU process CPU time | 6.572 s | 4.399 s | −33.1% |
| All Chrome processes CPU time | 9.745 s | 8.173 s | −16.1% |
| Compositor frames drawn | 410 | 502 | +22.4% |
| GPU process CPU per drawn frame | 16.03 ms | 8.76 ms | −45.3% |

Two five-second windows in the first match each drew exactly 46 frames. GPU process CPU time was 830 ms with the original camera and 471 ms with the updated one. The frame counts varied with system load, so these results do not establish a fixed frame rate improvement.

The orthographic camera positions all cards at the same depth. Keeping them on one plane lets Chrome composite the flyers and their shadows without an extra rendering pass for each pair. Separate traces showed 35.5 passes per frame with the original camera, 15.4 with the change and 35.6 after reverting it. At three matched animation times, card positions, shadow geometry, opacity, blur and glow transforms were identical. The hand matched pixel for pixel. No color channel differed by more than 2 out of 255 anywhere in the viewport.

Run from `web/ui` with the same harness on both versions. Add the `table` and `warm` values in each run's `metrics.json`, then divide total `GPU` milliseconds by total `drawnFrames`.

```sh
PROFILE_CROWDED=1 PROFILE_OUTPUT=/tmp/ironsmith-crowded node scripts/profiling/ui-cpu.mjs
PROFILE_CROWDED=1 PROFILE_OUTPUT=/tmp/ironsmith-repeat node scripts/profiling/ui-cpu.mjs /tmp/ironsmith-crowded/app
```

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
