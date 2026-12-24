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
  with a minus and local lines with a plus, and `…` where the lines between
  them are the same. **Keep both** leaves the disk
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

The two home variables move Rísta's own files. macOS keeps preferences per
account whatever they say, so the file dialog's size, the last update check and
the choice about automatic updates are still shared with an installed copy. Use
a Mac or an account where that is fine.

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
5. Local simulations do not qualify a provider. Run the next section for that.

## Two Macs and a provider

[acceptance.py](../scripts/dev/acceptance.py) scripts what it can. Each step
prints one line of JSON, asks nothing and ends with an error if something needs
a look, so it works over SSH. It only changes a shared folder named
`rista-recovery-…` that it made itself, and keeps the signed app, a separate
profile and the evidence in `~/rista-recovery-local`.

Use a checkout on two authorized Macs, called A and B here. Sign in to the same
provider on both, and log in at the screen as the user you connect as. Use a
new run name for each provider and reconnect order.

```sh
kit() { python3 scripts/dev/acceptance.py sync "$@"; }
run=rista-recovery-icloud-ab
kit check --provider icloud                         # A and B
kit prepare $run --client A --provider icloud       # A, copies the sample
kit prepare $run --client B --provider icloud       # B, waits for it to arrive
kit exclude $run                                    # A and B, Dropbox only
kit snap $run --label start                         # A and B
kit open $run                                       # A and B
```

If `check` reports **Operation not permitted**, SSH lacks access to the
provider's folder. The owner can allow full disk access for remote users under
**System Settings → General → Sharing → Remote Login**. `exclude` marks
`.rista/` with the attribute from
[Dropbox's guide](https://help.dropbox.com/sync/ignored-files). iCloud Drive
has no such choice, so record that `.rista/` travels.

Marks such as `EDIT-A` name the Mac that wrote them. `snap` lists every file's
checksum, where each mark is, backlinks and a search. It never opens a
placeholder. Copy the snapshots from both Macs to one folder to compare them.

| Scenario | Scripted | At the screen |
| --- | --- | --- |
| Offline on both | `edit` and `snap` at a set time | Network off and on |
| Unsaved text meets a change | `repeat $run REPEAT-A` on A | Type `TYPED-B` and keep typing on B. **Compare changes…**, then **Keep both** |
| Linked move | `move $run Logbook/Route.md Voyage.md` on A, `wait $run --gone Logbook/Route.md --file Voyage.md` on B | **Update links** on one Mac |
| Evicted file | `evict $run --file Logbook/Route.md`, `snap`, then `download` with the same file | Open the note while it is evicted. Read the state, then **Retry** |
| Interrupted save | `interrupt $run SAVE-A`, then `open $run` | Restore the draft from **Page history** |
| Delayed and repeated changes | `repeat $run REPEAT-B --count 10`, then `wait $run --mark REPEAT-B-10` on A | – |

**Offline on both.** Choose one time and use the same number on both Macs. The
steps run on their own, also when the connection drops.

```sh
at=$(($(date +%s) + 300))
kit edit $run EDIT-A --at $at                       # A, and EDIT-B on B
kit snap $run --label apart --at $((at + 30))       # A and B
```

Turn the network off on both before that time. Afterwards turn it on for A, wait
two minutes, then B. For the other run, turn it on for B first. On Dropbox,
`pause` and `resume` stop and start the Dropbox app instead. That stops syncing
for every Dropbox folder on the Mac until you resume, and `clean` refuses while
it is stopped. Record it as a paused client, not as a lost network. This comparison shows that neither edit
had travelled before the reconnect.

```sh
kit compare --apart apart-A.json apart-B.json
```

`edit` writes through the open editor. Add `--how append` or `--how replace` to
write as another app would. `interrupt` stops Rísta while it saves, after the
draft is stored and before it is removed. If it reports that the save finished
first, try again with a new mark.

**These steps need the screen**, by hand or through screen control.

- Turning the network off and on. iCloud Drive cannot be paused.
- Typing text that is not saved yet, such as `TYPED-B`.
- Reading **Download pending**, **File unavailable** and **Changed on disk**,
  and choosing **Compare changes…**, **Keep both**, **Update links**, **Retry**
  and **Restore this version**.
- Making a Dropbox file online-only in Finder. Then use `snap` and `download`.
- Quitting Rísta with ⌘Q.
- A macOS question about folder access. The owner answers it.

**Finish.** Wait until both Macs show the same `digest`, then compare.

```sh
kit wait $run --digest 0123456789ab                 # the digest from the other Mac
kit snap $run --label end                           # A and B
kit compare end-A.json end-B.json --start start-A.json --expect TYPED-B
kit report A/steps.jsonl B/steps.jsonl
kit clean $run                                      # A, then B, after quitting Rísta
```

A run passes when the comparison does: the same files and bytes on both Macs,
every mark in a file in the folder, attachments unchanged, links that still
lead to the moved note, and equal backlinks and search. A command that failed
on both Macs is not a result. A mark that is only in
history or a local draft has to be restored first. Provider conflict copies are
listed as new files. Record their names, the delays, whether **Moved outside
Rísta** appeared on B, and anything the provider would not do. A provider that
delivers a move as a removal and a new file gives B nothing to suggest.

`clean` removes the shared folder and the test profile, and tells macOS to
forget the test copy of the app. The evidence and that copy stay in
`~/rista-recovery-local` until you delete them. Post the comparisons and the
report on #407.

On 22 December 2026 the steps that need neither a window nor a provider were
tried with Rísta 0.7.0 in a plain folder on one Mac. No provider has been
tested this way yet. `open`, `interrupt`, `evict`, `download`, `exclude`,
`pause`, `resume` and editing through the app have not been run.
