# Recover edits in a shared folder

Rísta reads local files. A regular folder on a Mac works offline without an
account. A separate sync client decides what reaches each device. Start with
a spare copy and keep a backup outside the synced folder.

| Folder and devices | Scope |
| --- | --- |
| Local folder on one Apple Silicon Mac | Desktop baseline. Save and recovery use the filesystem. |
| Syncthing between two Macs | Tried with Rísta 0.8.0 on 24 December 2026. No text was lost. See [Syncthing](#syncthing). |
| iCloud Drive between two Macs | Use a downloaded folder. Rísta recognizes macOS dataless items and legacy `.name.icloud` markers. Two-device delivery remains unverified. |
| Dropbox or another local folder provider between two Macs | Use an offline copy with working local rename and hard-link operations. Provider-specific placeholders and conflict names may differ. Two-device delivery remains unverified. |
| Browser-only storage, network mounts, phones, tablets, Windows and Linux | Outside this desktop qualification. No cross-device guarantee. |

Open the **same vault root** on each device. Keep attachments and linked
notes together. Avoid nesting providers. Make the whole folder available
offline in Finder before editing. Keep each Mac's Application Support folder
local, including preferences, window state and recovery drafts. Where the
provider supports exclusions, exclude `.rista/` (history, trash, transaction
state and the vault's plugins) and temporary files such as `.rista-cli-*.tmp`
and `.*.rista-compose-*.tmp`. Never remove temporary files during a save. A dot
prefix only hides a file from the explorer. Providers can still upload
hidden files. Without exclusions, recovery data in the vault can travel too.
The lines for Syncthing are [below](#syncthing).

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
  trashed file also requires the old name to be free. After 0.8.0
  **Deleted files** lists every file in the trash. One whose old folder is not
  known goes to the top of the vault. If the trash's own index is not downloaded,
  the file stays in the trash. Download the vault's folder and try again.
- **A newer draft of Report.md was kept** means Rísta was stopped in the middle
  of a save, and the note has its older text. Choose **Page history** and
  restore the newest version marked **Local recovery**. This is said once, and
  only if the note was not saved again later. Rísta 0.8.0 does not say it, but
  the draft is in **Page history** there too.
- **Moved outside Rísta** follows an identifiable same-volume file move
  inside the open vault. Check both paths, then choose **Update links** to
  repair Markdown, wiki, cover and Canvas references. Resolve affected edits
  first. **Dismiss** leaves the text alone. For cross-volume copies,
  replacement identifiers, ambiguous names, changed extensions and bulk
  rearrangements, check references manually. Prefer Rísta's own move for
  whole folders. A move suggestion lasts only for this session.

## Recovery files and limits

During a normal save Rísta tries to stage a local draft. It removes that
temporary copy after success. After 0.8.0 its name ends in `_saving` until
then. It also keeps displaced clean versions, blocked edits after the typing
pause, and drafts before history restores.
Local recovery files are plain text under
`~/Library/Application Support/no.ogard.rista/recovery/<bucket>/`.
If the source is missing after a restart, find its absolute path in
`source`, copy the timestamped file to a fresh name beside the original
when possible, without `_saving` at the end, and open the copy. Recovery
follows the path. Look in the old bucket after a move. Local copies have no
automatic expiry. Protect them like the notes themselves. If recovery storage
fails, save a separate copy before closing. The most recent keystrokes can
still be lost in a crash.

A staged, flushed replacement checks the original bytes again before
rename. This leaves a small race with other writers. A provider that
replaces a closed file before Rísta sees it can require its own version
history. Provider sync order, extended filesystem attributes, hard-link
identity and atomicity on remote mounts are outside this guarantee.

A save that is cut off can leave a hidden `.rista-compose` file beside the
note. After 0.8.0 Rísta removes those that are more than a day old when you
open the vault.

## Syncthing

Rísta 0.8.0 was [tried with Syncthing 2.2.0](#the-run-with-syncthing) between
two Macs. All text was still there afterwards, and the files were the same on
both. Put these lines at the top of `.stignore` in the shared folder. Do it on
every Mac, because Syncthing does not send that file.

```text
/.rista
(?d).rista-cli-*.tmp
(?d).*.rista-compose-*.tmp
```

`(?d)` lets Syncthing delete such a file when it is all that keeps a folder from
being removed or moved. Leave it off the first line, which holds your history.
That line is for a vault that is the shared folder itself. For a vault in
a folder below it, write the whole path, such as `/Notes/.rista`. Do not end it
with a slash. The first line that matches a file decides, so keep these above
your own. See [Syncthing's rules](https://docs.syncthing.net/users/ignoring.html).

- **Working apart.** You can go on writing while Syncthing is stopped. Your
  changes are sent when it runs on both Macs again.
- **The same note changed on both Macs.** One text keeps the name. In the run
  it was always the one saved last. The other is beside it on both Macs, as a
  note with `sync-conflict`, the date and the time in its name. Rísta says
  nothing when both texts were already saved. The open note shows the text that
  kept the name. Look for `sync-conflict` in the sidebar, move what you need
  into the note and delete the copy. Clear them up as you go, because Syncthing
  is set to keep at most ten for each file. Saves a few seconds apart are
  enough, so write in a note on one Mac at a time.
- **Unsaved text when a change arrives.** Rísta shows **Changed on disk** and
  stops saving. Choose **Compare changes…** and then **Keep both**. Text in an
  open cell of a table or a database is not kept this way. If the change is to
  the same row or property, the cell closes and what you typed is
  [only in a message](native-desktop.md#text-in-a-table-cell). Copy it before
  you close the message.
- **Moved notes.** If Rísta has the vault open on the other Mac when the move
  arrives, it shows **Moved outside Rísta** there. A move made in Rísta has
  already updated the links, so choose **Dismiss**. After a move in Finder or
  another app, choose **Update links** on one Mac only and let that change arrive
  on the other. A Mac where Rísta was closed when the file moved says nothing.
  If neither showed the message, check the links yourself.
- **Large pictures.** The note says **File not found** and counts a missing
  link until the whole picture has arrived. Syncthing keeps whole files on every
  Mac, so **Download pending** does not appear.
- **Page history and deleted files** are in `.rista/`. If you leave it out,
  restore a version or a deleted note on the Mac where you saved or deleted it.
  If you share it, both Macs share the 30 versions of each note, so many saves
  on one can remove older versions from the other. In 0.8.0 some notes that
  both Macs deleted while apart can then be missing from **Deleted files**, and
  a version both saved in the same second from **Page history**. The files are
  still in `.rista/trash` and `.rista/history`, and later versions list them.
- **Plugins** installed in the vault are in `.rista/plugins`. If you leave
  `.rista/` out, install them on each Mac. If you share it, they come along.
- **Drafts** stay on the Mac where you wrote them. If Rísta was stopped in the
  middle of a save, open the note on that Mac, choose **Page history** and
  restore the newest version marked **Local recovery**. In 0.8.0 nothing points
  to it. Later versions say so in a message.
- **`rista append`.** In 0.8.0 it can be refused when the open note was changed
  by a sync while the window was minimised or covered. Later versions read the
  note again first.
- **Time.** Changes to notes arrived after about 1 to 8 seconds, with Syncthing
  set to wait 1 second before it sends a change. Its own setting is 10 seconds,
  so expect longer.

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
profile and the evidence in `~/rista-recovery-local`. That profile does not
cover macOS preferences, which belong to the account. `check` says when the
account already has Rísta's. The test copy then uses them and can change them.

Use a checkout on two authorized Macs, called A and B here. Set up the same
provider on both, and log in at the screen as the user you connect as. A can
stay behind its lock screen and run the scripted half. Then do every step at
the screen on B. Use a new run name for each provider and reconnect order.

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

Give another provider by its name and the folder it shares, such as
`--provider Syncthing --root ~/Sync`. The name goes into the record. Write down
its version, its delays and what you left out as well.

If `check` reports **Operation not permitted**, SSH lacks access to the
provider's folder. The owner can allow full disk access for remote users under
**System Settings → General → Sharing → Remote Login**. `exclude` marks
`.rista/` with the attribute from
[Dropbox's guide](https://help.dropbox.com/sync/ignored-files). iCloud Drive
has no such choice, so record that `.rista/` travels. For Syncthing, put the
lines [above](#syncthing) in `.stignore` on both Macs before `prepare`, with
the run's folder in the first one, such as `/rista-recovery-syncthing-ab/.rista`.

At the first start Rísta can ask whether to check for updates. Nobody can answer
behind a lock screen. If `check` found no preferences on that account, decline
beforehand with `defaults write no.ogard.rista SUEnableAutomaticChecks -bool false`,
and remove them after `clean` with `defaults delete no.ogard.rista`.

Marks such as `EDIT-A` name the Mac that wrote them. `snap` lists every file's
checksum, where each mark is, backlinks and a search. It never opens a
placeholder. Copy the snapshots from both Macs to one folder to compare them.

| Scenario | Scripted | At the screen |
| --- | --- | --- |
| Offline on both | `edit` and `snap` at a set time | Network off and on |
| Unsaved text meets a change | `repeat $run REPEAT-A` on A | Type `TYPED-B` and keep typing on B. **Compare changes…**, then **Keep both** |
| Linked move | `move $run Logbook/Route.md Voyage.md` on A, `wait $run --gone Logbook/Route.md --file Voyage.md` on B | **Update links** on one Mac |
| Evicted file | `evict $run --file Logbook/Route.md`, `snap`, then `download` with the same file | Open the note while it is evicted. Read the state, then **Retry** |
| Interrupted save | `interrupt $run SAVE-B`, then `open $run`, on B | Restore the draft from **Page history**. After 0.8.0 a message offers it |
| Delayed and repeated changes | `repeat $run REPEAT-B --count 10`, then `wait $run --mark REPEAT-B-10` on A | – |

Skip the evicted file with a provider that keeps whole files, such as Syncthing.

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
it is stopped. Stop and start another provider's app yourself. Record it as a
paused client, not as a lost network. This comparison shows that neither edit
had travelled before the reconnect.

```sh
kit compare --apart apart-A.json apart-B.json
```

`edit` and `interrupt` open the note in the window first. Rísta writes a note
that is not open straight to the file, and then no editor and no draft take
part. Add `--how append` or `--how replace` to `edit` to write as another app
would. Do that too if 0.8.0 refuses `edit` behind the lock screen after a change
from the other Mac. `interrupt` stops Rísta while it saves, after the draft is
stored and before it is removed. If it reports that the save finished first, try
again with a new mark.

**These steps need the screen**, by hand or through screen control.

- Turning the network off and on. iCloud Drive cannot be paused.
- Typing text that is not saved yet, such as `TYPED-B`.
- Reading **Download pending**, **File unavailable** and **Changed on disk**,
  and choosing **Compare changes…**, **Keep both**, **Update links**, **Retry**
  and **Restore this version**.
- Making a Dropbox file online-only in Finder. Then use `snap` and `download`.
- Quitting Rísta with ⌘Q.
- Declining automatic updates at the first start, if Rísta asks.
- A macOS question about folder access. The owner answers it.

**Finish.** Wait until both Macs show the same `digest`, then compare.

```sh
kit wait $run --digest 0123456789ab                 # the digest from the other Mac
kit snap $run --label end                           # A and B
kit compare end-A.json end-B.json --start start-A.json --expect TYPED-B
kit report A/steps.jsonl B/steps.jsonl
kit clean $run                                      # A, then B when the provider is done
```

A run passes when the comparison does: the same files and bytes on both Macs,
every mark in a file in the folder, attachments unchanged, links that still
lead to the moved note, and equal backlinks and search. A command that failed
on both Macs is not a result. A mark that is only in history, a local draft or
a hidden file, such as the unfinished copy of a save, is listed as elsewhere
and has to be restored first. The unfinished copies themselves are listed, and
not compared, because `.stignore` keeps them on one Mac. Provider conflict
copies are listed as new files.
Record their names, the delays, whether **Moved outside Rísta** appeared on B,
and anything the provider would not do. A provider that delivers a move as a
removal and a new file gives B nothing to suggest.

Quit Rísta on both Macs before `clean`. Behind the lock screen, use the PID from
the last `open`, which the script keeps. `interrupt` ended the one before.

```sh
pid=$(plutil -extract pid raw -o - ~/rista-recovery-local/$run/run.json)
osascript -l JavaScript -e "ObjC.import('AppKit');
  $.NSRunningApplication.runningApplicationWithProcessIdentifier($pid).terminate"
```

`clean` removes the shared folder and the test profile, and tells macOS to
forget the test copy of the app. After `clean` on A the provider removes the
folder on B too, but not what you left out of the sync, such as `.rista/`.
`clean` never deletes a folder without the run's marker. On B it then removes
the test profile, says what is left in the folder and ends with an error. Look
at that folder and delete it yourself. The evidence and the test copy stay in
`~/rista-recovery-local` until you delete them. Post the comparisons and the
report on #407.

### The run with Syncthing

On 24 December 2026 both reconnect orders were run with the published Rísta
0.8.0 and Syncthing 2.2.0 on two Mac minis with Apple silicon. A had macOS 27.0.1
and B macOS 27.0. Both end comparisons passed and no text was lost. See
[the result](https://github.com/henrikogaard/rista/issues/407#issuecomment-8036059630).

- Syncthing was set to look for changes after 1 second and to scan every
  60 seconds. Its own settings are 10 seconds and an hour.
- Offline meant a stopped Syncthing on both Macs, not a lost network.
- A was behind its lock screen. Every step at the screen was done on B, so only
  B shows how notes, conflicts and messages look.
- `.rista/` was shared in the first run and left out in the second. The lines
  for temporary files were not in use.
- On B, Rísta was started in a sandbox to protect the account's preferences.

Not tested are iCloud Drive, Dropbox, an evicted file, a lost network, more than
two devices, phones, tablets, Windows and Linux, and any version after 0.8.0.
`evict`, `download`, `exclude`, `pause` and `resume` have not been run. The
script was changed after the run. Its own tests cover those changes, but no
provider has yet.
