# Vault settings import

The importer reads compatible preferences from the selected vault's `.obsidian` directory and lists them for review before applying them. It never writes to source configuration, notes, or templates, and does not run plugins, scripts, or network requests.

On first opening a vault with an `.obsidian` folder, a message above the status bar says how many settings Rísta can use and offers **Review**. It is shown once for that canonical path and waits until you choose **Review** or close it. Nothing is imported by the message. Run **Import vault settings…** from the command palette whenever you want to return.

## Check compatibility

Run **Check vault compatibility** or **Import vault settings…** in the command palette. Both open **Compatibility** on the [Maintenance page](folder-pages.md#maintenance), where the result stays beside your notes. The check runs in the background against the files on disk. Save pending edits before checking them. **Check again** rereads the notes, the preferences and the list of enabled plugins. Choices you have already made are kept for the settings that are still there.

The three totals count findings. One note can contribute to several groups. **Unsupported** and **Needs review** list up to five examples each, with relative paths.

- **Unsupported** includes CSS snippets, scripted templates, unknown template expressions, unsupported queries and recognizable plugin blocks. Recreate styles with [JSON snippets](style-snippets.md) or replace a script with a [declarative template](template-workflows.md). A plugin ID in the enabled list alone does not count as usage.
- **Needs review** includes missing and ambiguous local targets, note classes, unsupported Canvas cards or geometry, Base problems and files skipped. A Base with both a table and an unsupported map contributes to two groups. Use a vault-relative path to disambiguate two notes with the same name.
- **Supported** covers resolved links and embeds, recognized template syntax, native queries, compatible Base views and Canvas documents. The check inspects syntax without executing queries, expanding templates or validating every heading, property value or plugin behavior. Supported [Dataview queries](structured-reports.md) count as queries. Unsupported syntax and DataviewJS are flagged. No JavaScript runs.

The inventory skips hidden folders except for Obsidian snippets. It reports symbolic links, inaccessible documents, invalid UTF-8 and documents over 4 MiB as skipped. It reads saved Markdown, Base and Canvas files and indexes attachment names without opening attachment contents. Local link checks include Markdown destinations, wikilinks and aliases. Ordinary fenced code examples are ignored.

## Choose what to import

**Settings from this vault** is on the same page: above the findings while it has something to bring in, and as one line below them when it has not. Clear any checkbox to keep the current value. Each compatible shortcut, folder rule and setting has its own row. Bookmarks are one group. If multiple rules target the same folder, only the final effective mapping appears. **Import** shows how many rows are selected. It is disabled when no rows are selected. Review the result for applied changes, skipped entries and warnings. The list then shows what is still left to bring in. Source plugins and markup stay in place.

## Scope

The section says what an import changes. Import saves preferences and shortcuts as local overrides for that canonical folder. Windows on other vaults keep their own settings. When bookmarks are present the section also explains the shared effect. Bookmarks join the app-wide list as absolute paths inside the selected vault. Repeating an import does not duplicate them.

## Inheritance and reset

Open **Settings → General → Vault preferences → Review…** to see the current vault's effective values and their sources. **Graph shows** names only the switches the vault has chosen. The others follow the app. **Use app value** on a vault row restores inheritance. Returning a control to its current app value also restores inheritance. A confirmed import keeps its explicit changes even if they match an app default. Under **App defaults**, **Restore default** restores the built-in value for every vault that inherits that setting. Choose **App defaults** at the top of Settings to edit shared values while the vault stays open. Existing settings and `keymap.json` continue to supply those defaults after an upgrade.

With **This vault** selected, changes to appearance, snippets, editor layout, focus and typewriter modes, graph display, file and folder rules, templates, periodic notes and shortcuts apply to that vault. The **Keyboard shortcuts** section shows the source of each binding. Reset there inherits the app shortcut, while Unbind explicitly disables it. Keyboard dispatch and native menu shortcuts follow the active window. Language, terminal configuration and spelling preferences remain app-wide. Tabs, pane modes, sidebar geometry and open panels still belong to each window session.

Overrides live in the local `settings.json` under `vault_preferences`, keyed by the resolved folder path. Opening a symlink to a vault uses the same preferences. Moving the folder to another path starts with app defaults. Nothing is added to shared notes unless you explicitly [save note style classes](style-snippets.md).

The importer reads these files when present:

- `.obsidian/daily-notes.json`
- `.obsidian/templates.json`
- `.obsidian/plugins/templater-obsidian/data.json`
- `.obsidian/plugins/periodic-notes/data.json`
- `.obsidian/app.json`
- `.obsidian/bookmarks.json`
- `.obsidian/hotkeys.json`
- `.obsidian/community-plugins.json`

Importable values include daily and periodic note folders/formats, selected period templates, the templates folder, folder templates, attachment folder, link format, literal and regular-expression ignore filters, compatible bookmarks, and supported shortcuts. Unsupported enabled plugin IDs are reported, not installed.

## How settings reach a window

The window manager keeps app defaults and local overrides separate. Each workspace resolves its settings for the canonical vault before indexing or opening notes. A GPUI root plugin installs the cached window theme before rendering. A Settings window belongs to one workspace. It draws with that workspace's theme and changes only what its workspace resolves. The CLI uses the same resolved daily-note and template paths. [Scoped preferences](../src/scoped_preferences.rs) lists the settings that can be overridden.

## Safety and limits

Source files are read-only. Each JSON file is limited to 1 MiB, total input to 4 MiB, and parsed collections and paths are bounded. Symlinked or escaping configuration paths are rejected. Missing optional settings are left unchanged; malformed, unsafe, or unsupported values are reported and do not replace existing values.

Template references must resolve to Markdown files within the selected vault. An enabled, valid template folder takes precedence over the ordinary templates folder. Current folder rules are imported only when the trigger mode is `folder`; `none` and regex-trigger rules are not imported. When the current mode is absent, the legacy enable boolean controls import. Script and executable template features are not evaluated. Expanded template output is limited to 4 MiB, including recursive note includes. Unsupported shortcut commands and alternatives are reported rather than executed or silently substituted.

Attachment folders are vault-relative by default. `.` selects the vault root; `./` and `./subfolder` are relative to the active note's folder and must remain inside the vault. Ignore filters support vault-relative files/folders and bounded regular expressions; expressions use Rust's regex syntax. If any filter is malformed or unsupported, the entire imported filter list is preserved unchanged and a warning is shown. An empty valid list clears the imported filters.

Link format supports shortest, relative, and vault-relative targets for generated wikilinks. Changing the format does not rewrite existing explicit links. Relative links resolve from their originating note and are included in backlink analysis; copied links use vault-relative targets because their destination is unknown. Ordinary names continue to use the vault index.

## Moving linked files

Dragging in the explorer, renaming in the file tree with F2, using **Move…**, editing a note title, and moving a note out of Inbox all check links before moving a vault entry. Rísta updates the affected Markdown paths, wikilinks, embeds and Canvas references, including links inside a moved folder. A short name stays short when it still resolves to the same file. For an ambiguous name, qualify the link with its folder and try again. Save or resolve conflicting edits in affected tabs first.

Use **Undo last move** in the explorer for a drag or rename, or **Undo** in Inbox for a capture. Undo restores the original file locations and reference text together. It stops if a rewritten file changed or the old location is occupied. The move history belongs to the current vault session.

## Applying settings

The importer checks the vault, target paths, imported fields and shortcuts again before applying your choices. A shortcut conflict or a list that has gone stale stops the import. Preferences, vault shortcuts, bookmarks and first-offer state are saved together before changes appear in the windows. The app keymap file stays untouched.
