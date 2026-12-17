# Coast Journal walkthrough

Use [Coast Journal](fixtures/Coast%20Journal) to try Rísta with synthetic notes.
Copy the **whole folder** before opening it. The cover, folder introduction,
links and database all use local files. No account or external content is needed.

## Try the sample

Choose **Create example vault…** on the welcome screen and give the copy a
new folder name. If you already copied **Coast Journal**, choose
**Open vault…** (`⌘⇧O`) and select that copy. **Start here** links to a daily note.
Expand **Logbook** with its chevron and open **The last ferry**. Click the
folder name itself to switch to the dashboard. To return to the note, click
its pinned card.

## Start a repeatable check

On an Apple Silicon Mac, run the following from the repository root with
the standard Cargo target directory. This keeps test preferences, history
and notes separate from your usual workspace. The build runs before the
temporary home is selected.

```sh
cargo fmt --check
cargo clippy --locked -- -D warnings
cargo test --locked
cargo build --locked

run=$(mktemp -d "${TMPDIR:-/tmp}/rista-check.XXXXXX")
mkdir -p "$run/home" "$run/tmp" "$run/evidence"
cp -R "docs/fixtures/Coast Journal" "$run/"
vault="$run/Coast Journal"
{
  git rev-parse HEAD
  git status --short
  sw_vers
  uname -m
  rustc --version
  shasum -a 256 target/debug/rista
} > "$run/evidence/build.txt"
printf 'Test folder %s\n' "$run"

run_rista_check() {
  HOME="$run/home" CFFIXED_USER_HOME="$run/home" TMPDIR="$run/tmp/" \
    target/debug/rista "$@"
}
run_rista_check "$vault" "$vault/Logbook/The last ferry.md" > "$run/evidence/app.log" 2>&1 &
app_pid=$!
```

For a first launch with no open documents, omit the two vault arguments.
Expect **New note**, **Create vault…**, **Open vault…**, **Open file…** and
**Create example vault…**. Try the [first-launch checks](TEST-CASES.md#first-launch)
in a separate profile. Use the sample copy above for the file comparisons.

## Walkthrough

Record the initial window size, display scale, palette, language and input
method. Check the same journey in light and dark appearances. Keep this
list unchecked in the repository and put results in the run's evidence folder.

- [ ] **Open.** Confirm the title, local lighthouse cover, four properties,
  three tasks and the *From the recorder* callout. Collapsing properties
  leaves their YAML intact. Follow **Skjærhalden** and return to the note.
- [ ] **Modes.** Use `⌘2` for Source, `⌘3` for Split, `⌘4` for Preview and
  `⌘1` for Live. Check the active control and status bar after each change.
  In Source look for `cover: coast.svg` and the final reference definition.
  In Split compare the source and the rendered cover in the same window.
- [ ] **Search.** Press `⌘⇧F` and enter `halyards`. Expect **Sound map**
  and **The last ferry**. Check that the preview shows the selected match.
  Press Escape, open **The last ferry** in Source and use `⌘F` to find
  `granite` within the note. Verify where keyboard focus returns. Repeat
  in Live, press Escape, type `x` and save. Only `granite` should change
  to `granitex`. Check the opening YAML delimiter and the space above
  the first heading. Undo and save to restore the original bytes.
- [ ] **Folder and database.** Click **Logbook**. Expect two pinned cards,
  three other note cards and **Index**. Open **Index.base** and check that
  the Journal table lists six Markdown files, including the introduction.
  **The last ferry** has status **Draft** and **Sound map** has **Ready**.
- [ ] **Preferences.** Press `⌘,`. Choose a light and a dark palette,
  set **Properties** to **Collapsed** and change the appearance. Switch
  modes and verify that the selection is clear without relying on colour.
  Check narrow and wide windows, large type, visible keyboard focus and
  clipped labels. Reopen and check which settings persisted.
- [ ] **Write and reopen.** In the disposable copy, open **Start here**.
  Confirm the page header shows **Coast Journal / Start here**, then press `⌘2`, `⌘A`,
  type a single lowercase `x` and press `⌘S`. Undo, save and compare the
  original bytes. Redo, save and quit. Reopen the same copy, confirm the
  single character and quit again.

```sh
# After Undo and Save, while Rísta is still open
cmp "docs/fixtures/Coast Journal/Start here.md" "$vault/Start here.md"

# After Redo, Save and Quit
wait "$app_pid"
run_rista_check "$vault" "$vault/Start here.md"
# After quitting the reopened window
printf x | cmp - "$vault/Start here.md"
diff -qr -x .rista "docs/fixtures/Coast Journal" "$vault"
```

Both `cmp` commands should be silent. The final `diff` should report only
`Start here.md` and return status 1 for that expected difference. Investigate
any other change. Local history may appear under `.rista/`.

Save native-resolution window captures and a short record of expected and
observed results in `$run/evidence`. Include failed checks, skipped steps and
the reason for each skip. For a fix, keep comparable before and after frames
and file comparisons. Review captures for personal paths or unrelated content
before sharing. See the [full test cases](TEST-CASES.md) for conflict,
accessibility and file-lifecycle checks.

## Screenshot record

The [current README and website images](../public/README.md) include Live,
Split, the inspector, search, the graph and the Logbook gallery. For Gallery,
click **Logbook** and choose **Gallery**. The shared default is Cards.

The four historical images below are unedited window captures from 13 December
2026 on Apple Silicon, macOS 27.0 (26A425), 1280 × 801 at 1×. The Cargo
development build used Rust 1.100.1 and [revision c9c762a](https://github.com/henrikogaard/rista/commit/c9c762a6f706cb98a61226ef48339da9a3d47fc4).
Its Rust sources and Cargo files match [v0.4.0](https://github.com/henrikogaard/rista/tree/v0.4.0).
The fixture is the copy in this directory's [fixtures folder](fixtures/Coast%20Journal).

| Window | Fjord Night | Fjord Day | Reproduce |
| --- | --- | --- | --- |
| Live | [Dark](screenshots/live-dark.png) | [Light](screenshots/live-light.png) | Open **The last ferry** in Live with properties collapsed. |
| Dashboard | [Dark](screenshots/folder-dashboard-dark.png) | [Light](screenshots/folder-dashboard-light.png) | Open **Index.base** and then click **Logbook**. Keep Cards and Name sorting. |

Use the default sidebar width, English navigation and the inspector closed.
Dates in the sidebar follow the system calendar. Earlier agent-review images
are historical. Check [packaging and updates](RELEASE-CHECKLIST.md) separately
under [#330](https://github.com/henrikogaard/rista/issues/330).
