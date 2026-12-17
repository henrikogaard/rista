# Template workflows

[På norsk](#maler-og-regler)

Open a vault. Put a Markdown file such as `Meeting.md` in the templates folder
(default `templates/`). Try this content.

```markdown
---
status: draft
---
# {{title}}
{{date:DD.MM.YYYY}} · {{time:HH:mm}}
<% tp.file.selection() %>

## Next steps
{{cursor}}
```

1. Select text in a note if you want to bring it along. In the command palette
   (`⌘K`), choose **Preview templates and rules…** or **New note from template…**.
   **Date and tag examples** reveals date formats and template expressions. If you
   add a template while the dialog is open, reopen it to refresh the list.
2. Choose **New note in a folder**, pick the template, enter `Meetings` and
   a sample name. Leave the folder empty for the vault root. For periodic
   notes choose **Daily**, **Weekly**, **Monthly**, **Quarterly** or **Yearly**
   and check the folder and filename pattern. Use Moment tokens without
   `.md`. For 29 December 2025, `YYYY/MM/DD` gives `2025/12/29.md` and
   `GGGG-[W]WW` gives `2026-W01.md`. Brackets keep literal text.
3. Choose **Preview**. Answer any prompts and check the path and Markdown.
   **Back** lets you edit the proposal. **Cancel** or Escape leaves files
   and rules alone. Cancelling a prompt returns to the form.
4. **Create once** writes exactly the preview, including the captured selection.
   It cannot replace an existing file. **Save rule** changes preferences
   for this vault without writing a note. It saves a template reference,
   plus the folder and format for a periodic rule. Sample names, answers
   and selections are never stored in a rule.

## Which template applies?

* An explicit choice wins. Ordinary new notes use only their exact folder's
  rule, including notes created from missing links. To change one, select
  the saved folder in **For** or choose **Template for new notes…**
  on that folder. Save **No template** to clear the rule. A Base that supplies
  its own properties keeps them. Unique notes use their own template.
* Period commands use just that period's rule. **Default** looks for
  `daily.md`, `weekly.md`, `monthly.md`, `quarterly.md` or `yearly.md` in
  the templates folder. **No template** skips this lookup. With no
  template, a period note starts with a title. Opening an existing
  period never reapplies a template.
* Rules run on creation, with no background schedule. Automatic creation
  uses an empty selection. [CLI](cli.md) commands reject interactive inputs.
  Only **Insert template…** reads the clipboard and merges missing
  frontmatter keys into the current note.

## Compatibility and recovery

Use `{{title}}`, `{{date}}`, `{{time}}`, `{{cursor}}`, declarative
`tp.date` helpers, `tp.file.title`, `tp.file.folder()`, `tp.file.path(true)`,
`tp.frontmatter.status`, `tp.system.prompt` or `tp.system.suggester`.
Include Markdown with `<% tp.file.include("[[templates/Footer]]") %>`.
Use an exact vault path when a short name has several matches. Nested
includes and non-interactive scheduling use prompt defaults. Substituted
values are never parsed a second time.

Scripts and unsupported expressions remain text. Rísta never runs them.
Fix an unclosed tag in the source and preview again. Missing or unsafe
files, cycles, more than five nested levels or 64 includes, and templates
or expanded output over 4 MiB stop creation. Correct the reference or
choose a smaller file. If another note took the name, go back and rename
the new one. The destination must support creating a hard link.

# Maler og regler

Åpne et hvelv og legg en Markdown-fil i malmappen (vanligvis `templates/`).
Bruk gjerne [eksempelet ovenfor](#template-workflows).

1. Marker eventuelt tekst i et notat. Velg **Forhåndsvis maler og regler…**
   eller **Nytt notat fra mal** i kommandopaletten (`⌘K`).
   **Eksempler på datoer og felter** viser datoformater og maluttrykk. Hvis du legger til en
   mal mens vinduet er åpent, åpner du det på nytt for å oppdatere listen.
2. Velg **Nytt notat i en mappe**, en mal, målmappen og et eksempelnavn.
   Tom mappe betyr roten av hvelvet. For daglige, ukentlige, månedlige,
   kvartalsvise eller årlige notater velger du et Moment-format uten `.md`.
   For 29. desember 2025 gir `YYYY/MM/DD` filen `2025/12/29.md`, mens
   `GGGG-[W]WW` gir `2026-W01.md`. Tekst i hakeparenteser beholdes.
3. Velg **Forhåndsvis**, svar på eventuelle spørsmål og sjekk stien og
   Markdown-teksten. **Tilbake** lar deg endre valgene. **Avbryt** eller
   Escape lar filer og regler være i fred. Avbryter du et spørsmål, kommer
   du tilbake til skjemaet.
4. **Opprett én gang** skriver nøyaktig det du ser, med markert tekst.
   Hvis navnet er opptatt, velg et annet eller åpne det eksisterende notatet.
   **Lagre regel** endrer innstillingene for dette hvelvet uten å opprette
   et notat. Regelen lagrer malstien og, for periodiske notater, mappe og
   format. Eksempelnavn, svar og markert tekst blir aldri lagret i regelen.

## Hvilken mal brukes?

Et direkte valg har forrang. Nye notater, også fra manglende lenker, bruker
bare regelen for akkurat den mappen. Velg en lagret mappe under
**Gjelder** eller **Mal for nye notater…** på mappen. Lagre **Ingen mal**
for å fjerne regelen. En Base med egne egenskaper beholder dem. Unike
notater har en egen mal.

Periodiske notater bruker bare regelen for perioden. **Standard** ser etter
`daily.md`, `weekly.md`, `monthly.md`, `quarterly.md` eller `yearly.md` i
malmappen. **Ingen mal** hopper over oppslaget. Uten mal får periodiske
notater bare en tittel.
Et eksisterende notat får aldri malen på nytt. Reglene brukes ved oppretting.
Ingenting kjører i bakgrunnen. Automatisk oppretting bruker et tomt utvalg.
[Kommandolinjen](cli.md) avviser maler som krever interaktive svar, markert
tekst eller utklippstavlen.
Bare **Sett inn mal…** leser utklippstavlen og legger til manglende egenskaper
i gjeldende notat.

## Støtte og feilsøking

Bruk `{{title}}`, `{{date}}`, `{{time}}`, `{{cursor}}`, datofunksjoner i
`tp.date`, `tp.file.title`, `tp.file.folder()`, `tp.file.path(true)`,
`tp.frontmatter.status`, `tp.system.prompt` eller `tp.system.suggester`.
Ta med et notat med `<% tp.file.include("[[templates/Footer]]") %>`.
Oppgi hele stien i hvelvet hvis flere filer har samme navn. Inkluderte
notater og planlegging uten dialog bruker standardsvar. Verdier tolkes
aldri på nytt.

Skript og ukjente uttrykk beholdes som tekst. Rísta kjører dem aldri.
Rett ufullstendige uttrykk og prøv igjen. Manglende eller utrygge filer,
sirkler, mer enn fem nivåer eller 64 inkluderinger, og maler eller
resultater over 4 MiB stopper opprettingen. Rett stien eller velg en mindre
fil. Målmappen må støtte harde lenker.
