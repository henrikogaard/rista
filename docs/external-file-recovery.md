# Recover edits in a shared folder

Rísta reads local files. A regular folder on a Mac works offline without an
account. A separate sync client decides what reaches each device. Start with
a spare copy and keep a backup outside the synced folder.

| Folder and devices | Scope |
| --- | --- |
| Local folder on one Apple Silicon Mac | Desktop baseline. Save and recovery use the filesystem. |
| iCloud Drive between two Macs | Use a downloaded folder. Rísta recognizes macOS dataless items and legacy `.name.icloud` markers. Two-device delivery remains unverified. |
| Dropbox or another local folder provider between two Macs | Use an offline copy with working local rename and hard-link operations. Provider-specific placeholders and conflict names may differ. Two-device delivery remains unverified. |
| Browser-only storage, network mounts, phones, tablets, Windows and Linux | Outside this desktop qualification. No cross-device guarantee. |

Open the **same vault root** on each device. Keep attachments and linked
notes together. Avoid nesting providers. Make the whole folder available
offline in Finder before editing. Keep each Mac's Application Support folder
local, including preferences, window state and recovery drafts. Where the
provider supports exclusions, exclude `.rista/` (history, trash and transaction
state) and temporary files such as `.rista-cli-*.tmp` and
`.*.rista-compose-*.tmp`. Never remove temporary files during a save. A dot
prefix only hides a file from the explorer. Providers can still upload
hidden files. Without exclusions, recovery data in the vault can travel too.

## What to do

- **Download pending** means a placeholder is present. Download it in Finder,
  then use **Retry** or reopen the file. A genuine empty file is valid.
- **File unavailable** means the file, folder or save destination could not
  be used. Check connectivity, access and space. **File moved or deleted**
  means the name is absent in a reachable folder. A removal event alone
  cannot establish intent. Retry, or use **Save copy…** with a fresh name
  in a writable folder. Check the unsaved indicator and save after recovery.
- **Changed on disk** pauses saving. **Compare changes…** shows disk lines
  with a minus and local lines with a plus. **Keep both** leaves the disk
  version at its original path and switches this tab to a new sibling such
  as `Report (local).md`. Relative attachment paths still work. **Use disk
  version** keeps the draft locally. **Overwrite disk** first preserves the
  disk version in vault history or local recovery for standalone files.
  If either version changes during review, compare again.
- **History…**, or **Page history** in the note's **…** menu and the command
  palette, lists local recovery copies followed by vault snapshots, each with
  its day and time. Select a version, review what restoring it would change,
  then choose **Restore this version**. This edits the current buffer and
  uses the normal save guard. A conflict still needs resolution. Restoring a
  trashed file also requires the old name to be free.
- **Moved outside Rísta** follows an identifiable same-volume file move
  inside the open vault. Check both paths, then choose **Update links** to
  repair Markdown, wiki, cover and Canvas references. Resolve affected edits
  first. **Dismiss** leaves the text alone. For cross-volume copies,
  replacement identifiers, ambiguous names, changed extensions and bulk
  rearrangements, check references manually. Prefer Rísta's own move for
  whole folders. A move suggestion lasts only for this session.

## Recovery files and limits

During a normal save Rísta tries to stage a local draft. It removes that
temporary copy after success. It also keeps displaced clean versions,
blocked edits after the typing pause, and drafts before history restores.
Local recovery files are plain text under
`~/Library/Application Support/no.ogard.rista/recovery/<bucket>/`.
If the source is missing after a restart, find its absolute path in
`source`, copy the timestamped file to a fresh name beside the original
when possible, and open the copy. Recovery follows the path. Look in the
old bucket after a move. Local copies have no automatic expiry. Protect
them like the notes themselves. If recovery storage fails, save a separate
copy before closing. The most recent keystrokes can still be lost in a crash.

A staged, flushed replacement checks the original bytes again before
rename. This leaves a small race with other writers. A provider that
replaces a closed file before Rísta sees it can require its own version
history. Provider sync order, extended filesystem attributes, hard-link
identity and atomicity on remote mounts are outside this guarantee.

## Repeatable Mac check

Run in a disposable test profile on a verification Mac. Keep the revision,
macOS build, language, palette, scale, evidence and failures with the run.
These instructions are a test plan, not results.

```sh
git rev-parse HEAD
sw_vers
cargo fmt --check
cargo clippy --locked --offline -- -D warnings
cargo test --locked --offline external_file
cargo test --locked --offline
cargo build --locked --offline
run=$(mktemp -d "${TMPDIR:-/tmp}/rista-recovery.XXXXXX")
mkdir "$run/home" "$run/tmp"
cp -R "docs/fixtures/External recovery" "$run/vault"
vault="$run/vault"
note="$vault/Logbook/Report.md"
marker="$vault/Logbook/.Report.md.icloud"
HOME="$run/home" CFFIXED_USER_HOME="$run/home" TMPDIR="$run/tmp/" \
  "${CARGO_TARGET_DIR:-target}/debug/rista" "$vault" "$note" >"$run/app.log" 2>&1 &
```

1. In Source (⌘2), move the file aside with `mv "$note" "$run/original"`
   and create a synthetic marker with `printf pending > "$marker"`.
   Wait for **Download pending**. Append `LOCAL` and wait past 800 ms.
   Check `test ! -e "$note"` and locate the draft under the temporary home.
2. Run `mv "$marker" "$run/marker"` and wait for **File moved or deleted**.
   Run `printf '\377' > "$note"` and check **File unavailable**. Then run
   `printf 'PEER\n' > "$note"`. Compare, replace it again with
   `printf 'LATE\n' > "$note"`, and choose **Overwrite disk** in the stale
   dialog. Verify `printf 'LATE\n' | cmp - "$note"`. Compare again, run
   `printf 'LAST\n' > "$note"`, and choose **Keep both**. Check that no
   sibling appeared and `printf 'LAST\n' | cmp - "$note"` succeeds. Compare
   once more, choose **Keep both**, and confirm the sibling contains the
   original plus LOCAL. Open the original, inspect **Page history**, restore
   the local draft and save it before updating links.
   Confirm the other copy and SVG bytes stay intact.
3. Run `mv "$vault/Logbook/Route.md" "$vault/Voyage.md"`. Choose
   **Update links**. Follow the wiki and Markdown links, inspect backlinks
   and search for `signal`. Run
   `mv "$vault/Assets/signal.svg" "$vault/Assets/lamp.svg"` and update
   links again. Verify the preview and
   `cmp "docs/fixtures/External recovery/Assets/signal.svg" "$vault/Assets/lamp.svg"`.
4. Repeat in Graphite Day and Night, English and Norwegian, at narrow and
   wide widths. Check Tab, Shift-Tab, Space, Return, Escape, focus return,
   VoiceOver names and status announcements. Repeat with an inactive split
   pane, a standalone note and a Canvas. Compare indexing, save and watcher
   timings against the same base and hardware using [the probe](performance.md).
5. Separately use two authorized test Macs and a fresh fixture for each of
   iCloud Drive and Dropbox. Start with identical downloaded bytes. Edit
   offline on both, reconnect A then B, repeat B then A. Include a linked
   move and a real eviction followed by download. Compare both clients'
   recovered bytes, links, attachment checksums and provider conflict copies.
   Record versions, order, delays and unsupported operations. Local simulations
   do not qualify these providers.
