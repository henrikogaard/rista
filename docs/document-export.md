# Export a note

Open a Markdown note and choose **Export…** in its **…** menu, or press
**⌘K** and search for **Export note**. The **Export** window opens on PDF, or
on the format you searched for. Switch between **PDF**, **HTML** and **Word**
at the top. Your paper size, margins and appearance stay as you set them.
**Web page** and **Website** in the same row lead to
[one published note](publish-note.md) and the [static site](static-site.md).

The summary counts each link that will become plain text and flags omitted
properties and comments. Open **What is exported** for the rules for that
file type. Click **Choose destination…** and save under a new name with the
suggested extension. Press **Esc** to cancel. The export uses the editor text
from when you opened the window, including unsaved changes. It leaves the
note and existing output files alone.

| Format | What travels with the file |
| --- | --- |
| PDF (macOS) | Fixed A4 or Letter pages with 5–50 mm margins and a light or active palette. |
| HTML | One offline page with embedded images and a light or active palette. Fonts depend on the reader’s device. |
| DOCX | Editable text, heading styles, lists, tables and links on light A4 or Letter pages with 5–50 mm margins. Fonts and page breaks depend on the editor. |

[Writing typography](typography.md) and note styles supply prose, heading
and code fonts and sizes. No fonts are bundled. Tasks use static check marks.
Math and Mermaid use local rendering, with source text when rendering fails.
Queries and other code fences stay as code. Raw HTML is displayed as text.
Lightweight DOCX readers such as TextEdit may skip graphics or substitute bullets.

## What stays private

Rísta omits frontmatter and hidden `%%` comments. Note links keep their
visible labels. Embedded notes, PDFs, missing files and unsupported images
get placeholders. Exports never expand another note or download an image.
Web and email links remain clickable. Check the labels, links and visible
text before sharing a file.

Use relative PNG, JPEG, GIF or WebP paths inside the vault, or inside the
note’s folder for standalone files. Wiki images can also use an unambiguous
attachment name. Absolute paths, hidden paths and links outside that boundary
are excluded. Pictures are flattened to a single PNG frame without original
metadata and scaled to fit. Keep notes under 2 MiB, images under 16 MiB
each and total image data under 64 MiB. Save to a folder that supports hard
links so Rísta can publish the completed file without replacing another one.

# Eksporter et notat

Åpne et Markdown-notat og velg **Eksporter…** i **…**-menyen, eller trykk
**⌘K** og søk etter **Eksporter notat**. Vinduet **Eksporter** åpnes på PDF,
eller på formatet du søkte etter. Bytt mellom **PDF**, **HTML** og **Word**
øverst. Papirstørrelse, marger og utseende blir stående. **Nettside** og
**Nettsted** i samme rad fører til [ett publisert notat](publish-note.md) og
[det statiske nettstedet](static-site.md).

Sammendraget teller hver lenke som blir ren tekst, og viser om egenskaper
eller kommentarer utelates. Åpne **Hva som eksporteres** for å lese om
filtypen. Trykk **Velg plassering…** og lagre med et nytt navn og den
foreslåtte filtypen. **Esc** avbryter. Eksporten bruker teksten da du åpnet
vinduet, også ulagrede endringer. Notatet og eksisterende filer forblir
uendret.

| Format | Innhold |
| --- | --- |
| PDF (macOS) | Faste A4- eller Letter-sider med 5–50 mm marger og lyst eller aktivt tema. |
| HTML | Én nettside med innebygde bilder som kan leses uten nett. Velg lyst eller aktivt tema. |
| DOCX | Redigerbar tekst, overskrifter, lister, tabeller og lenker på lyse A4- eller Letter-sider med 5–50 mm marger. Skrifttyper og sideskift kan variere. |

Skriftnavn og størrelser følger notatet der formatet tillater det. Selve
skrifttypene følger ikke med. Oppgaver får faste avkryssingsmerker.
Matematikk og Mermaid blir bilder eller kildekode hvis gjengivelsen
mislykkes. Spørringer og kodeblokker vises som kode. Enkelte lesere som
Tekstredigering kan utelate bilder eller vise nummererte lister med punkter.

## Hva blir utelatt?

Egenskaper i starten av notatet og skjulte `%%`-kommentarer utelates.
Notatlenker beholder synlig tekst. Innebygde notater, PDF-er og manglende
eller ustøttede bilder får plassholdere. Rísta henter verken andre notater
eller bilder fra nettet. Nett- og e-postlenker virker fortsatt. Kontroller
teksten og lenkene før du deler filen.

Bruk relative stier til PNG, JPEG, GIF eller WebP i hvelvet eller i mappen
til et frittstående notat. Wikibilder kan også bruke et entydig vedleggsnavn.
Absolutte stier, skjulte stier og lenker utenfor området utelates. Bildene
skaleres og lagres som ett PNG-bilde uten opprinnelige metadata. Grensene er
2 MiB per notat, 16 MiB per bilde og 64 MiB bildedata totalt. Velg en mappe
som støtter harde lenker for å unngå overskriving.
