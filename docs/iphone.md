# Rísta on iPhone

The [native project](../ios/Rista.xcodeproj) targets iOS 17 and later. It edits
UTF-8 Markdown in place with SwiftUI and a native text view. No account, server
or sync service is required. A Files provider can have its own network and
download requirements. Keep the files you need available offline before leaving.

## Open and write

- **Create local vault…** makes a new folder under Rísta in On My iPhone.
  **Choose folder in Files…** grants access to an existing folder. Use the
  folder menu to switch or renew access. A changed or replaced folder can
  require a fresh selection. A vault with a different identity gets separate
  drafts and preferences.
- Search note paths and saved text, including nested folders. Pull down to
  refresh. Hidden files and symbolic links are skipped. Open a note and use
  **Write**, **Tasks** or **Links** at the bottom. Tasks edit just the checkbox
  marker. Links follow local wiki, inline and reference-style Markdown targets.
  An ambiguous name stays unresolved. External URLs aren't fetched.
- **Attach file** copies the chosen file to `attachments/` immediately and
  appends a relative Markdown link to the draft. Choose a distinct name if the
  destination exists. Open the link to preview a local copy with Quick Look.
  Discarding a draft leaves copied attachments in place.
- **New note** accepts a title or a path such as `Trips/Ferry.md`. **Today**
  opens today's root-level `YYYY-MM-DD.md` or offers to create it. These are
  the desktop defaults. Custom desktop templates and daily folder rules stay
  on the Mac. The editor supports `.md` and `.markdown` up to 2 MiB. File
  attachments and previews are limited to 32 MiB.
- **Save** writes the current note. Edits are also recorded in local recovery
  storage as you type. Navigation history, search, the selected note and the
  insertion position are retained on the device. The bottom toolbar includes
  Inbox, Today, New note and Capture. Hardware keyboard equivalents include
  ⌘S, ⌘⇧D, ⌘N and ⌘⇧I.

## Capture and review

Share a single text selection or web link to **Rísta** and tap **Queue for
review**. Open the app and choose the item under **Pending captures**. The
extension hands off a local draft through the App Group. It never opens a
vault or writes a note.

The **Inbox capture** widget opens a blank draft. **Review Inbox Capture**
and **Open Daily Note** are available in Shortcuts. Review the text and
destination in the app. **Review destination** reserves the exact path.
**Save to Inbox** confirms it. Closing the sheet keeps pending text for later.

New captures follow the [desktop Inbox convention](cli.md) with a local
`created` timestamp and a numbered suffix on collisions. Retrying an interrupted
save checks the reserved name and exact bytes. If they differ, the existing
file stays intact. Use **Inbox** to open and review captures. **Reviewed**
hides an item locally. Turn on **Show reviewed** to reopen it. The original
file, references and Mac Inbox stay unchanged.

## Recover an edit

Return to the library and choose **Recover drafts** to read, share or resume
an unsaved copy. If the folder is unavailable, reselect it in Files. You can
still copy the text out of recovery if access is permanently lost.

A save checks the folder identity, file identity and original bytes inside
file coordination. A deletion, unreadable file or outside edit keeps the
draft. For conflicting versions, use **Compare** to read both, **Save a
copy** to keep the edit beside the original, or **Discard draft and reload
file** to take the disk version. Resolve outstanding provider versions in the
provider itself. Coordination cannot guarantee that a writer which ignores
it won't race a save. Local recovery is held in the app container. Removing
the app can remove it and local vaults.

## Transfer reading preferences

Choose **Import preferences…** and open a local `rista-preferences` version 1
JSON file. The preview lists skipped keys and changes to appearance and editor
size. App values apply by default. Turn on **Apply to** for the named vault to
apply its overrides. Missing or invalid values stay local. **Cancel** changes
nothing. **Restore previous preferences** reverses the last effective import,
including after restart. **Export preferences…** writes just the app choices
or includes the selected vault's explicit overrides. The exported platform is
`ios`. It contains no file paths, identifiers or recovery state.

Try the example below. Expect light appearance at 18 points outside the chosen
vault, dark at 20 inside it, and `app.show_line_numbers` in the skipped list.
Dynamic Type scales these base sizes. Reimport the export on desktop and check
that line numbers remain as set there.

```json
{
  "format": "rista-preferences",
  "version": 1,
  "platform": "macos",
  "app": {"appearance": "light", "editor_font_size": 18, "show_line_numbers": true},
  "vault": {"appearance": "dark", "editor_font_size": 20}
}
```

## Build and verify

Use Xcode 16 or newer and a disposable iPhone simulator on the isolated test
Mac. No package installation or project generator is needed. From the repository
root, set `UDID` to that simulator's identifier and run the shared scheme.

```sh
run=$(mktemp -d "${TMPDIR:-/tmp}/rista-ios.XXXXXX")
git rev-parse HEAD
sw_vers
xcodebuild -version
xcrun simctl list devices available
xcodebuild -project ios/Rista.xcodeproj -scheme Rista \
  -destination "platform=iOS Simulator,id=${UDID:?choose the test simulator}" \
  -derivedDataPath "$run/DerivedData" -resultBundlePath "$run/Tests.xcresult" test
app="$run/DerivedData/Build/Products/Debug-iphonesimulator/Rista.app"
xcrun simctl install "$UDID" "$app"
xcrun simctl launch "$UDID" no.ogard.rista.mobile
```

The XCTest result bundle includes timings for listing and searching 10 and 100
local notes in `testSearchScalingOnLocalNotes`. These synthetic timings are
separate from the interactive checks below.

The share workflow needs the same signed `group.no.ogard.rista.mobile`
entitlement on the app and Share target. Physical checks require existing
provisioning for the app and both extensions. Keep the OS build, Xcode build,
device model, Git SHA, test result bundle and screenshots with the run.
Repeat these checks on representative physical hardware.

1. Create a local vault and reopen it. Also choose a complete copy of
   [Coast Journal](fixtures/Coast%20Journal) in Files. In airplane mode search
   for `halyards`, open **The last ferry** and follow **Sound map**. Go back.
   Toggle one open task, save and attach a PDF to a separate note. Confirm
   the PDF preview and daily note survive reopening.
2. Place the caret beside non-ASCII text and type without saving. Background,
   reopen and relaunch the app. Check the route, caret and local draft. Make
   a same-length change from another editor. Save in Rísta, compare versions
   and keep both. Repeat with a renamed note and unavailable folder. Confirm
   no empty file was created and recovery is still readable.
3. Share a link from Safari, review the destination and interrupt the app.
   Resume, confirm and reopen twice. Expect one Inbox note with the original
   text. Review and reopen it. Test each shortcut and the widget. Cancel a
   capture before confirmation and verify the vault stayed unchanged.
4. On macOS compare the returned copy with the original using
   `git diff --no-index -- "original/Coast Journal" "returned/Coast Journal"`.
   Expect only the chosen marker, new notes and intended attachment. Check
   YAML, unknown syntax, UTF-8, line endings and reference definitions.
   Open the saved file on macOS and follow the same links.
5. Repeat in both appearances, at an accessibility text size, using VoiceOver,
   touch and a keyboard. Check toolbar labels, focus order and reachable
   recovery controls. Compare cold opening and repeat search time for the
   sample and a larger local copy on the same device. Record counts, timing
   and provider availability separately.
6. Leave an unsaved draft and a pending capture. Restart the iPhone and open
   the app. Expect the local vault and the Files folder to open without a
   new choice, with the draft, capture, route and caret in place. Repeat after
   an iOS update when one is available.
7. Attach a PNG and open its link. Save the image from the preview's share menu
   and expect iOS to ask for permission in the language of the device. Check the
   picture in Photos. Turn the permission off in Settings and try again. Confirm
   that the app stays open and the draft is unchanged.
8. In Safari share a page with the share button, then share selected text
   from the same page. Each must fill in **Shared text**. Record the page and
   the message if Rísta asks for a single link or text selection.
9. Install one [TestFlight build](testflight.md) and then a later one without
   removing the app. Before the update leave an unsaved draft, a pending capture
   and a folder chosen in Files. Expect all three afterwards, in the same vault.
   Save the draft and compare the files on macOS as in step 4.

### Evidence and limits

On 13 December 2026, Xcode 27.2 on Apple Silicon macOS 27.0.1 built
`9553d96`. All 15 [vault tests](../ios/Tests/VaultTests.swift) passed
on an iPhone Air simulator running iOS 27.2. A note with a UTF-8 byte
order mark kept its original prefix and line endings through a task
edit, save and reopen. The scanner distinguishes nested tasks from
indented code and handles fences on the first line.

Earlier light and dark checks at `8dcb621` restored **The last ferry**
from a disposable Coast Journal vault. Both showed the opening YAML
delimiter in full. Both original notes stayed byte-identical. The later
changes affect Markdown parsing and tests.

The physical walkthrough above still requires a provisioned iPhone. Check
Share, Shortcuts, the widget, Dynamic Type, VoiceOver, interaction latency
and a real Files provider round trip with the desktop app.
