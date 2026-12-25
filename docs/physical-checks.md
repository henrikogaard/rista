# Physical checks

These checks need a hand on a trackpad, a real device or a second Mac. They
are instructions, not results. Post each result on the issue named in its
section.

| Check | Needs | Issue |
| --- | --- | --- |
| [Canvas](#canvas-on-a-trackpad) | Apple Silicon Mac with macOS 27 and a trackpad | #274 |
| [Finder](#finder-in-a-temporary-account) | A Mac without Rísta and an administrator | #330 |
| [Shared folder](#a-folder-shared-by-two-macs) | Two Macs that share a folder through the same provider | #407 |
| [iPhone](#iphone) | An iPhone with a signed build | #404 |
| [iPad](#ipad) | An iPad with a signed build and a hardware keyboard | #405 |
| [Android](#android-phone-and-tablet) | A phone and a tablet with a signed build | #406 |

The Mac checks use [acceptance.py](../scripts/dev/acceptance.py). It fetches
the current published release and checks its checksum, signature and
notarization. Add `--version X.Y.Z` for another release. It needs Python 3
from Apple's command line tools. Run its own tests with
`python3 scripts/dev/test_acceptance.py`.

## Canvas on a trackpad

Quit Rísta and close heavy apps. Turn the sound on. Allow about ten minutes.

```sh
python3 scripts/dev/acceptance.py canvas
```

**Do.** Follow the prompts. A voice says when to start and stop, so your hands
can stay on the trackpad. There are four gestures of 18 seconds: pan and pinch
with the whole board in view, then pan and pinch where the cards can be read.
Keep your fingers moving. The first 3 seconds after "Go" are not measured, so
watch them closely: only you can see a stall there. After each gesture, write
`no` if nothing stopped or jumped, or write what you saw. `again` repeats a
gesture, and the first try stays in the result. Then drag one card at each zoom
level, quit with ⌘Q and check both cards when the board opens again.

**Recorded.** Mac, macOS, display size, scale and refresh rate, power source,
trackpad, build, frames per second, the longest gap in each second, what you
saw, the two moved cards and the file after reopening. The numbers come from
`metalperftrace`, which macOS always keeps. It has one row per second, so it
cannot tell a stall from a lifted finger or give the exact zoom level. After a
rest it counts no frames for about 2 seconds, although the board is drawn. The
script lets you move for 3 seconds before it measures 15, and leaves out the
first and last of those.

**Pass.**

- The median is at least 59 frames per second in every gesture.
- No gesture has more than one second with a gap over 50 ms.
- You saw no stall.
- Each drag moved one card, and both stayed in place after reopening.

**Paste** the printed result into #274 and link it from #330. On a large
display, run it once more with the window maximized. That draws the most.

The app runs from a temporary folder inside a macOS sandbox. It cannot write
to your home folder or `/Applications`, change your preferences or use the
network. The script compares the installed app and its settings before and
after, and removes the test copy.

## Finder in a temporary account

Choose a Mac with no Rísta in `/Applications` and nothing at
`/usr/local/bin/rista`. Both places are shared by all accounts, so the script
stops if it finds a copy, or if `/usr/local/bin` exists and only an
administrator can read it. As an administrator, run

```sh
ls -d /Applications/Rista.app /usr/local/bin/rista
sudo sysadminctl -addUser rista-qa -fullName "Rista QA" -password -
cp scripts/dev/acceptance.py /Users/Shared/
```

**Do.** Log in as `rista-qa` at the screen, not over SSH. Open Terminal and run

```sh
python3 /Users/Shared/acceptance.py finder
```

Follow the prompts. Download the DMG in Safari, drag Rísta to Applications and
open it. Double-click two notes with Rísta closed and two with it open. Close
the last window and click the Dock icon. Cancel one `rista://` request and
accept the next. Install the command-line tool from the **Rísta** menu. An
administrator approves the drag to Applications and the command-line tool.

**Recorded.** Mac, macOS, account type, build, what macOS asked at first
launch, the default app before and after, and each open. The result is also
saved in `/Users/Shared`, so it outlives the account.

**Pass.** Every row says `pass`. At first launch macOS asks once whether to
open an app from the internet and warns about nothing else.

**Paste** the printed result into #330. Then log out and, as an administrator,
remove what the check added.

```sh
sudo rm -r /Applications/Rista.app
sudo rm /usr/local/bin/rista
sudo sysadminctl -deleteUser rista-qa
rm /Users/Shared/acceptance.py
```

## A folder shared by two Macs

Follow [Two Macs and a provider](external-file-recovery.md#two-macs-and-a-provider)
once for each provider and reconnect order. Most steps run over SSH. The guide
lists the ones that need the screen, what is recorded and when it passes. One
of the Macs can stay behind its lock screen.
[Syncthing](external-file-recovery.md#the-run-with-syncthing) was run on
24 December 2026. iCloud Drive has not been run.

**Paste** the comparisons and the step report into #407.

## iPhone

Install the signed build. Copy [Coast Journal](fixtures/Coast%20Journal) to a
folder in Files and keep an untouched copy on the Mac.

**Do.** Follow the [iPhone walkthrough](iphone.md#build-and-verify), steps 1–9.
Do not skip these.

- [ ] Share a link from Safari, close Rísta before confirming, reopen and
  confirm. Do the same from the widget and from each shortcut.
- [ ] In airplane mode, type beside a non-ASCII word without saving. Close and
  reopen the app, then restart the phone and open the draft again.
- [ ] Revoke folder access, then choose the folder again. Change a note on the
  Mac while the phone holds an unsaved draft of it. Keep both versions.
- [ ] Go through one note with one hand, with VoiceOver, and at the largest
  text size, in light and dark.

**Recorded.** Model, iOS, build, provider, text size and appearance. A
screenshot of each conflict and recovery screen. The comparison on the Mac:

```sh
git diff --no-index -- "original/Coast Journal" "returned/Coast Journal"
```

**Pass.** Each capture is saved once, in the place you confirmed. Every draft
comes back with its text and insertion point. Both sides of the conflict exist
as files. The comparison shows only your own edits, with YAML, Unicode, line
endings and attachments unchanged. Links open the same notes on the Mac.

**Paste** the record, the checked list and any failure into #404. Add install and
update results from TestFlight to #478.

## iPad

Install the signed build and connect a hardware keyboard and a pointer. Copy
Coast Journal as for iPhone.

**Do.** Follow the [research session](ipad.md#repeatable-research-session),
steps 1–8. Do not skip these.

- [ ] Work in two panes. Drag a tab, a heading and a file from Files into a
  note. Use the outline and the inspector.
- [ ] Rotate, make the window compact, switch apps, resume and expand.
- [ ] Edit one note in two windows. Save the first, then the second. Save a
  copy while the other pane has unsaved, selected text. Swap the panes and
  repeat.
- [ ] Repeat with touch, pointer, keyboard shortcuts, Tab with Full Keyboard
  Access, VoiceOver and the largest text size, in light and dark.

**Recorded.** The same as for iPhone, plus window size and input method.

**Pass.** Pane order, tabs, selection and drafts survive every change of size
and every pause. Both versions of the note exist, and the other pane keeps its
text and selection. The comparison on the Mac shows only your own edits, and
every new link opens its note there.

**Paste** the record, the checked list and any failure into #405. Add install and
update results from TestFlight to #478.

## Android phone and tablet

Install the signed build on both. Copy Coast Journal to local storage and to a
document provider that needs a network, such as a cloud drive.

**Do.** Follow the [Android walkthrough](../android/README.md#build-and-verify).
Do not run the connected tests on a device that holds a tester's drafts. Do
not skip these.

- [ ] Rotate while typing, go Back through three notes, move focus with a
  keyboard, use the largest text size and TalkBack, in light and dark.
- [ ] In airplane mode, capture from the widget and from a launcher shortcut.
  Share the same link twice. Force stop Rísta, reopen it and save.
- [ ] Remove Rísta's folder access in system settings, then restore it. Turn
  the network off during a save to the provider. Change a note on the desktop
  while the device holds a draft of it.

**Recorded.** Models, Android versions, build, provider, text size, and how
long a cold start and a repeated search take. The comparison on the desktop,
as for iPhone.

**Pass.** Two equal shares give one note. Every draft comes back. Save never
replaces a changed file without asking, and both versions can be recovered
from the draft, a copy or **History**. The comparison shows only your own
edits, with Unicode names, YAML and media unchanged.

**Paste** the record for each device, the checked list and any failure into #406.
Add install and update results from Google Play to #479.
