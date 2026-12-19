# Local plugin directory

[På norsk](#lokal-utvidelseskatalog) · [Plugin API v2](plugin-api.md) · [Sample catalog](fixtures/plugin-directory.json)

## Compare and install

1. Open a vault. Open **Settings → Extensions** and choose the **Directory**
   tab. **Manage extensions…** under **Run a tool…** opens Extensions too.
   If the tab is missing, turn on **Show developer tools** under **Toolbars
   and status bar**.
2. Choose **Open catalog…** and select a local JSON file. Search in English
   or Norwegian by name, author, purpose, platform, access or release.
   The [sample](fixtures/plugin-directory.json) is a synthetic test catalog.
3. Compare the source, author, release notes, supported operating systems,
   API and permissions. These are the catalog maintainer’s claims. Rísta
   does not authenticate the source. Choose a file you trust.
4. Choose **Review installation…** to see the destination and actual
   commands. **Cancel** or Escape leaves files and permissions alone.
   **Install** copies the reviewed manifest to this vault. The plugin
   appears under **Plugins** on the same page, disabled.
5. Choose **Review…** there, grant only the permissions you want and choose
   **Enable**. Select a command from **⌘K** to run it. **Deny** leaves
   it inactive. **Disable** removes commands and keeps saved options.

Browsing works offline. Rísta reads a snapshot of the selected file,
never fetches packages or follows source links, and remembers no catalog
path. Reopen the file to see changes. The directory handles only declarative
API v2 packages. [V1 tools](extensions.md) keep their own launch workflow.

## Update, recover or remove

- Open a catalog containing a higher version of the same ID. **Review
  update…** shows the old and new versions, the requested permissions and
  which requests were added or removed. These compare the two manifests.
  **Update** clears previous grants. Matching settings survive. Review
  permissions again before enabling.
- Choose **Plugin directory → Previous versions** without a catalog to
  review a saved version of an installed plugin. **Restore** also requires
  fresh approval. A restored release can be updated again.
- **Plugins → Review… → Remove… → Confirm removal** moves the
  manifest into a `removed-*` folder and clears its approvals and options.
  Saved versions stay inactive. Notes, frontmatter and any text you
  previously inserted remain in place.
- Start with `RISTA_SAFE_MODE=1` to skip third-party plugins and the
  directory. Restart normally to browse again.

New files go in `<vault>/.rista/plugins/<id>.json`. Updates keep the
installed filename. Rísta saves the original bytes before replacement
in `.rista/plugins/previous/<id>-<version>.json`. Each folder has a
128-JSON-file limit. Move older backups to a safe location if full.
An unreadable file, a conflicting backup or a changed installation can
block an update. Check the files, reopen the directory and review again.
If the active manifest itself is damaged, preserve it outside the plugins
folder and copy back a known good backup, then review it under **Plugins**.
The directory never replaces a user-wide plugin or a v1 tool.

## Submit and maintain entries

There is no hosted registry. Give the maintainer of a local catalog a
reviewable change to its JSON file, the source revision and the tested
platforms. For a private catalog you can maintain the file yourself.
Use the first two entries in the [sample](fixtures/plugin-directory.json)
as complete releases. Keep the catalog outside plugin discovery folders.

A catalog is a UTF-8 JSON array of up to 128 entries and 2 MiB in total.
Each entry contains exactly the fields below.

| Field | Content |
| --- | --- |
| `author`, `source` | Maintainer name and a source reference that identifies the release. Plain text only. |
| `purpose`, `release` | Two objects with `en` and `nb` text for the purpose and changes. Keep each metadata string nonblank, single-line and at most 512 UTF-8 bytes. |
| `platforms` | One to three platform names drawn from `macos`, `linux`, `windows`. List only systems you tested. |
| `available` | A boolean. Use `false` to withdraw a release or flag a missing package. |
| `plugin` | The full [v2 manifest](plugin-api.md#manifest-reference) for an available release. A withdrawn entry can keep only `id`, `name`, `version`, `api_version` and `permissions`. |

Use a stable ID and a unique numeric `major.minor.patch` per release, with
no leading zeroes or suffixes. Each component fits an unsigned 32-bit
integer. This narrower directory convention lets Rísta compare versions
numerically. Manually installed plugins with other version labels can
still be managed through the API v2 workflow. Keep each manifest within
64 KiB. Declare only permissions required by its commands and settings.

Before sharing a change, check both languages, source provenance, actual
actions, compatibility and permission changes. Test installation, upgrade
and rollback in a disposable vault offline. Record the revision, OS and
limits. Share the reviewed JSON file with the intended recipients. A new
catalog never changes an installation automatically.

## Repeatable native check

Use a fresh [Coast Journal copy and isolated profile](rendered-checks.md).
Keep the sample file outside the vault. Run `cargo test --locked extensions::`
for the parser and local lifecycle tests. Record the SHA, OS, palette,
language, keyboard and accessibility observations alongside the results.

- [ ] Launch offline with a note open. Open the sample. Search
  `havneoppgave` for two releases, then `seabirds`, `tides` and `breeze`
  for unavailable, incompatible and invalid entries. None of the last
  three should offer installation.
- [ ] Cancel the 1.0.0 preview. Verify that no `harbour-prompt.json` was
  created. Install it, confirm **Disabled**, enable the message only and
  run **Listen to the harbour**. Disable and check the palette again.
- [ ] Reopen the catalog. Review 1.1.0, check the added insertion permission
  and the literal heading, then cancel. Verify 1.0.0 is unchanged.
  Update, confirm **Disabled**, grant only message access and check that
  **Insert a harbour heading** is absent.
- [ ] Restart offline without opening the catalog. Restore 1.0.0 from
  **Previous versions**. Insertion should be listed as removed. Verify
  **Disabled**, compare the original manifest bytes, then remove the
  plugin. Compare the sample notes and YAML against the untouched copy.
- [ ] Try safe mode. Repeat in Graphite Night with English and Graphite Day
  with Norwegian. Check Tab, Shift-Tab, Space, Escape, focus returning to
  Settings and accessible names for search, versioned review
  buttons, permission changes and errors. Compare launch and palette
  opening before and after installation. Measure catalog opening separately.

# Lokal utvidelseskatalog

Åpne et hvelv og velg **Innstillinger → Utvidelser → Utvidelseskatalog →
Åpne katalog…**. Hvis raden mangler, slår du på utviklerverktøy under
**Verktøylinjer og statuslinje**.
Velg en lokal JSON-fil du stoler på. [Eksempelkatalogen](fixtures/plugin-directory.json)
inneholder fem fiktive oppføringer. Søk etter `havneoppgave` for å sammenligne
to versjoner. Katalogen fungerer uten nett. Rísta bekrefter ikke hvem som
har laget utvidelsen.

**Se gjennom installasjonen…** viser målfil, handlinger og tilganger.
**Avbryt** eller Escape lar alt være uendret. **Installer** legger filen
i hvelvet. Velg **Se gjennom…** under **Programtillegg** på samme side, merk ønskede
tilganger og velg **Aktiver**. Kjør kommandoer fra **⌘K**.
**Deaktiver** beholder lagrede valg. **Fjern… → Bekreft fjerning** flytter
filen til en undermappe og fjerner tilganger og valg. Notatene beholdes.

Åpne katalogen på nytt for å oppdatere. Sjekk hvilke tilganger som er
lagt til eller fjernet. **Tidligere versjoner** viser lokale sikkerhetskopier
uten at du trenger katalogfilen. Både **Oppdater** og **Gjenopprett** krever
ny godkjenning. Bruk `RISTA_SAFE_MODE=1` for å starte uten tredjepartsutvidelser.

For å bidra sender du en endring i JSON-filen til den som vedlikeholder
den lokale katalogen. Oppgi kilde, testede plattformer, formål og endringer
på begge språk. Følg [katalogformatet](#submit-and-maintain-entries) og
[API v2](plugin-api.md#utvidelser-med-api-v2). Behold ID-en, gi hver utgave
et nytt versjonsnummer og sett `available` til `false` for å trekke den tilbake.
