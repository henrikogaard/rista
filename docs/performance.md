# Native performance checks

Use a dedicated macOS desktop with a visible window. Let builds, other GUI tests and heavy background work finish first. The runner creates the fixtures under a new temporary directory for each repetition, copies the executable there and starts each process with a fresh home, preferences and temporary directory. It leaves the synthetic vaults and per-process logs in the printed directory for inspection. No personal vault or screen automation permission is needed.

```sh
cargo build --locked --features perf-probe
python3 scripts/dev/performance.py "${CARGO_TARGET_DIR:-target}/debug/rista" --runs 3 > results.jsonl
```

Use Python 3.9 or newer. The feature is off in normal builds. For a light appearance smoke run add `--appearance light --runs 1` in place of `--runs 3`. Compare the same computer, window size, appearance, dependency lockfile, profile and workload. Keep the JSON lines and record the revision with `git rev-parse HEAD`. Use these machine-specific limits only on comparable hardware, outside shared CI.

## Workload

Each repetition starts two fresh processes with one executable copy, small vault first. The first launch of a copied executable can take longer, so compare each size only to itself. The small vault has 100 station notes in 20 directories and the large vault has 5,000. Each has a short hub note, a 40,744-byte Markdown note with 128 sections and 257 Live blocks, and one two-view Base. Total input sizes are 53,547 and 704,587 bytes. The station notes have aliases, tags, open tasks, a numeric rank, status and a deterministic distribution of links and search terms.

- **Startup** runs from just before process creation through the first vault frame. Initial indexing, measured inside that interval, includes the file tree, content indexes and watcher setup. These are cold app starts with a fresh profile. Fixture generation and copying the binary precede the timer and may warm filesystem caches. The [phases](#startup-phases) say where the time goes.
- **Editor** measures opening each note, three round trips between open tabs, 40 single-character Live keystrokes, Command-S and 40 wheel events of 160 pixels. The probe checks the active path, exact UTF-8 buffer and saved bytes, and movement after each scroll. It times three separate parses of the same long note and checks block count and final line number.
- **Interactions** are timed three ways, described under [work and waiting](#work-and-waiting): the handling, the frame's layout and paint, and the time until the frame has been shown.
- **Search** runs the project's background search service for `tag:field northernneedle` with an empty cache, again warm and again after 20 external changes. It checks every result path (5 or 250 initially, one fewer after the burst). Timings exclude the dialog's debounce and snippet drawing. Backlinks to the hub are checked against every expected source before and after the burst.
- **Watcher** starts when the app requests a burst from the Python process. It switches tabs while the writes arrive, waits for all 20 new tags, and verifies that two backlinks disappeared. A separate external edit changes the active hub. The timer ends after its exact text reaches a clean, conflict-free buffer. Both intervals include filesystem delivery and the watcher's wait: 250 ms for the burst, and 100 ms for the one note written in place.
- **Bases** opens the table of the ten highest odd ranks, then switches to the ten lowest even ranks using the same row cache. Timings include rendering. The probe verifies each row path in order.
- **Memory** is resident set size in MiB. The runner samples steady RSS via `ps` after one second idle on the second Base view. Peak is the process lifetime high-water mark reported by macOS `wait4`. This excludes other processes and does not separately measure GPU memory.

A failed assertion, missed watcher notification, timeout or abnormal exit fails the run. Each JSON line represents one process. Repeated actions report their within-process median. The full per-action samples are in that process's `app.log`.

## Work and waiting

Opening, switching, typing, saving, scrolling and changing a Base view each report three numbers.

| Name | What it times |
| --- | --- |
| `typing_handle` | The dispatch of the key and everything it runs before it returns: the edit, the listeners and the effects they start. |
| `typing_frame` | The layout and paint of the frame that follows. The probe draws that frame itself at the point where GPUI would, so no wait for the display is in the number. Sending the finished frame to the GPU is not in it either. |
| `typing` | From the dispatch until that frame has been shown. This waits for the display twice, so it is a multiple of the refresh interval and says little about the work. |

The first two are the app's own work. Use them to judge a change to the editor. The third is what the tables below hold for the interaction rows, and on a display that refreshes slowly it is the same number whatever the app does: on the reference Mac mini two frames with nothing to draw take 67 to 102 ms. Keep it as a check that the frame arrives at all.

Typing and scrolling repeat 40 times, so each JSON line also has `typing_handle_p95`, `typing_frame_p95`, `scroll_handle_p95` and `scroll_frame_p95`. The other interactions report the median of their few repeats.

`--budget` fails the run when the median across runs of one of those four is over its budget: 2 ms to handle a key or a wheel step, and 8 ms for the frame, which leaves a 120 Hz display its interval. The budgets are targets for a release build (`cargo build --release --locked --features perf-probe`), not measured ceilings. The first run, below, meets both handling budgets and misses both frame budgets, so `--budget` fails until a frame of the long note costs less.

### First run with the three timings

Measured 19 December 2026 on the reference Mac mini with macOS 27.0, a release build of the probe and three runs in the dark window, with 99% of the CPU idle before the start. Each cell is the median of the three runs, in milliseconds.

| Interaction | 100 handle | 100 frame | 5,000 handle | 5,000 frame |
| --- | ---: | ---: | ---: | ---: |
| Open hub | 0.75 | 5.2 | 1.07 | 7.2 |
| Open long note | 12.7 | 37.3 | 8.9 | 30.3 |
| Switch to long note | 0.38 | 37.6 | 0.34 | 32.2 |
| Type a character | 0.31 | 22.0 | 0.28 | 21.9 |
| Type a character, 95th percentile | 0.41 | 30.8 | 0.36 | 31.7 |
| Save | 40.6 | 17.9 | 43.9 | 22.0 |
| Scroll | 0.04 | 16.1 | 0.03 | 16.4 |
| Scroll, 95th percentile | 0.05 | 20.2 | 0.05 | 19.1 |
| Open Base | 1.5 | 26.1 | 2.3 | 106.9 |
| Switch Base view | 0.10 | 17.1 | 0.03 | 20.1 |

Handling a key or a wheel step is far inside its budget. The frame is not. With the long note open, a frame takes about 22 ms after a key and 16 ms after a wheel step, so typing there misses the interval of a 60 Hz display, and Command-S works for about 40 ms before it returns. The time until the frame had been shown was 83 ms for typing, saving and scrolling in every run: that is the display's wait, as described above.

The same run measures the two changes this probe was written to see. **External edit** took 153 to 203 ms with 100 stations and 176 to 210 ms with 5,000, against 279 to 347 ms in the reference runs, while **Watcher burst** stayed where it was at 314 and 308 ms. And `startup_premain` was 386 to 495 ms for the first start of a copied executable and 5 ms for the second, so the slower first start is the system's and not the app's. The app's own share, `startup_frame`, was 300 ms with 100 stations and 419 ms with 5,000, of which indexing took 7 and 145 ms.

## Startup phases

The probe prints how long the process had run when each phase ended, as `startup_main`, `startup_app`, `startup_loop`, `startup_kit`, `startup_settings`, `startup_window` and `startup_frame`.

| Phase ends when | Since the one before, it holds |
| --- | --- |
| `main` | Nothing: the clock starts here. |
| `app` | Reading the arguments, the socket for the command line and creating the application. |
| `loop` | The system starting the event loop. |
| `kit` | Components, the PDF view and the built-in themes. |
| `settings` | Reading the settings, style snippets, the window manager, the theme and the shortcuts. |
| `window` | Opening the window and the vault, with the first index. |
| `frame` | The first frame of the vault. |

`startup_premain` is the measured start less `startup_frame`: the time before `main`, when the system loads and checks the executable. The runner copies the executable for each repetition and starts the small vault first, and that first start has been the slower one whatever the vault holds. If `startup_premain` carries the difference, the cost is the system's first look at a new file and not work the app can move.

## Reference comparison

Measured 13 December 2026 on an Apple M6 Mac mini with 16 GiB RAM and internal SSD, macOS 27.0 (26A425), Rust 1.100.1 and Python 3.9.6. Both executables used Cargo dev with dependencies at opt-level 2, two build jobs, the locked dependencies and `perf-probe`. The dark window measured 1280 × 801 at 1×. The baseline was `b449f3c` (the probe on `c9c762a`) and the candidate was `5c3d2b2`.

The candidate counts source newlines once in document order, including nested list items. It also parses each note's YAML once for the vault indexes and once for a cold Base row. Before this change, tags, aliases and property extraction each parsed the same frontmatter independently.

The interaction rows below, from **Open hub** to **Scroll**, **Switch during burst** and the two Base rows, were recorded as the time until a frame had been shown, and so hold the display's wait. **Watcher burst** and **External edit** were recorded with one 250 ms wait for every change. With the shorter wait for one note, **External edit** is lower: by about 80 ms with 100 stations and 160 ms with 5,000 in the [first run with the three timings](#first-run-with-the-three-timings). The limits are unchanged until a new reference is recorded.

Run the same command with `--check` on comparable hardware to compare medians across at least three dark runs. A regression exits nonzero and names the metric and vault. If one is reported, repeat the same pair of builds with other work paused and compare individual samples before diagnosing it. These limits flag regressions in this workload. They do not predict release performance, physical Canvas interaction (#274), mobile hardware, or behavior in a personal vault.

Each limit uses the **lower** of the two revision medians, so a slower result cannot relax the limit. Allow 25% above that median, with at least 2 ms for indexing, search, backlinks and Live parsing, or at least 34 ms for window interactions and startup. Memory allows 15%. Round up to whole units using the unrounded data. The scheduling allowance covers roughly two 60 Hz frame intervals. Medians reduce the influence of occasional scheduling delays. The small sample supports engineering thresholds only.

## Results

For 5,000 stations, median indexing fell from 467 to 356 ms, opening the long note from 200 to 134 ms, typing from 140 to 73 ms and scrolling from 121 to 81 ms. Cold Base rendering fell from 361 to 314 ms. Cold and warm search were similar across builds. There was no material memory saving.

The short hub opened more slowly, from 40 to 67 ms for 100 stations and 58 to 69 ms for 5,000. The step follows the timed parser work, so it can land at different points in the frame cycle. The measurement does not isolate the cause. Both differences fit within the 34 ms allowance. Long-note interactions still take multiple frame intervals in this build.

### Reference runs

Each cell contains three process results in order. Timings are milliseconds unless marked MiB. Limits apply to medians across runs. Replaying the samples through the checker rejected the older revision on 11 of 42 comparisons and passed all 42 on the candidate.

Rísta builds and other GUI tests were paused. Unrelated background processes remained active. After a load spike during the first series, we applied a minimum of 45% CPU idle at the start of **each build's small/large run**. We used the final qualifying pair from that series and repeated two more pairs with this rule. To repeat, check the second sample of `top -l 2 -s 1 -n 0` before each `--runs 1` invocation. The runner itself does not control machine load.

| Pair | Order | CPU idle before baseline | CPU idle before candidate |
| --- | --- | ---: | ---: |
| Original 3 | Baseline first | 54.8% | 57.3% |
| Repeat 1 | Candidate first | 51.8% | 47.8% |
| Repeat 2 | Baseline first | 46.5% | 47.7% |

The idle sample cannot rule out contention during a run. For example, the last baseline indexing time was 754 ms. We retained that result. Separate light and dark visual checks were excluded from timing.

| Operation | 100 baseline | 100 candidate | Limit | 5,000 baseline | 5,000 candidate | Limit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Cold startup | 838.6 / 945.3 / 977.8 | 809 / 864.9 / 844.3 | 1056 | 751.3 / 806.2 / 1164.5 | 676.4 / 708.5 / 721.1 | 886 |
| Initial indexing | 17 / 18.3 / 22.9 | 15.7 / 15.5 / 17.1 | 20 | 441.4 / 466.7 / 754.2 | 355.6 / 354.1 / 356.6 | 445 |
| Peak RSS (MiB) | 179.1 / 178.8 / 178.4 | 178.5 / 176.5 / 177.6 | 205 | 230.8 / 229.9 / 232.6 | 233.1 / 234 / 236.3 | 266 |
| Steady RSS (MiB) | 179 / 178.7 / 178.3 | 178.3 / 176.3 / 177.5 | 205 | 230.8 / 229.9 / 232.5 | 232.9 / 233.8 / 236.1 | 266 |
| Live parse | 36.31 / 36.38 / 42.2 | 4.84 / 4.52 / 4.35 | 7 | 36.45 / 36.12 / 48.36 | 5.49 / 3.99 / 4.39 | 7 |
| Open hub | 38.9 / 39.5 / 57.5 | 66.8 / 67.9 / 62.7 | 74 | 51.3 / 61.5 / 57.8 | 69 / 96.6 / 69.4 | 92 |
| Open long note | 203.2 / 190.5 / 220.6 | 123.8 / 138.9 / 140.3 | 174 | 198.9 / 199.7 / 257.6 | 132.2 / 133.7 / 140.7 | 168 |
| Switch to hub | 74.5 / 75 / 68.1 | 75.2 / 73.8 / 74.9 | 109 | 74.7 / 69.9 / 67.4 | 84.9 / 68.5 / 84.8 | 104 |
| Switch to long note | 138.6 / 138.8 / 164.7 | 103.9 / 108 / 105.8 | 140 | 141.4 / 142.7 / 150.8 | 105.9 / 97.6 / 100.1 | 135 |
| Type a character | 126.8 / 124.5 / 165.4 | 83.3 / 83.3 / 82.9 | 118 | 139.8 / 140.4 / 142.9 | 71.4 / 72.6 / 73.4 | 107 |
| Save | 83.8 / 84.4 / 192.8 | 83.3 / 83.2 / 82.2 | 118 | 162.6 / 92.7 / 242.6 | 68.1 / 58.4 / 59.8 | 94 |
| Scroll | 118.2 / 125.4 / 101.3 | 82 / 83.3 / 83.3 | 118 | 121 / 137.9 / 116.8 | 83.5 / 76.7 / 80.6 | 115 |
| Cold search | 3.67 / 3.7 / 3.78 | 4.03 / 3.68 / 4.12 | 6 | 172.2 / 178.1 / 208 | 176.2 / 175 / 182.4 | 221 |
| Warm search | 1.12 / 1.14 / 1.87 | 1.17 / 1.16 / 1.22 | 4 | 55.1 / 56.9 / 74.3 | 58.9 / 54.7 / 56.2 | 71 |
| Search after burst | 3.88 / 3.55 / 3.39 | 3.9 / 4.3 / 3.58 | 6 | 57.9 / 59.7 / 57.3 | 55.9 / 57.8 / 54.9 | 70 |
| Backlinks | 0.18 / 0.18 / 0.16 | 0.17 / 0.18 / 0.18 | 3 | 4.24 / 4.6 / 4.63 | 5.05 / 4.29 / 4.37 | 7 |
| Switch during burst | 67.3 / 75.1 / 71.6 | 65.7 / 82.4 / 99 | 106 | 90.2 / 79.2 / 62.7 | 80.4 / 80.9 / 95.4 | 114 |
| Watcher burst | 300.6 / 280.8 / 337.9 | 299 / 315.6 / 305.9 | 376 | 312.6 / 317.4 / 329.3 | 347.1 / 314.6 / 328.7 | 397 |
| External edit | 337.6 / 331.3 / 278.6 | 279 / 335.2 / 279.9 | 350 | 342.9 / 324.5 / 329.9 | 347.4 / 346.5 / 333.1 | 413 |
| Open Base | 99.1 / 68.5 / 75.4 | 77.9 / 83.6 / 46 | 110 | 361 / 350.2 / 400 | 313.8 / 310.1 / 329.6 | 393 |
| Switch Base view | 68 / 99.4 / 98.6 | 99.4 / 68.2 / 106.2 | 133 | 119.3 / 127.6 / 113.6 | 113.7 / 118.2 / 117.4 | 152 |

<details>
<summary>Two earlier pairs below the idle threshold</summary>

All correctness checks passed. These samples are excluded from the limits. The first pair ran baseline then candidate with 54.0% and 39.9% idle. The second ran candidate then baseline with 12.9% and 15.5% idle.

| Operation | 100 baseline | 100 candidate | 5,000 baseline | 5,000 candidate |
| --- | ---: | ---: | ---: | ---: |
| Cold startup | 939.8 / 946.1 | 1114.8 / 1235.6 | 802.2 / 970 | 778.5 / 1823.1 |
| Initial indexing | 17.6 / 19.7 | 18.6 / 36.3 | 471.1 / 488.8 | 403.2 / 1163.7 |
| Peak RSS (MiB) | 178.2 / 179.5 | 175.7 / 168.7 | 232.1 / 231.6 | 235.6 / 202.9 |
| Steady RSS (MiB) | 178.1 / 179.5 | 161.6 / 119.8 | 232.1 / 231.6 | 218.1 / 196.5 |
| Live parse | 35.92 / 55.83 | 4.82 / 8.09 | 37.85 / 42.86 | 4.46 / 8.46 |
| Open hub | 38.8 / 50.5 | 61.8 / 49.3 | 61.3 / 64.9 | 82.4 / 69 |
| Open long note | 202.3 / 292.2 | 173.8 / 210.2 | 198.3 / 208.1 | 172.9 / 222.2 |
| Switch to hub | 75.2 / 81.3 | 80.5 / 76.3 | 84.6 / 74 | 68 / 76.3 |
| Switch to long note | 137.6 / 174.3 | 123.5 / 145 | 130.9 / 140.7 | 125.7 / 172.1 |
| Type a character | 128.9 / 165.2 | 89.1 / 94.3 | 137.7 / 227.9 | 137.3 / 268.4 |
| Save | 165.7 / 163.9 | 76.2 / 88.5 | 89.6 / 175.8 | 68.2 / 284.9 |
| Scroll | 124.8 / 120.8 | 89.8 / 104.9 | 142.8 / 123.7 | 104.7 / 157.4 |
| Cold search | 3.7 / 4.25 | 5.58 / 11.71 | 187.1 / 180.7 | 199.3 / 362.9 |
| Warm search | 1.17 / 2.06 | 5.16 / 2.53 | 60.6 / 84.5 | 62.6 / 103.5 |
| Search after burst | 3.12 / 3.55 | 3.59 / 3.89 | 57.5 / 58.4 | 62.5 / 143.5 |
| Backlinks | 0.15 / 0.15 | 0.17 / 0.25 | 4.99 / 4.89 | 4.82 / 8.61 |
| Switch during burst | 72.4 / 99.7 | 69.8 / 76.2 | 77.9 / 113 | 65 / 60.3 |
| Watcher burst | 283.4 / 280 | 302.6 / 342.9 | 327 / 314.7 | 331.7 / 355.1 |
| External edit | 295.1 / 291.7 | 337.3 / 280.8 | 346.6 / 342.3 | 380.8 / 346.3 |
| Open Base | 43.7 / 92.5 | 65.7 / 74.6 | 376.5 / 359.1 | 603.5 / 477.1 |
| Switch Base view | 88.6 / 82.2 | 86 / 84 | 121.2 / 124 | 140.7 / 156.8 |

</details>
