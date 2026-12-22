# Rísta on Android

The native Android app opens UTF-8 Markdown through the system document picker. It needs no account, network permission or broad storage grant. A provider may need its own network connection. For offline use, keep a local copy of the whole vault, including attachments.

## Write and navigate

1. Choose **Open → Choose vault** and grant access to a folder, or **Open Markdown file** for a standalone `.md` or `.markdown` document. Android keeps the grant. Use **Refresh vault** after external changes. Reopen the same location to restore a revoked grant.
2. Search file names and note contents with **Search**. Clear the query and search again to leave the results or Inbox. Choose a path to edit. On windows at least 720 dp wide the list stays beside the editor.
3. **Tools → Find** searches the whole note from the selection and wraps. **Tasks** toggles a checkbox or inserts a task. **Links and attachments** follows wikilinks, local inline and reference links, and embeds. A local viewer opens linked media. Ambiguous or missing targets stay unresolved. Back returns through the open notes and to the list.
4. **Attach file** stages a PNG, JPEG, GIF, WebP or PDF up to 8 MiB. Save copies it into `attachments/` with a content-derived name and a relative link. Open the containing vault for links and attachments. The editor accepts notes up to 2 MiB. It works directly on Markdown source, including YAML, unsupported blocks and existing line endings.
5. **Capture** creates a timestamped draft in `Inbox/`. **Today** opens or starts `YYYY-MM-DD.md` at the root. Long-press the launcher icon for Capture, Inbox and Daily note, or add the Quick capture widget. Share text, a URL, one supported image or a PDF to Rísta. Identical incoming shares for a vault within 90 seconds reopen the same item. **Tools → Share text** opens the system chooser.
6. With a keyboard use Ctrl+N for capture, Ctrl+O to open, Ctrl+S to save, Ctrl+F for Find and Ctrl+Shift+F for vault search. **More** adjusts app appearance and editor size. Controls and text use system font scaling.

## Drafts and recovery

Wait for **Draft on device** before closing the app. Edits go to the private journal. Only **Save** writes to the provider. Capture works before choosing a folder. Save then asks where to keep it. **Open → Local drafts** also works when a provider is offline. Reconnect and retry Save. **Tools → Save a copy** lets you select another folder. Existing linked files must travel with the vault.

Rísta checks the original contents before replacing a note and reads the file back afterward. An interrupted save remembers the allocated URI. A retry that finds the intended bytes succeeds without writing again. If the file changed, keep the draft or save a separate copy. **Reload from file** archives the editor text before loading the provider version. **History** restores one of the last 12 local snapshots as a draft. Review and save it explicitly.

Providers do not offer an atomic comparison and replacement. A concurrent writer can still race the final write. A failed write may leave a partial file or an unreferenced attachment. Compare the file and History before retrying. Journal data, including local copies, history and staged media, stays in app storage. Clearing app data or uninstalling loses that recovery data. Android backup and transfer to a new phone leave it out too, so save your drafts before you change phones.

## Portable preferences

Use **More → Import preferences** with a `rista-preferences` JSON file, version 1. Choose app defaults alone or explicitly include the named open vault. Review changes and skipped fields before applying. Vault overrides win for that folder. **Use app defaults for this vault** removes the overrides. Export includes only platform `android`, format and version, app defaults and any overrides for the current vault. Supported values are `appearance` (system, light or dark) and integer `editor_font_size` (10–28). Paths, identifiers, themes, fonts, snippets and shortcuts are excluded.

## Build and verify

From this directory use JDK 17 or later, Android SDK 36 and Build Tools 35.0.0. Point `ANDROID_HOME` at the SDK. The wrapper downloads Gradle 8.14.3 and checks its SHA-256. The project uses [Android Gradle Plugin 8.13.2](https://developer.android.com/build/releases/agp-8-13-0-release-notes). Use a disposable test profile for connected tests, which create drafts. Never run them on a device with a build from Google Play.

```sh
./gradlew testDebugUnitTest assembleDebug assembleDebugAndroidTest
./gradlew testReleaseUnitTest lintRelease bundleRelease
ANDROID_SERIAL="$TEST_DEVICE_SERIAL" ./gradlew connectedDebugAndroidTest
```

The version name comes from `../Cargo.toml`. `-PristaVersionCode=N` sets the build number, which is otherwise 1. `bundleRelease` makes an unsigned bundle unless `RISTA_ANDROID_SIGNING_PROPERTIES` names a properties file outside the checkout. To send a build to testers, follow [Android betas on Google Play](../docs/play-testing.md).

For only the provider-independent tests, set `JUNIT` and `HAMCREST` to JUnit 4.13.2 and Hamcrest Core 1.3 jars. Run in Bash or Zsh.

```sh
classes=$(mktemp -d)
javac --release 17 -encoding UTF-8 -d "$classes" -cp "$JUNIT:$HAMCREST" \
  src/main/java/no/ogard/rista/{Note,Markdown}.java src/test/java/no/ogard/rista/*Test.java
java -cp "$classes:$JUNIT:$HAMCREST" org.junit.runner.JUnitCore \
  no.ogard.rista.NoteTest no.ogard.rista.MarkdownTest
```

Record the commit, SDK, model, API, provider and results separately for an emulator and a physical device. Use a disposable copy of [Coast Journal](../docs/fixtures/Coast%20Journal) for each provider.

- [ ] Check light and dark, phone and tablet, rotation, Back gestures, large type, keyboard focus and TalkBack reading order. Verify the focused line stays above the keyboard.
- [ ] Search for a unique note and check for **1 note**. With both `Logbook/Herføl.md` and `Places/Herføl.markdown` present, open `Logbook/Start.md`. Confirm `[[Herføl]]` stays unresolved, `[[./Herføl.md]]` opens the sibling and `[[Places/Herføl]]` opens the other note.
- [ ] Search for `halyards`, open **The last ferry**, follow **Skjærhalden**, return, toggle one task and attach a photo. Reopen on desktop. Compare YAML and untouched bytes, Unicode paths and image checksums. Edit on desktop and reload on Android.
- [ ] In airplane mode start a widget capture, background it after the draft confirmation, stop the test process and reopen. Save once. Repeat with two identical shares and with a provider that interrupts a write.
- [ ] Change a file externally without changing its length. Confirm the draft survives and Save refuses to replace the file. Save a copy and restore History. Repeat after deleting a test file externally and revoking provider access.
- [ ] Compare cold open, repeated search and typing latency for the fixture and a larger copy on the same device. Record counts, timings and skipped files.

### Earlier verification and limits

On 13 December 2026, revision `2a542d9` built the debug and test APKs with JDK 21, Gradle 8.14.3 and SDK 36. Eight JVM tests passed. An Android 15 arm64 emulator (API 35) passed three instrumentation tests covering preferences, draft recovery and share delivery. Separate checks covered Find, keyboard input, process recreation and light and dark layouts at phone and tablet widths.

At `bb22b42`, all 11 JVM tests and three instrumentation tests passed. The emulator displayed **1 note** in light and dark appearances. Two ambiguous wikilinks stayed unresolved and four explicit targets opened the intended files. All five fixture files remained byte-identical. When checking long vault names, confirm that the header stays on one line and accessibility services receive the full name.

Physical device testing, TalkBack, real document provider failures and a full desktop round trip remain open.
