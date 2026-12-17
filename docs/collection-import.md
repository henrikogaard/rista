# Import a note collection

[Norsk](#importer-en-notatsamling)

Choose a folder containing only the material you want to bring across. Rísta reads an existing local export. It never signs in, contacts the original app or unpacks archives.

| App | Export on Mac | What to check |
| --- | --- | --- |
| [Notion](https://www.notion.com/help/export-your-content) | Choose **Export → Markdown & CSV**, include subpages and files, then unzip the result. | Keep the page IDs in filenames. Database CSVs remain local attachments. Views and formulas do not become live databases. Check callouts saved as HTML. |
| [Bear](https://bear.app/faq/export-your-notes/) | Select notes and choose **File → Export Notes… → Markdown**. Keep tags and export attachments as separate files. | Choose the folder of Markdown files, outside any backup or TextBundle. Ambiguous wiki links need review. |
| [Apple Notes](https://support.apple.com/guide/notes/import-export-and-print-notes-not201900c07/4.13/mac/26) | On macOS 26 or later use **File → Export As → Markdown**. Save the notes and their companion files together, recreating subfolders as needed. | Links that require Notes still open in that app. Rísta cannot recover omitted drawings, scans or locked content. |

1. Open the command palette with **⌘K** and choose **Import note collection…**. Select the export and destination folders or type their paths. `~` stands for your home folder. A vault suggests an **Imported notes** subfolder. Only the last folder may be new. Keep both folders separate, outside each other.
2. Choose **Preview** or press Return in a path field. Review the paths relative to the destination, counts, warnings and conflicts. Use **Next** and **Previous** to page through the list. **Back** edits the paths. **Cancel** or Escape leaves the disk untouched.
3. Choose **Import** to create the new files. Identical files are skipped. A different file or a blocked path prevents the whole import. Choose another destination or resolve the conflict in a copy and preview again. If interrupted, preview the same folders to resume. A crash can leave a hidden temporary file. Open the destination as a vault if it is outside the current vault.

## What travels with the notes

- The folder tree follows the files. Empty folders are omitted. The exported Markdown retains its formatting, tables, tags, frontmatter, dates and relative links. New files inherit the export's modification time when available. Original creation dates must be present in the text to travel with the note.
- Simple, unique `[[Title]]` links in prose become relative Markdown links. Aliases and heading fragments are kept. Duplicate titles keep their separate paths. Unresolved links and embeds stay in place. Review reported paths, including missing images and app links. Remote URLs are left alone. The importer never downloads files or runs scripts.
- All supported files in the selected tree are included, even unreferenced attachments. Notes must be UTF-8 `.md` or `.markdown` files. At least one note is required. Images, audio, video, PDF, CSV, text and Office files are copied unchanged. The full extension list is below.
- Hidden entries, symbolic links, unsupported files and notes over 4 MiB are skipped with warnings. Split exports larger than 128 MiB, 10,000 entries or 64 levels. The destination filesystem must allow hard links for atomic file creation. Each completed file stands on its own.

# Importer en notatsamling

Velg en mappe som bare inneholder det du vil ta med. Rísta leser en lokal eksport uten å logge inn, kontakte den opprinnelige appen eller pakke ut arkiver.

| App | Eksport på Mac | Dette bør du sjekke |
| --- | --- | --- |
| Notion | Velg **Export → Markdown & CSV**, ta med undersider og filer og pakk ut arkivet. | Behold side-ID-ene i filnavnene. Databaser blir CSV-vedlegg. Visninger og formler blir ikke aktive databaser. Sjekk tekstbokser i HTML. |
| Bear | Velg notater og deretter **File → Export Notes… → Markdown**. Behold tagger og eksporter vedlegg som separate filer. | Velg mappen med Markdown-filer utenfor sikkerhetskopier og TextBundle-pakker. Sjekk tvetydige wikilenker. |
| Apple Notater | På macOS 26 eller nyere velger du **Arkiv → Eksporter som → Markdown**. Lagre notater og vedlegg sammen og lag undermapper ved behov. | Lenker som krever Notater, åpnes fortsatt der. Rísta kan ikke hente utelatte tegninger, skanninger eller låst innhold. |

1. Trykk **⌘K** og velg **Importer notatsamling…**. Velg eksportmappe og målmappe eller skriv inn stiene. `~` betyr hjemmemappen din. I et hvelv foreslår Rísta undermappen **Importerte notater**. Bare siste mappe kan være ny. Mappene må ligge utenfor hverandre.
2. Velg **Forhåndsvis** eller trykk Retur i et stifelt. Se gjennom stiene i målmappen, antall filer, varsler og konflikter. Bla med **Neste** og **Forrige**. Velg **Tilbake** for å endre stiene. **Avbryt** eller Esc lukker uten å skrive filer.
3. Velg **Importer** for å opprette de nye filene. Identiske filer hoppes over. En fil med annet innhold eller en sperret sti stopper hele importen. Velg en annen målmappe eller løs konflikten i en kopi og forhåndsvis på nytt. Etter avbrudd kan du forhåndsvise de samme mappene igjen og fortsette. Et krasj kan etterlate en skjult midlertidig fil. Åpne målmappen som hvelv hvis den ligger utenfor gjeldende hvelv.

## Dette følger med

- Mappestrukturen følger filene. Tomme mapper utelates. Formatering, tabeller, tagger, metadata, datoer og relative lenker i Markdown beholdes. Nye filer får eksportfilens endringstid når den finnes. Opprinnelig opprettelsesdato må stå i teksten for å bli med.
- Entydige lenker som `[[Tittel]]` i brødtekst blir relative Markdown-lenker. Alias og overskriftsreferanser beholdes. Like titler beholder egne filstier. Uløste lenker og innebygd innhold blir stående. Sjekk varsler om manglende bilder og applenker. Importen laster ikke ned eksterne filer eller kjører skript.
- Alle støttede filer tas med, også vedlegg uten lenker. Minst ett notat i UTF-8 med endelsen `.md` eller `.markdown` kreves. Bilder, lyd, video, PDF, CSV, tekst og Office-filer kopieres uendret.
- Skjulte oppføringer, symbolske lenker, ukjente formater og notater over 4 MiB utelates med varsel. Del opp eksporter over 128 MiB, 10 000 oppføringer eller 64 nivåer. Filsystemet i målmappen må støtte harde lenker slik at bare ferdige filer blir synlige.

## Attachment extensions / Filtyper for vedlegg

`jpg jpeg png gif webp svg heic avif tif tiff pdf csv txt doc docx xls xlsx ppt pptx mov mp4 webm mp3 m4a wav ogg aac`
