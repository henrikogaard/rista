# Native plugins · API v2

[På norsk](#utvidelser-med-api-v2)

A plugin is a local UTF-8 JSON file. Rísta offers its approved commands in
the command palette. Opening a vault, reloading or enabling a plugin performs
no action on a note. V2 has no scripts, startup hooks, executables, network
requests, clipboard access or API for reading notes.

For offline distribution, see the [local plugin directory](plugin-directory.md).
It requires numeric `major.minor.patch` release labels for comparing updates.

## Try a command

Save this as `.rista/plugins/prompt.json` inside a test vault. Create the
directories if necessary. To share a plugin across vaults, put the file in
the folder opened by **Settings → Extensions → Extensions folder → Open
folder** instead. Each vault
needs its own approval.

```json
{
  "api_version": 2,
  "id": "prompt",
  "version": "1.0.0",
  "name": { "en": "Writing", "nb": "Skriving" },
  "permissions": ["message"],
  "commands": [{
    "id": "listen",
    "name": { "en": "Listen", "nb": "Lytt" },
    "action": { "message": { "en": "What can you hear?", "nb": "Hva hører du?" } }
  }]
}
```

1. Open the vault. Open **Settings → Extensions** and choose **Review…**
   beside the plugin. **Manage extensions…** under **Run a tool…** opens the same page.
   If the plugin rows are missing, turn on **Show developer tools** under
   **Toolbars and status bar**.
2. Choose **Deny** to leave the command unavailable. Reopen the review,
   check **Show a status message**, then choose **Enable**.
3. Press **⌘K**, type `Listen` and press Return. Look for the question in
   the status bar. The [Writing kit](fixtures/writing-kit.json) adds an
   editor action, a panel and a setting. Copy it to the same folder to try
   the complete API offline.

## Manifest reference

Use the exact fields below. Unknown fields, versions, duplicate IDs and
unresolved references produce errors under **Run a tool…**. Each file is limited to
64 KiB. Discovery considers up to 128 direct `*.json` files per folder,
skips symlinks and checks user files before vault files. IDs are shared
between v1 and v2. Within a plugin each list has its own ID namespace.

- `api_version` is the integer `2`. `version` is the author's release label
  (1–64 ASCII letters, digits, dots, plus signs or hyphens). Rísta compares
  the complete parsed manifest, without ordering release labels.
- `id` matches `[a-z0-9][a-z0-9._-]{0,127}`. Each `name` is a single-line
  object with nonblank `en` and `nb` strings of at most 256 UTF-8 bytes each.
- `permissions` lists each required capability exactly once. The user can
  grant a subset. Each of the 1–64 `commands` has `id`, `name`, one
  `action` as below and optionally `when`, a setting ID. A command needs
  its capability and a true condition, if supplied.
- Optional `settings` holds up to 16 objects with `id`, `name` and boolean
  `default`. Optional `views` holds up to 16 objects with `id`, `name`,
  localized plain-text `body` and an optional list of distinct `settings`
  IDs. Reference every view from at least one panel command.

| Capability | Action or declaration | Effect |
| --- | --- | --- |
| `message` | `{"message":{"en":"…","nb":"…"}}` | Show a single-line status message, up to 256 bytes per language. |
| `insert` | `{"insert":{"en":"…","nb":"…"}}` | Insert literal text at the caret or after a selection. Requires an editable, saved Markdown note in this vault, outside Preview and without a conflict. Normal undo and autosave apply. |
| `panel` | `{"panel":"revision"}` | Open the named custom view in a native dialog. The body and each insertion allow up to 4096 bytes per language, including tabs and newlines. |
| `settings` | A nonempty `settings` list | Show checkboxes in the review and in views that reference them. **Save** persists changes. Without permission the host uses defaults. |

Give commands distinct verb labels in both languages. Use short paragraphs
and descriptive checkbox labels. Keep meaning independent of color and
position. The host supplies the theme, focus rings, heading, labeled close
button and controls. Test Tab, Space, Return and Escape in both appearances
and check the names and states with VoiceOver. Panel text stays plain.
Inserted Markdown behaves like typed Markdown, including links and embeds.

## Updates, recovery and compatibility

- Review the file path, actions and permissions before enabling. Use
  **Review… → Disable** to clear permissions while keeping settings. The
  next palette excludes the commands. A stale command is checked again
  before dispatch. Close a panel with Escape to discard unsaved choices.
- Replace a local manifest and choose **Reload**. Changes, even without a
  version bump, need new approval. Matching setting IDs survive an update
  with the same plugin ID and path. Invalid files stay inactive. Fix the
  reported file and reload. The previous approval still matches an exact
  restoration until you save new choices or remove the plugin.
- **Remove… → Confirm removal** clears all approvals and settings for that
  file and moves it into a `removed-*` subfolder. This affects every vault
  using a shared manifest. Move it back and review to restore it. Notes and
  text already inserted stay in place.
- Approvals, manifest snapshots and options live in `plugin-access.json`
  in the local app configuration folder. An unreadable file disables v2.
  Quit Rísta and start its executable with `RISTA_SAFE_MODE=1` to skip all
  third-party manifests. Built-in tools remain available. Restart normally
  to resume discovery.
- [API v1](extensions.md) retains its separate, explicit launch confirmation
  for external tools and agents. Leave those manifests on v1. To migrate a
  data-only action, create a v2 file with a distinct ID, replace launcher
  fields with an action and declare its permissions. There is no automatic
  conversion or permission transfer. Run `cargo test --locked extensions::`
  for the example, compatibility, lifecycle and validation tests.

# Utvidelser med API v2

Bruk [utvidelseskatalogen](plugin-directory.md#lokal-utvidelseskatalog)
for å dele utgivelser og sammenligne versjoner uten nett.

Lagre [eksempelet](#try-a-command) som `.rista/plugins/prompt.json` i et
testhvelv. Opprett mappene ved behov. Legg filen i mappen fra
**Innstillinger → Utvidelser → Utvidelsesmappe → Åpne mappe** hvis den skal
være tilgjengelig i flere hvelv.
Hvert hvelv krever egen godkjenning.

1. Åpne **Innstillinger → Utvidelser** og velg **Se gjennom…** ved
   programtillegget. **Administrer utvidelser…** i Verktøy åpner samme side.
   Slå på utviklerverktøy under **Verktøylinjer og statuslinje** hvis
   radene mangler.
2. Velg **Avslå** og sjekk at kommandoen mangler i paletten. Åpne
   gjennomgangen igjen, merk **Vis en statusmelding** og velg **Aktiver**.
3. Trykk **⌘K**, skriv `Lytt` og trykk Retur. Spørsmålet vises på
   statuslinjen. Kopier [Skriveverktøy](fixtures/writing-kit.json) til samme
   mappe for å prøve alle funksjonene uten nett.

## Format og tilganger

Bruk UTF-8 og nøyaktig feltene i [referansen](#manifest-reference).
`api_version` er heltallet `2`. Angi egen `version`, unik `id` og korte
navn på både engelsk (`en`) og bokmål (`nb`). Grensen er 64 KiB per fil
og 128 JSON-filer direkte i hver mappe. Brukermappen har forrang.
Symbolske lenker hoppes over.

Oppgi hver nødvendig tilgang én gang i `permissions`. Brukeren kan velge
hvilke tilganger som skal gis. Hver av de 1–64 kommandoene har `id`,
`name` og én `action`. Valgfri `when` viser kommandoen bare når den
angitte innstillingen er på.

| Tilgang | Virkning |
| --- | --- |
| `message` | Viser en statusmelding på én linje, inntil 256 byte per språk. |
| `insert` | Setter inn tekst ved markøren eller etter markeringen i et lagret Markdown-notat i hvelvet. Forhåndsvisning, skrivebeskyttelse og filkonflikt stopper handlingen. Angre og automatisk lagring fungerer som ved skriving. |
| `panel` | Åpner en visning fra `views` i en dialog med navn, ren tekst i `body` og eventuelt en liste med innstillings-ID-er i `settings`. Bruk inntil 4096 byte per språk i brødtekst og innsettinger. |
| `settings` | Lagrer avkrysningsvalg når du velger **Lagre**. Uten tilgang brukes standardverdien `default` (sann eller usann). |

Du kan angi inntil 16 visninger og 16 innstillinger med egne ID-er og
navn. Hver visning må ha en panelkommando. Bruk tydelige verb, korte
avsnitt og beskrivende navn på avkrysningsboksene. Rísta velger farger,
fokusmarkering og kontroller. Test Tab, mellomrom, Retur, Escape og
VoiceOver i lyst og mørkt tema. Innsatt Markdown kan inneholde vanlige
lenker og innebygd innhold. V2 kan ikke lese notater, bruke utklippstavlen,
kjøre programmer eller sende nettforespørsler.

## Oppdatering og gjenoppretting

**Deaktiver** fjerner tilganger og kommandoer, men beholder innstillingene.
Bytt JSON-filen og velg **Last på nytt**. Endringer må godkjennes på nytt
selv med samme versjon. Samme filsti og ID beholder samsvarende innstillinger.
Feil vises i Verktøy. Rett filen og last på nytt. Gjenoppretter du nøyaktig
samme manifest før du lagrer nye valg, gjelder den gamle godkjenningen igjen.

**Fjern… → Bekreft fjerning** flytter filen til en undermappe med navnet
`removed-*` og fjerner valg og tilganger for filen i alle hvelv. Flytt
filen tilbake for å aktivere på nytt. Notater endres ikke. Godkjenninger,
manifestkopier og valg ligger i `plugin-access.json` i den lokale
konfigurasjonsmappen. Avslutt Rísta og start programfilen med
`RISTA_SAFE_MODE=1` for å hoppe over alle tredjepartsutvidelser.

Behold [API v1](extensions.md) for verktøy og agenter som krever egen
bekreftelse før oppstart. Lag en ny v2-fil med annen ID for handlinger som
kan beskrives med data. Erstatt program og argumenter med `action` og
angi tilgangene. Godkjenninger overføres ikke.
