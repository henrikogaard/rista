# Native desktop candidates

The download for Apple Silicon Macs is the packaged baseline. Linux and
Windows packages are **experimental and unsigned**, without automatic
updates. Use a disposable desktop account, a local filesystem with hard
links, and a copy of your vault.
[v0.8.0](https://github.com/henrikogaard/rista/releases/tag/v0.8.0) is the
first release with them. A release that has them names each package in its
notes.

- [Automated checks](#automated-checks), the [Windows check of a later build](#windows-check-on-25-december-2026), the [check of 0.8.0](#check-of-the-080-packages-on-24-december-2026) with [screen readers, Wayland and 150%](#screen-readers-wayland-and-150), and the [earlier records](#desktop-check-on-22-december-2026)
- [Stage a package](#stage-a-package), then [install, update or remove it](#install-update-or-remove)
- [Build on the target machine](#build-on-the-target-machine)
- [Check the installed app](#check-the-installed-app) and [platform differences](#platform-differences)
- [Publish verified packages](#publish-verified-packages)

| Configuration | Evidence | Still to verify |
| --- | --- | --- |
| Apple Silicon macOS | The bundle declares macOS 13 as its minimum. [Earlier rendered checks](rendered-checks.md#screenshot-record) used macOS 27.0 and development revision `c9c762a`. On 25 December 2026 `b4612c5` was used on macOS 27.0 [beside 0.8.0](#windows-check-on-25-december-2026). | Other OS versions and regression checks for this change |
| Ubuntu 24.04.5 x86_64, XFCE X11, software rendering | [Check of 0.8.0](#check-of-the-080-packages-on-24-december-2026) at `c5fc3c9`: install, update from 0.7.0, use, Norwegian input, conflicts, links, 125% scale and removal. 150% scale was looked at in [the package before it](#check-of-the-packages-from-main). [Orca 46.1](#screen-readers-wayland-and-150) was tried the same day. | A graphics card, and Orca in a later version |
| Ubuntu 24.04.5 x86_64, Wayland in Weston 13.0 and in Mutter 46.2 inside another session, software rendering | [The same 0.8.0 package](#screen-readers-wayland-and-150): windows, Norwegian input, copy and paste, menus, links and 200% scale. | A whole GNOME or KDE session, 125% and 150% scale, a graphics card |
| Ubuntu 24.04.5 x86_64, GNOME X11, Mesa lavapipe | [Earlier Linux report at `20c3b02`](https://github.com/henrikogaard/rista/issues/329#issuecomment-6203148076) covers launch, desktop entry, Ctrl shortcuts, notes, boards and preview. | The current package |
| Debian 12 x86_64 and ARM64 | The same report records builds, clippy and 356 tests. | Current package and interactive checks on each architecture |
| Windows 11 LTSC x64, build 26100, software rendering | [Check of 0.8.0](#check-of-the-080-packages-on-24-december-2026) at `c5fc3c9`: install, update from 0.7.0, use, Norwegian input, conflicts, links, file handlers, 125% scale, the unknown publisher warning and removal. The check was shorter than on Ubuntu. The fixes from the check before it were seen [at `c3c9388`](#windows-after-the-fixes). [Narrator and 150% scale](#screen-readers-wayland-and-150) were tried the same day, and again [at `b4612c5`](#windows-check-on-25-december-2026). | A graphics card, a larger screen, and Narrator with the fixes made after `b4612c5` |

A whole desktop session on Wayland, screens with high DPI, Windows on ARM,
network shares and other distributions remain unqualified. A headless CI
result alone cannot verify a desktop. Track host-specific evidence on
[#329](https://github.com/henrikogaard/rista/issues/329).

## Automated checks

[CI](../.github/workflows/ci.yml) runs these jobs on pull requests and on
every push to main. Neither waits for the other or for macOS.

| Check name | Runner |
| --- | --- |
| Linux x64 (Ubuntu 24.04) | `ubuntu-24.04` |
| Windows x64 (MSVC) | `windows-2025`, which is Windows Server and not Windows 11 |

Each job builds `rista` from the locked dependencies, runs the
[headless check](#check-the-installed-app) on that executable and then runs
the Rust tests. The tests still run if the headless check fails. The Windows
job also checks that the executable needs no Visual C++ runtime. The build
uses optimisation level 1 without LTO, so the tests can reuse it. It is not
a package.

The job summary and the `native-check-linux` and `native-check-windows`
artifacts hold the commit, runner image, toolchain, executable digest, test
counts and the name of each failed test. GitHub keeps them for 30 days. In
a pull request `commit` is the merge GitHub tested and `head` is the branch.

A pull request that changes only Markdown or screenshots skips both jobs.
Fixtures and guides that the tests compile in still count as code. The jobs
have read-only access, no secrets, a 40-minute limit, and stop when a newer
push replaces them.

GitHub doesn't charge for standard runners in a public repository. Without
a cache the checks took 14 minutes on Linux and 18 on Windows on 22 December
2026. The packages took 12 minutes on Linux and 20 on Windows.

To run the same checks locally:

```sh
export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 \
  CARGO_PROFILE_RELEASE_OPT_LEVEL=1 CARGO_INCREMENTAL=0 PYTHONUTF8=1
mkdir -p out/ci
cargo build --release --locked --bin rista
python3 scripts/native.py smoke target/release/rista --record out/ci/smoke.json
cargo test --release --locked --no-fail-fast \
  --config profile.release.package.gpui.debug-assertions=true \
  --config profile.release.package.gpui-macros.debug-assertions=true \
  2>&1 | tee out/ci/tests.log
python3 scripts/native.py report out/ci
```

Without the two `--config` lines GPUI doesn't record where controls are, and
the tests that click on one fail. The built app never has these assertions.

On Windows use Git Bash, `python` and `target/release/rista.exe`, and add
`python scripts/native.py runtime target/release/rista.exe`. Clone with
`git clone -c core.autocrlf=false`, because tests compare fixtures byte for
byte.

## Windows check on 25 December 2026

The Windows package from [run 51711136906](https://github.com/henrikogaard/rista/actions/runs/51711136906),
built from [`b4612c5`](https://github.com/henrikogaard/rista/commit/b4612c5551b01e914c38d77e342333950a1df002)
in [pull request 503](https://github.com/henrikogaard/rista/pull/503), was used
on the Windows desktop of the [0.8.0 check](#check-of-the-080-packages-on-24-december-2026),
with and without Narrator. It is newer than 0.8.0. Its SHA-256 is
`47551a8c01775f3b80f276d72cbd4201e4482f33db446c7892db9d1211e9befb`, and that of
the installed executable is
`56e8dd28b0dd9febeef0ead1302593e363177a74f3ec2b458ff7cec6432f0c25`. What
Narrator said was read from its log and not heard as sound.

**Passed:**

- Installing over 0.8.0. The tabs came back, and 198 files of settings, history
  and notes were unchanged.
- Typing with a Norwegian layout, paste, undo, redo, reopening, and deleting and
  restoring a note.
- Narrator in Live and Source: lines, letters, the selection and the word that
  was just typed. A note took letters as soon as it was open.
- Narrator at files with their level, at open tabs with their place and how many
  there are, and at text fields. It said forms as they opened, each refusal of a
  date, messages about problems, the number of matches in a note and in the
  vault, and the name of a picture, a folder, the graph and the tasks.
- Narrator in Settings: pages, switches, choices, numbers and text fields.
- Tables, boards, cards and lists in a `.base` file with the keyboard and
  Narrator, also in a note: cells, sorting, groups that fold, and the tabs of the
  views.
- At 100% and 150% the ring was whole at both ends of a wide row. In the smallest
  window, 886 × 481, the lists for notes and commands were whole. With
  **Interface size** 16 the number of open tabs and the hint in the search field
  of a database fit.

**Failed, and fixed after this check.** The first six were
[tried again](#the-fixes-with-narrator) the same day. The rest is known from
tests:

- In Preview, Narrator's scan mode stopped Rísta for good in a note with a task,
  a table or a callout. Their text was also read before the rest of the page.
  0.8.0 gives a screen reader no text there and is not affected.
- Narrator said nothing for the row the arrows chose in quick open, commands,
  search, menus, open lists of values and the list of attachments.
- The text of a question was not said, only its title and buttons.
- Folding a heading in Live took the keyboard from the button to the page.
- The field of an open database cell didn't say which note it belonged to, a
  folder without notes was silent in the sidebar, and the number of results in
  the search in Settings was not said. The title of a dialog with a field and the
  name of a folder could be said twice.
- After a shortcut that was refused, the keyboard was in the search field.
- A click on the edge of a row in a database in a note also opened the database
  as text.
- **1 missing link** in the status bar was larger than the words beside it.

**Seen, and left as they are:**

- In two of the starts Narrator said nothing at first. In one of them it spoke
  once the Start menu had been opened and closed. In two others, from the Start
  menu, it spoke at once. The likely cause is in the library that opens the
  window.
- In Live, **H** in scan mode found no headings. In Live and Source, Backspace
  said nothing, and Ctrl with an arrow said one character and not the word.
- At the end of Preview, scan mode began at the top of the same page again. The
  text is told in another way now, and with the later build the last line is said
  again instead.
- A wide picture in a callout or a table cell is cut at the right, and a database
  in a subfolder is not found by its file name. Write its path, as in
  `![[Boats/Fleet.base]]`. 0.8.0 does the same.

**Not checked:** Ubuntu with Orca.

### The fixes with Narrator

The package from [run 51840157608](https://github.com/henrikogaard/rista/actions/runs/51840157608),
built from [`2f20d60`](https://github.com/henrikogaard/rista/commit/2f20d60),
was used on the same desktop later that day. The SHA-256 of the installer is
`011b627bc3e20f705b6db79690b33a5fb407f994ae67101fd96bd51144c00595`, and that of
the installed executable is
`9e4e88de1dad08b1fcd0e9e5be7701bd6e1516d3d11e3bb4fdb6eae4662c1afb`. What
Narrator said was again read from its log.

- Scan mode read notes with tasks, a table and a callout in Preview, and Rísta
  answered all the time. A longer note with all of these was read once, from the
  top down.
- The row the arrows chose was said in quick open, commands, search, the lists of
  attachments and of links to notes, menus, and the values of a setting and of a
  database cell. Most were said with their place, as in "2 of 16".
- A question said its whole text. Nothing was deleted when it was left with Esc.
- Folding a heading in Live left the keyboard on the button, and it said
  "collapsed" and "expanded".
- An open database cell said its note, a folder without notes said its name, and
  the search in Settings said the number of results.
- After a shortcut that was in use, Narrator said why it was refused, and the
  keyboard was on **Record**.

**Seen, and left as it is:** in Live, scan mode went no further down than the last
line of the first properties, callout or table, and said it again. Rísta answered
all the time. The library that tells Windows about the text gives an empty line
after the last one.

The same commit was used on an Apple Silicon Mac with macOS 27.0, beside 0.8.0
and without VoiceOver. On a board and in a list, the names of the columns stayed
out of sight after End and Home. That is changed since, and known from tests
only.

## Check of the 0.8.0 packages on 24 December 2026

The packages from [release run 51554665471](https://github.com/henrikogaard/rista/actions/runs/51554665471),
built from [`c5fc3c9`](https://github.com/henrikogaard/rista/commit/c5fc3c9bd51f5dd8c4ca7417e284a223c99bb5b3),
were installed, used and removed on the two desktops of the
[earlier checks](#desktop-check-on-22-december-2026). They are the files in the
[v0.8.0 release](https://github.com/henrikogaard/rista/releases/tag/v0.8.0),
with the same SHA-256.

| Desktop | SHA-256 of the package | SHA-256 of the installed executable |
| --- | --- | --- |
| Ubuntu 24.04.5, XFCE, X11, Mesa software rendering | `08f8f75c7dbd1415ff840221078a83800084f7c927a761840925e9023e46391c` | `85216b49a442310fefc4e39a978a5846ed90de78af951559ddbf7067403b8a94` |
| Windows 11 LTSC, build 26100, Direct3D 11 in software | `a9a47c9f83bf896f1ae5c24ba11da5a7702ad03ea5e3193d524c069781abf747` | `2a5dd4749a99f3cd5ecad0b0da9d509c3e16c4fb7d1fbbee0f17e3e4ca5b5257` |

**Passed on both:**

- Updating from 0.7.0, the package [from main](#check-of-the-packages-from-main).
  The tabs, the window's size and the settings came back. 161 files of settings,
  history and notes were unchanged by SHA-256. Installing 0.8.0 over itself
  changed none either. Removing it left 465 files on Ubuntu and 203 on Windows
  unchanged.
- Typing with a Norwegian layout, table and database cells, and quitting right
  after typing.
- Notes, table rows and database cells that another program changed. Its text
  was never written over, and quitting at once was refused. What you typed in a
  table cell can still be lost, as described [below](#text-in-a-table-cell).
- Notes opened from the file manager, and `rista:` links with Rísta closed and
  from a browser.
- 125% scale. What was opened was sharp and whole.

**Passed on Ubuntu**, which had not seen them: the fixes in the list from the
[check before it](#check-of-the-packages-from-main), apart from the toolbar of a
database, which was not looked at in a narrow pane. Windows saw them
[at `c3c9388`](#windows-after-the-fixes), and most of them were not tried again
there in 0.8.0.

**Failed, and fixed after this check.** The 0.8.0 packages don't have these
fixes:

- With **Interface size** 16 in a low Settings window on Ubuntu, the buttons at
  the bottom of the theme editor were cut off. In the smallest window they were
  out of sight, and at the normal size they were cut in half there. Tab doesn't
  bring them into view, so scroll down with the wheel to reach them.
- The message that a note couldn't be saved before quitting didn't name the
  note, and stayed after the conflict was solved.
- Starting while the vault's folder was missing gave a message about the file
  of one tab, and none about the folder.
- **Compare changes** showed every line between two changes as removed and
  added.

**Seen, and left as they are:**

- What you type in a table cell [can be lost](#text-in-a-table-cell).
- On Ubuntu the background of inline code covers only the lower part of the
  letters, in Preview and in table cells in Live. Later versions draw it higher.
- On X11 the dimming behind a dialog also covers a strip outside the window. In
  XFCE's panel, two windows in one button are called `no.ogard.rista`. On a
  screen 800 pixels high the buttons of the system's file dialogs are below the
  edge.
- In Source and Split, the Markdown signs on the lines you are not in are faint.
  In Live, an opened callout has a darker patch behind its text, and an opened
  title moves about 10 pixels.
- A message about a cell that wasn't saved stays over other notes until you
  close it.
- On Windows the uninstaller leaves a folder of 4.4 MB in `%TEMP%`, Inno Setup's
  copy of itself. The next uninstaller took the old one away.

### Text in a table cell

If another program changes the row of a table cell you are writing in, the cell
closes and what you typed is not saved. It is only in a message, so copy it from
there before you close the message, switch vault or quit. Rísta doesn't ask
before the tab closes, because the note itself is saved. The other program's
text is intact. 0.7.0 does the same.

### What Windows says about the publisher

The installer was opened from Explorer with the mark of a file from the
internet. Windows showed this, word for word:

> **Windows protected your PC**
>
> Microsoft Defender SmartScreen prevented an unrecognized app from starting.
> Running this app might put your PC at risk.

Below it were the link **More info** and the button **Don’t run**. **More info**
added “App: rista-0.8.0-windows-x64.exe”, “Publisher: Unknown publisher” and the
button **Run anyway**. Neither button was pressed. Rísta was installed from a
file without the mark.

### Screen readers, Wayland and 150%

Later the same day the public packages were tried on the same two desktops with
Orca 46.1 and Narrator, under Wayland, and at 150% on Windows. What the screen
readers said was read from their logs and not heard. The
[whole result](https://github.com/henrikogaard/rista/issues/329#issuecomment-8037506298)
is on #329. This is what 0.8.0 does:

| | Orca | Narrator |
| --- | --- | --- |
| Tabs, toolbar buttons, switches in Settings | Read | Read |
| Letters as you type them | Read, and saved correctly | Read, and saved correctly |
| Words, lines, the selection, the insertion point and the names of text fields | Not read | Not read |
| Files and folders in the sidebar | Read | Can stay silent |
| Rows in quick open, commands and search, and menu entries | Read | Not read |
| Dialogs, questions and messages about problems when they appear | Not announced | Not announced |
| Buttons in a dialog with Tab | Most are read, but the first one can be silent | Most are read |
| The text of a question | Not read | Not read |
| Boards, tables in a `.base` file and the text in Preview | Not read | Not read |
| A whole note | Not tried | Line by line in Live in scan mode, each line twice and tables as Markdown |

- **Keyboard.** Cards on a board and cells in a `.base` table can't be reached.
  In a note opened in Live with the keyboard, what you type is lost until you
  have gone to the title or a line.
- **Settings.** Most choices are read without the name of their setting. The
  rows of an open list of values are not read, and neither is which page is
  open.
- **Wayland.** Moving, resizing and maximizing, `æøå` and accents, copy and
  paste with other apps, menus, a second window, links and 200% scale worked.
  On a small screen the window or Settings can reach below the edge until you
  maximize it.
- **150% on Windows.** Text was sharp, the window, menus and dialogs fit, and
  clicks and drags landed right. The screen was 1280 × 800, where Windows
  doesn't offer 150%, so the scale was forced.
- **Low windows and larger text.** Quick open and commands are cut off at the
  bottom of a low window on every system. With **Interface size** 16 the number
  of open tabs can show as dots, and the hint in the search field of a database
  is cut.

**Changed after 0.8.0:** text fields, dialogs, messages, `.base` files, Preview
and Settings give a screen reader their names and texts, cards and cells are
reached with the arrows, you can type in a note as soon as it is open, and the
lists, the number of tabs and the hint fit. Most of this was
[tried on Windows](#windows-check-on-25-december-2026) the next day, and none of
it on Ubuntu.

A screen reader is now also told which row the arrows choose in lists and menus,
and in Preview that the text has the keyboard. That is known from tests, and has
not been heard with Narrator or Orca.
[Keyboard and screen readers](accessibility.md#what-a-screen-reader-is-told)
says what is told and what is left.

### Not checked on either desktop

A whole GNOME or KDE session, a graphics card, 125% or 150% under Wayland, 150%
on a larger screen, moving a window between screens with different scale, NVDA,
JAWS, and the toolbar of a database in a narrow pane. On Ubuntu, **Choose…** in
the import dialog was not tried again once a file chooser was installed.

## Desktop check on 22 December 2026

The packages from [run 51040346614](https://github.com/henrikogaard/rista/actions/runs/51040346614)
were installed, used and removed on two disposable desktops. They were built
from [`652ca2a`](https://github.com/henrikogaard/rista/commit/652ca2aff0ab4289bcafe509deb634c9a2f1ca1c),
a pull request, so the release workflow refuses them.

| Desktop | SHA-256 of the package | SHA-256 of the installed executable |
| --- | --- | --- |
| Ubuntu 24.04.5, XFCE, X11, Mesa software rendering | `2b0ef9071b392eb86646247359b2577cbb5f4e9f03df9b85c40a393c08af8528` | `85328cec02c66fd61239847a32b97f03e33fa5dd861979410c62adb75900b7da` |
| Windows 11 LTSC, build 26100, Direct3D 11 in software, 100% scale | `2c5e6deec405dd9c185190b065c297fbc6faed3ad225bec92dbd49db57736dc8` | `312daa1f0b65e111983390a7150db4cbf69df172184c81328c39597fb919eac3` |

**Passed on both:** installation without administrator rights on Windows and
through apt on Ubuntu, launch, the four views, search, saving, quitting and
reopening, page history, trash, a conflict with another program, Settings in
its own window, the keyboard in light and dark, **Open with**, and cancelling
and accepting a proposed write. Removing the app left settings, history and
notes unchanged by SHA-256: 48 files on Ubuntu and 82 on Windows. No Visual
C++ runtime was installed on the Windows desktop.

**Failed, and fixed after this check:**

- In Live, typing after another program had changed the open note overwrote
  other text. This affected macOS as well, and every release since 0.4.0.
- With a Norwegian layout on Ubuntu, `æ` and `å` typed quotes and brackets in
  Source and Split.
- No `rista:` link worked on Windows.
- On Ubuntu the close button was cut off unless the window was maximized, a
  right-click on a tab opened the window manager's menu over the tab's, and
  each line of a file with CRLF line endings ended in a small box.
- On Windows the app had no icon, version or proper name, **Open in default
  app** did nothing for a PNG, and the first window began 4 pixels above the
  screen.
- On both, a wide image in Live ran past the text, **Saving paused** stayed
  after the conflict was solved, and the question before a link adds text
  didn't show the text.

### Windows recheck the same day

The Windows package from [run 51088070127](https://github.com/henrikogaard/rista/actions/runs/51088070127),
built from [`0373852`](https://github.com/henrikogaard/rista/commit/0373852d8f1e710840dc9b923f9232a3252d82f4),
was used on the same Windows desktop. Its SHA-256 is
`07caf81038c3efd85a7892239cf56f67ce072d283661c201e6e5f68dd705a481`, and that
of the installed executable
`e966edec09e98be8bb4a45d0bde969bb50c44448a5fee9dc3ec168109734c16e`.

The Windows and shared fixes above held. Notes that another program changed
kept their text byte for byte, `rista:` links opened and appended after a
question, and no note made Rísta contact a server, apart from the SVG
pictures described [below](#platform-differences). Removing the app left all
166 files of settings, history and notes unchanged by SHA-256.

**Failed, and fixed after this recheck:**

- In a note with CRLF line endings, every new line was written with LF, and
  Enter in Live left two extra blank lines.
- With a Norwegian layout, `~` or a grave accent followed by space was
  written twice in Source and Split.
- Dragging a board card by a link in it also opened the link.
- Markdown files opened with Rísta had no icon in Explorer.

### Check of the packages from main

In the night to 23 December 2026 the packages from
[run 51181476454](https://github.com/henrikogaard/rista/actions/runs/51181476454)
were installed, used and removed on the same two desktops. They were built
from [`e564dcc`](https://github.com/henrikogaard/rista/commit/e564dccb04ab110ad0868b93e234b7907a5797f3)
on main.

| Desktop | SHA-256 of the package | SHA-256 of the installed executable |
| --- | --- | --- |
| Ubuntu 24.04.5, XFCE, X11, Mesa software rendering | `4a46d560136ed779e8ec50e125ac2959b2492248d83afd49095d4f60e993c14c` | `34506b8e3559891affb1c883d43ee5044ab9d84276e49d4de55cfdeaaf720c9c` |
| Windows 11 LTSC, build 26100, Direct3D 11 in software | `169a88c4fde2dbc697121d1213c63ca8b3f969790e90a4a28d8e61bf61eef3a0` | `36de5083495c73563087c6f348fef3d5f231c59fab870742dae92079c57a1004` |

**Passed on both:** the fixes in the two lists above, apart from the faults
below. An open table or database cell was saved by **Ctrl+S**, closing,
quitting and switching vault, and never replaced what another program had
written to its row. Saved tabs came back when a link or the file manager
started Rísta. Installing the package over itself and removing it left
settings, history and notes unchanged by SHA-256: 420 files on Ubuntu and 378
on Windows. At 125% scale text was sharp and clicks and drags landed right,
and Ubuntu was looked at in 150% as well.

**Failed, and fixed after this check:**

- In Live, a table turned into raw Markdown after a changed cell was left,
  and the next letters went into its row. The first click in a code block put
  the insertion point after the block. After a tag was renamed it could stand
  in the hidden properties.
- `%`, `=` and `$` after a space left a second sign at the end of the line in
  Source and Split. On Ubuntu with a Norwegian layout, `¨` or `´` followed by
  space was written twice there.
- Lines with CRLF pasted into a note with LF kept CRLF, and typing at several
  places in a CRLF note split its line breaks.
- Starting while the vault's folder was missing emptied the list of saved
  tabs.
- When a table cell could not be saved, quitting and closing the tab didn't say
  which note or what text it was about.
- A window saved at 100% was larger than the screen at 125%.
- On Ubuntu, **Open another folder…** and **Save as…** did nothing and said
  nothing when no file chooser portal was installed. On Windows, **Save as…**
  wrote a file without `.md`.
- Smaller faults in the title field, quoted tags, `^` in the middle of a
  line, extracted headings, the toolbar of a database in a narrow pane,
  Settings with large text, and the window icon on Ubuntu.

**Seen, and left as they are:** the window's place on X11 and XFCE's 2x
scaling, both [below](#platform-differences). A click at the very edge of a
text field gives it focus but no insertion point. In the UI Automation tree
some lists, status texts and **Quick open** rows have no name, and the chosen
page in Settings is not marked as selected.

#### Windows after the fixes

Late on 23 December 2026 the Windows package from
[run 51426314646](https://github.com/henrikogaard/rista/actions/runs/51426314646),
built from
[`c3c9388`](https://github.com/henrikogaard/rista/commit/c3c9388da639771be66b85eaf027ca570511d380)
on the branch with the fixes, was used on the same Windows desktop. Its
SHA-256 is `cf79061b4ca2ab2f0c3c648d51eafd1c1e62f99969a6af2133454365708c1423`,
and that of the installed executable is
`b24989da2c4dd6ffb5e2236e59a0afb61fc45bc9e90d1df8b68f55ff13bf1540`.

**Passed:** the fixes in the list above, apart from what applies only to
Ubuntu. Wide pictures in Preview, Settings with the keyboard, and text that
used to stop the Markdown parser passed as well. Installing the package over
itself and removing it left 366 files unchanged by SHA-256.

**Seen, and left as they are.** The same code is in `e564dcc`:

- If another program changes the row of an open table cell, and you quit in
  the moment after Rísta has read the file, the app closes before you can read
  that your text was not saved. The other program's text is intact.
- A click on the very first letter in the first column of a table can open the
  row's menu instead of the cell.
- The sidebar grows with the window until the next start.
- In Settings, the name of the page you left stays bright until the pointer
  moves.

**Not checked:** the toolbar of a database in a narrow pane, and pasting LF
lines at several insertion points in a CRLF note.

Ubuntu was not part of this check, because the host of that desktop stopped
answering. The fixes were seen there in
[0.8.0](#check-of-the-080-packages-on-24-december-2026), apart from the toolbar
of a database.

## Native check on 13 December 2026

At [`1e4bda8`](https://github.com/henrikogaard/rista/commit/1e4bda84addd2523505f7371e68d376c8475ccfe),
Rust 1.100.1 built the locked binary on both hosts. Each binary opened a
temporary vault through the CLI, created a note under a Unicode path,
refused a duplicate, appended exact bytes and checked history, search,
links and backlinks. The build used optimisation level 1 with LTO disabled.

| Runner | Native tests | SHA-256 of the tested executable |
| --- | --- | --- |
| [Ubuntu 24.04 x86_64](https://github.com/henrikogaard/rista/actions/runs/49137939173/job/151155935704) | 729 passed, 1 ignored | `43ccf5fc28a6269165d82fd23d079436d32df643e4b52a55d52f0615eab61d1c` |
| [Windows Server 2025 x64, build 26100](https://github.com/henrikogaard/rista/actions/runs/49137939173/job/151155935423) | 696 passed, 9 failed, 1 ignored | `9e76da7d3fa475d6e716c08ee7c14a3a4dc5e0ea545a224da5f203ebed2647c1` |

Windows failures involved template locations, relation and link paths, and
attachment moves. The ignored case is a manual large-vault benchmark.
The runners did not install packages, open a graphical session or publish
the binaries. These results apply to the recorded revision only.

### Windows recheck

On 13 December 2026, [Windows Server 2025 x64, build 26100](https://github.com/henrikogaard/rista/actions/runs/49144845513/job/151177985363)
verified the path fixes at [`8379d72`](https://github.com/henrikogaard/rista/commit/8379d72d2b6c1ddf3125f2dc656f31882bda6384).
Rust 1.100.1 built the locked binary with the same profile. The disposable
vault passed the CLI checks above. The executable's SHA-256 was
`6932b766b423be2e99f548f3ab3d8b03811158f982992c9ea266aabfaf11a470`.

All 706 test names matched the first Windows run. The three template tests,
three relation and link tests and three attachment and rename tests that
failed earlier all passed. Overall, 705 passed and none failed. Only the
manual 5,000-note benchmark was ignored. Installation and graphical checks
remain open.

## Stage a package

[Native candidates](../.github/workflows/native-candidates.yml) builds the
Debian/Ubuntu amd64 package and the Windows x64 installer. It signs and
publishes nothing. It runs in three ways:

| Started by | Source | Artifact |
| --- | --- | --- |
| **Actions → Native candidates → Run workflow** on main | A tag `vX.Y.Z` or a full commit SHA on main | `rista-candidate-linux-x64`, `rista-candidate-windows-x64`, kept for 90 days |
| A release tag | The tagged commit | The same names, in the Release run |
| A pull request that changes packaging | The head of the pull request | `rista-unmerged-linux-x64`, `rista-unmerged-windows-x64`, kept for 14 days |

Packages from a pull request are for testing the packaging. Their file names
end in `-unmerged`, `candidate.json` names the pull request, and the release
workflow refuses them.

Each job installs its package on the runner and runs the headless check on
the installed executable. It then writes a settings file and a note, installs
the package again and checks that both files are unchanged and that the app
reads the settings. Last it removes the app and checks that the files remain.
It also checks the version, the architecture and the file and `rista:`
handlers. A failed check leaves no artifact. No window is opened, and
installing the same version twice doesn't replace a test between two
versions.

An artifact holds the package, `candidate.json` with the commit, toolchain
and digests, `smoke.json` from the installed check, and `SHA256SUMS`. Each
job makes a full release build without a cache and stops after 90 minutes.
To stage again, start a new run instead of rerunning the old one.

Download with a GitHub account, then verify before installing:

```sh
gh run download RUN_ID --name rista-candidate-linux-x64 --dir candidate
(cd candidate && sha256sum -c SHA256SUMS)
```

```powershell
gh run download RUN_ID --name rista-candidate-windows-x64 --dir candidate
$meta = Get-Content -Raw -Encoding UTF8 candidate/candidate.json | ConvertFrom-Json
$installer = Join-Path candidate $meta.package
if ((Get-FileHash $installer).Hash -ne $meta.package_sha256) { throw 'Installer hash mismatch' }
```

## Install, update or remove

Back up the vault and quit Rísta first. The vault, its history and your
settings are separate from the app, and installing or removing leaves them.
Settings are in `~/.config/rista` on Linux and
`%APPDATA%\ogard\rista\config` on Windows.

If a sync service or another program can change your notes while you write, know
that [text in a table cell](#text-in-a-table-cell) can be lost.

A checksum shows that a file is the one that was checked. It doesn't show
who made it, and these packages have no signature that does. For a package
from a release, compare it with the checksum file beside it. The names below
use X.Y.Z for the version.

### Debian and Ubuntu, amd64

```sh
sha256sum -c SHA256SUMS-linux-x64
sudo apt install ./rista_X.Y.Z_amd64.deb
```

Install a newer package the same way. Add `--reinstall` for a package with
the same version. Remove with `sudo apt remove rista`. Rísta needs a
graphical session and a graphics driver with Vulkan or OpenGL ES.

### Windows 11, x64

```powershell
$expected = (Get-Content SHA256SUMS-windows-x64).Split(' ')[0]
if ((Get-FileHash rista-X.Y.Z-windows-x64.exe).Hash -ne $expected) { throw 'Installer hash mismatch' }
./rista-X.Y.Z-windows-x64.exe
```

Windows may [warn about an unknown publisher](#what-windows-says-about-the-publisher),
because the installer is unsigned. It installs for your user only and needs no
separate Visual C++ runtime. Run a newer installer to update. Remove Rísta under **Installed
apps**.

The installer offers to open `rista:` links if no app does so already. The
choice is off by default, and a silent install needs `/TASKS=protocol`. An
update keeps the registration, and removing the app removes it.

## Build on the target machine

Build locally to reproduce a package or to try a commit that isn't staged.
Use the commit and the `rustc` version in `candidate.json`. Nobody has
checked that two builds of a commit give the same digest, so compare
behaviour and not digests.

Use a clean checkout of the intended commit, Git, native stable Rust with
rustfmt and clippy, CMake and Python 3.9 or newer. Keep Rísta closed during
installation and the headless check. Use a new profile without folder
templates. Keep the checkout on the same commit through the installed check.

### Debian or Ubuntu

Use the native GNU Rust toolchain on amd64 or arm64. Example prerequisites
for Ubuntu 24.04 with the Mesa Vulkan driver follow. Use the appropriate
driver for your GPU.

```sh
sudo apt install build-essential git python3 cmake pkg-config \
  libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev \
  libssl-dev libzstd-dev libvulkan1 mesa-vulkan-drivers vulkan-tools \
  dpkg-dev desktop-file-utils xdg-utils
cargo fmt --check
cargo clippy --locked -- -D warnings
cargo test --locked
python3 scripts/native.py package
```

Stop on any error. The script validates the desktop entry, computes library
dependencies and builds a .deb. Inspect the package and compare its digest
with `package_sha256` in `candidate.json` before installing.

```sh
dir="out/native/$(git rev-parse HEAD)/$(rustc -vV | sed -n 's/^host: //p')"
cat "$dir/candidate.json"
sha256sum "$dir/"*.deb
dpkg-deb --info "$dir/"*.deb
sudo apt install --reinstall "$PWD/$dir/"*.deb
python3 scripts/native.py smoke /usr/bin/rista --candidate "$dir/candidate.json"
xdg-mime query default x-scheme-handler/rista
```

The desktop entry offers **Open With** for Markdown and a `rista:` handler.
Check the desktop's choice before invoking a URL. An older per-user desktop
entry or an earlier `rista` on the desktop's PATH can shadow this install.
If no window opens, start `/usr/bin/rista` from the desktop's terminal and
check `vulkaninfo --summary` in the same session. A Vulkan loader alone
doesn't provide a rendering device. In a VM check for Mesa lavapipe.

### Windows 11 x64

Use a Visual Studio 2022 x64 developer shell with the C++ desktop tools,
Windows SDK including `fxc.exe`, the `x86_64-pc-windows-msvc` Rust toolchain
and Inno Setup 6.3 or newer. Make `ISCC.exe` and Python available on PATH.
Run the following in PowerShell, stopping on any failure.

```powershell
cargo fmt --check
cargo clippy --locked -- -D warnings
cargo test --locked
python scripts/native.py package
$dir = "out/native/$(git rev-parse HEAD)/x86_64-pc-windows-msvc"
$record = Join-Path $dir 'candidate.json'
$meta = Get-Content -Raw -Encoding UTF8 -LiteralPath $record | ConvertFrom-Json
$installer = Join-Path $dir $meta.package
if ((Get-FileHash -LiteralPath $installer).Hash -ne $meta.package_sha256) { throw 'Installer hash mismatch' }
Start-Process -FilePath $installer -Wait
$exe = Join-Path $env:LOCALAPPDATA 'Programs\Rista\rista.exe'
python scripts/native.py smoke $exe --candidate $record
```

[`.cargo/config.toml`](../.cargo/config.toml) links the C runtime into
`rista.exe`. A `RUSTFLAGS` variable replaces that setting, and packaging then
stops because the executable needs the Visual C++ runtime.

Use the default per-user location or adapt `$exe`. The installer adds a
Start menu shortcut and Markdown **Open with** entries. It leaves PATH
and the default Markdown editor alone. Close Rísta before opening another
file or URL from Explorer. While it is open, use Ctrl+O or Ctrl+Shift+O.
Windows writers and the app share a profile lock and cannot forward writes.
[Read-only commands](cli.md) still see saved bytes.

### Updating a local candidate

Build the desired commit on the same OS, check the new digest and
[install it](#install-update-or-remove) over the old one. Recheck the
installed binary even if the version string hasn't changed.

## Check the installed app

The smoke command checks the installed binary's digest, version, machine and
checkout against the candidate, so check out the commit in `candidate.json`
first. It copies [Coast Journal](rendered-checks.md)
to a temporary folder, tests creation, duplicate rejection, exact UTF-8 and
CRLF appends, history, search, links and backlinks, then writes `smoke.json`.
It prints the folder, a launch command and two test URLs. For a build-only
check, pass a binary directly without `--candidate`. That skips the installed
identity comparison. Add `--record PATH` to keep a copy of the result.

1. Launch from the app menu and check the icon, title, resize and close. On
   Windows note whether a console window opens as well.
   Quit, then run the printed `open` command (prefix the quoted executable
   with `&` in PowerShell). Confirm `Fjord/東京/Ære + 100%.md` opens. Compare
   the note to `before.md` in the temporary directory before editing.
2. Try Ctrl+1 through Ctrl+4 for Live, Source, Split and Preview. Check both
   nested image links in Preview, including the resized wiki image. Ctrl-click
   the ferry link. Check **Open with** from the file manager with Rísta
   closed, then reveal an image and open it in its system app from Rísta.
3. Repeat the [keyboard and focus checks](accessibility.md) in light and
   dark appearances with Ctrl in place of Command. Try F6, arrows, Enter,
   Escape, Ctrl+K, Ctrl+F, Ctrl+Shift+F, Tab and Shift+Tab. Check visible focus
   and its return after a dialog. Record labels and state announced by Orca
   or Narrator, the display scale and any clipped controls.
4. With a Norwegian input source, type `æøå ÆØÅ`, compose accented text and
   paste `東京 🌊`. Undo, redo, save with Ctrl+S, quit and reopen. Verify the
   saved content, search it and restore the previous version from history.
   Repeat with an unsaved edit and a second editor changing the disk copy.
   Verify saving stops for the conflict and neither version is silently lost.
   Test restoration from trash on a disposable note.
5. Leave two tabs open and quit before each URL test. With the intended
   handler selected, pass the printed open URL to `xdg-open` or
   `Start-Process` as one single-quoted argument. Verify the note, and that
   both tabs and the window's size came back. On X11 the window manager
   chooses the place. Repeat with the append URL, cancel at the
   confirmation prompt and compare the note bytes before and after. Opening
   the executable directly bypasses OS registration.

Record the commit, OS build, architecture, display server, graphics driver,
keyboard layout, toolchain, package and installed SHA-256 values. Keep
`candidate.json`, `smoke.json`, command results and screenshots of the
disposable fixture. Mark every skipped or failed check explicitly.

## Platform differences

Linux and Windows have no native spellcheck, in-app PDF viewing, PDF export,
Quick Look, the macOS Share extension or Sparkle updates. Use a system PDF
viewer. On X11 the old window title `WM_NAME` is garbled, and `_NET_WM_NAME`,
which desktops show, is right. The window manager also chooses where windows
open there, so a saved position isn't restored.

On X11 a window that is too large for the screen opens at a size that fits. On
Wayland Rísta asks for the size the window had, and the compositor decides. The
sizes GPUI gives for the displays there are wrong with a scale such as 125 %. On
a small screen the window can then reach below the edge. Maximize it to see all
of it.

On Linux the system's file dialogs come from a portal of the desktop. The
package recommends `xdg-desktop-portal-gtk`. Without a portal that has a file
chooser, Rísta says that it can't show the dialog. XFCE's **Window Scaling** of
2x is not followed, while a **Custom DPI setting** is. Start Rísta with
`GPUI_X11_SCALE_FACTOR=2` in its environment to get the same size.

On Windows a console window shows for a moment when Rísta starts from the
Start menu, because the same program answers in a terminal. An SVG picture
can still make Windows contact a server that is named inside it. The library
that draws pictures looks such a file up before Rísta can refuse it.

With a screen reader on Linux or Windows, 0.8.0 lets you write but not hear the
text you have written, and dialogs and messages open without a word.
[The check](#screen-readers-wayland-and-150) has the details. Later versions
give the screen reader the name, the text and the insertion point of a field,
and say dialogs and messages as they turn up. Narrator did so
[on 25 December 2026](#windows-check-on-25-december-2026), apart from the text of
a question. That is changed since, and not tried again. Orca has not been tried
with them. See
[what is told and what is left](accessibility.md#what-a-screen-reader-is-told),
also for what to do when Narrator is silent after Rísta has started.
Orca does not get the value of a list of values, so on Linux its name says the
value too.

| | macOS | Linux | Windows |
| --- | --- | --- | --- |
| Package | Signed and notarized | Unsigned .deb | Unsigned per-user installer |
| Updates | Offered by the app | Install a newer package | Run a newer installer |
| Shortcuts | Command | Ctrl | Ctrl |
| Opening a file or link while Rísta runs | Opens in the running app | Opens in the running app | Refused with a message. Quit Rísta or open it from the app |
| Rendering | Metal | Needs Vulkan or OpenGL ES | Direct3D |

## Publish verified packages

Only the owner starts this, once per release or once per platform. A tag
publishes the macOS app and stages Linux and Windows. Nothing publishes the
staged packages by itself.

1. Stage the release commit. Either let the tag do it, or run **Native
   candidates** with the commit SHA before tagging that commit.
2. Download both artifacts and verify them. Install, update, use and remove
   them on Ubuntu 24.04 and Windows 11 as described above. Record the results
   and the SHA-256 of each package on
   [#477](https://github.com/henrikogaard/rista/issues/477) or
   [#329](https://github.com/henrikogaard/rista/issues/329).
3. Wait until the macOS release is public.
4. Choose **Actions → Release → Run workflow** on main. Enter the tag, the ID
   of the staging run, the SHA-256 of each package that passed and a link to
   the issue comment with the results. Leave a platform's SHA-256 empty to
   leave it out.
5. Open the release and check the files and notes.

The workflow publishes the staged files and builds nothing. It refuses a
package from another commit, version, name or digest, from a pull request, or
from a run started on another branch. It uploads each package before its
`SHA256SUMS-linux-x64` or `SHA256SUMS-windows-x64`, downloads every file
again and compares it, and only then names the package in the notes. It
never replaces a file and never touches the macOS files or the update feed.

Anyone who can push to the repository can start the workflow. For a second
approval, add a protected environment in this order:

1. Under **Settings → Environments**, create `native-release`. Add yourself
   as a required reviewer, leave **Prevent self-review** off if you work
   alone, and allow only the `main` branch.
2. Then add `environment: native-release` to the `publish-native` job in
   [`release.yml`](../.github/workflows/release.yml) through a pull request.

GitHub creates a missing environment without any protection when a workflow
names it, so don't change the workflow first.

### When one platform fails

- **Staging.** Linux and Windows build separately, and neither can stop the
  macOS release. The failed platform has no artifact, and the Release run is
  marked as failed. Publish the other platform and leave this one empty. The
  notes then name only the published package.
- **Trying again.** For a runner fault, run **Native candidates** with the
  same tag and publish from that run. A fault in the app or the packaging
  needs a new version. Don't move the tag.
- **Installed checks.** Leave out a platform that fails them, and record why.
- **Publishing.** Start it again with the same values. Files that are already
  public and identical are kept. If a public file differs, the workflow stops
  before the notes change, and you decide what to do with that file.
