# Native desktop candidates

The download for Apple Silicon Macs is the packaged baseline. Linux and
Windows builds here are **experimental, unsigned local candidates**. Use a
disposable desktop account, a local filesystem with hard links, and a copy
of your vault. No Linux or Windows release, signing or automatic update
channel is implied.

| Configuration | Evidence | Still to verify |
| --- | --- | --- |
| Apple Silicon macOS | The bundle declares macOS 13 as its minimum. [Earlier rendered checks](rendered-checks.md#screenshot-record) used macOS 27.0 and development revision `c9c762a`. | Other OS versions and regression checks for this change |
| Ubuntu 24.04.5 x86_64, GNOME X11, Mesa lavapipe | [Earlier Linux report at `20c3b02`](https://github.com/henrikogaard/rista/issues/329#issuecomment-6203148076) covers launch, desktop entry, Ctrl shortcuts, notes, boards and preview. | Current .deb install and desktop checks, especially Norwegian input |
| Debian 12 x86_64 and ARM64 | The same report records builds, clippy and 356 tests. | Current package and interactive checks on each architecture |
| Windows x64 MSVC | [Windows Server 2025](#windows-recheck) passed the build, CLI smoke test and 705 automated tests. | Installer, file and URL handlers, keyboard, rendering and recovery on Windows 11 |

Wayland, high DPI, Windows on ARM, network shares and other distributions
remain unqualified. A headless CI result alone cannot verify a desktop.
Track host-specific evidence on [#329](https://github.com/henrikogaard/rista/issues/329).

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

## Build on the target machine

Use a clean checkout of the intended commit, Git, native stable Rust with
rustfmt and clippy, CMake and Python 3.9 or newer. Keep Rísta closed during
installation and the headless check. Use a new profile without folder
templates. Keep the checkout on the same commit through the installed check.

### Debian or Ubuntu

Use the native GNU Rust toolchain on amd64 or arm64. Example prerequisites
for Ubuntu 24.04 with the Mesa Vulkan driver follow. Use the appropriate
driver for your GPU.

```sh
sudo apt install build-essential git python3 cmake clang libclang-dev pkg-config \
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

Use the default per-user location or adapt `$exe`. The installer adds a
Start menu shortcut and Markdown **Open with** entries. It offers optional
`rista:` registration if no handler is already registered. It leaves PATH
and the default Markdown editor alone. Close Rísta before opening another
file or URL from Explorer. While it is open, use Ctrl+O or Ctrl+Shift+O.
Windows writers and the app share a profile lock and cannot forward writes.
[Read-only commands](cli.md) still see saved bytes.

### Updating or removing a candidate

Back up the vault and quit Rísta. Build the desired commit on the same OS,
check the new digest and reinstall the .deb or run the new per-user installer
in the same location. Recheck the installed binary even if the version string
hasn't changed. To uninstall, use `sudo apt remove rista` or Windows
**Installed apps**. The vault, history and settings are separate user data.

## Check the installed app

The smoke command checks the installed binary's digest, version, machine and
checkout against the candidate. It copies [Coast Journal](rendered-checks.md)
to a temporary folder, tests creation, duplicate rejection, exact UTF-8 and
CRLF appends, history, search, links and backlinks, then writes `smoke.json`.
It prints the folder, a launch command and two test URLs. For a build-only
check, pass a binary directly without `--candidate`. That skips the installed
identity comparison.

1. Launch from the app menu and check the icon, title, resize and close.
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
5. Quit before each URL test. With the intended handler selected, pass the
   printed open URL to `xdg-open` or `Start-Process` as one single-quoted
   argument. Verify the note. Repeat with the append URL, cancel at the
   confirmation prompt and compare the note bytes before and after. Opening
   the executable directly bypasses OS registration.

Neither platform offers native spellcheck, in-app PDF viewing, PDF export,
Quick Look, the macOS Share extension or Sparkle updates. Use a system PDF
viewer. The earlier X11 check reported a garbled legacy `WM_NAME` and dropped
synthetic Norwegian characters with a US layout. Check real input separately.

Record the commit, OS build, architecture, display server, graphics driver,
keyboard layout, toolchain, package and installed SHA-256 values. Keep
`candidate.json`, `smoke.json`, command results and screenshots of the
disposable fixture. Mark every skipped or failed check explicitly.
