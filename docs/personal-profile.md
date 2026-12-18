# Transfer preferences · Overfør innstillinger

## English

1. Press ⌘K on macOS and choose **Transfer preferences…**, or open **Settings → General → Transfer preferences → Export or import…**. With **Export** chosen, check only the values you want. The list is one page, grouped under App, This vault, the two kinds of shortcuts, Palettes and Style snippets, with the current value at the end of each row. **All** and **None** cover the whole list. Select both a custom palette or snippet file and the setting that uses it. **Save as…** creates a new, readable JSON file.
2. Move the file yourself. Open the destination vault and choose **Import file…**. Check the vault shown. App choices affect every vault that inherits them. Only explicit vault overrides travel, and only to the open vault. Without a vault, those rows are skipped.
3. Review additions, unchanged values and conflicts. Check a conflict to replace a choice. Existing palettes and snippets are never overwritten. A different file with the same name stays local. Clear a setting or include its missing file to resolve a dependency. **Apply** saves the selection. Choose **Export**, leave the page or press Escape to cancel before applying. Repeating the same import adds nothing.
4. **Restore last import…** previews the previous choices, including inherited values. Choose **Restore** to undo the last import and remove its newly installed files. Use the same vault for vault changes. Restoration survives restart until the next successful import and stops if a transferred value or file has since changed.

Use Tab and Shift-Tab to move, Space to check a row, and Return to activate a focused button. Missing source fonts keep the local family. Typography and snippets use the normal [font fallbacks](typography.md). Unsupported controls and platform-specific shortcuts stay local. Shortcut collisions across the selected bindings and existing keymaps block Apply until resolved.

The file contains no notes, paths, history, credentials, tool configuration, permission grants, tabs, window geometry or workspace presets. Review personal palette, snippet and font names before sharing. The separate local undo record in the app configuration folder can contain the target vault path. Never send it as a profile.

## Norsk bokmål

1. Trykk ⌘K på Mac og velg **Overfør innstillinger…**, eller åpne **Innstillinger → Generelt → Overfør innstillinger → Eksporter eller importer…**. Merk ønskede valg mens **Eksporter** er valgt. Listen er én side, gruppert under App, Dette hvelvet, de to typene snarveier, Paletter og Stilutdrag, med gjeldende verdi til slutt på hver rad. **Alle** og **Ingen** gjelder hele listen. Ta med både egen palett eller eget stilutdrag og innstillingen som bruker filen. **Lagre som…** oppretter en ny, lesbar JSON-fil.
2. Flytt filen selv. Åpne målhvelvet og velg **Importer fil…**. Kontroller navnet på hvelvet. Appvalg gjelder alle hvelv som arver dem. Bare egne valg for hvelvet overføres til det åpne hvelvet. Uten åpent hvelv hoppes de over.
3. Se gjennom tillegg, uendrede valg og konflikter. Merk en konflikt for å erstatte et valg. Eksisterende paletter og stilutdrag beholdes ved navnekonflikt. Fjern merket for en innstilling eller velg den manglende filen. **Bruk** lagrer valgene. Velg **Eksporter**, forlat siden eller trykk Escape for å avbryte før lagring. Samme import gir ingen duplikater.
4. Velg **Gjenopprett siste import…** og se gjennom tidligere valg. **Gjenopprett** tilbakestiller dem og fjerner nye filer fra importen. Bruk samme hvelv ved hvelvsendringer. Valget er tilgjengelig etter omstart frem til neste vellykkede import. Gjenoppretting stopper hvis overførte verdier eller filer er endret.

Bruk Tab og Skift-Tab for å flytte fokus, mellomrom for å merke og Retur for å aktivere en knapp. Manglende skrifter erstattes lokalt. Valg og snarveier som ikke støttes, hoppes over. Løs snarveikonflikter før lagring.

Notater, stier, historikk, påloggingsdata, verktøyoppsett, tillatelser, faner, vindusplassering og forhåndsvalg for arbeidsområdet blir på enheten. Les gjennom navn på paletter, stilutdrag og skrifter før deling. Den lokale angrefilen kan inneholde stien til målhvelvet. Hold den på enheten.

## Portable v1 data · Flyttbare data

The [synthetic example](fixtures/personal-profile.json) is a UTF-8 JSON object with
`format` = `rista-preferences`, integer `version` = 1 and a source OS in `platform`.
Use a regular file up to 2 MiB with at most 512 items. Reject unknown formats and versions.
All sections are optional. Keep absent or unsupported choices local.

| Phone subset · Telefon | Values · Verdier |
| --- | --- |
| `app.appearance`, `vault.appearance` | `light`, `dark`, `system` |
| `app.editor_font_size`, `vault.editor_font_size` | Integer 10–28 in logical units · Heltall 10–28 i logiske enheter |

A phone can preview just these keys and export them with platform `ios` or `android`.
Apply vault choices only to a user-selected vault, overriding app defaults.
For the example, expect light appearance at 18 outside the selected vault and dark at 20 inside.
Omit desktop-only `show_line_numbers` on return. Reimporting that file on desktop must leave line numbers unchanged.

På telefon kan du bruke bare feltene i tabellen. Hvelvvalg gjelder kun valgt hvelv og går foran appvalg.
Eksemplet gir lyst utseende og størrelse 18 ellers, mørkt utseende og 20 i valgt hvelv.
Utelat `show_line_numbers` ved retur til datamaskinen. Linjenumre skal være uendret.

Desktop also accepts allowlisted writing, appearance, graph, link and file-list preferences.
`themes` maps palette names to variants with known colours, syntax colours and radii.
`snippets` maps names to [validated styles](style-snippets.md).
`shortcuts` and `vault_shortcuts` map supported command IDs to one modified key or an explicit `null` to unbind.
Between desktop platforms, use the portable `secondary` modifier. No key is silently remapped.
