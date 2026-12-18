# Publish one note locally

Open a saved Markdown note. Press **⌘K** and choose **Publish note locally…**,
or choose **Export…** in the note's **…** menu and then **Web page**.
Rísta takes a snapshot of this editor, including unsaved changes. You can keep
writing without publishing or creating an account.

1. Review the page title, size, embedded PNGs, outgoing links and omissions.
   The count includes every omitted link. The list shows each affected
   destination once and explains why it was left out.
   **Preview in browser** opens the exact HTML in a temporary local file.
   Look through the text, code, pictures and links for anything personal.
   Keep the dialog open while reading the preview.
2. Use **Choose local folder…** to select a folder outside your vault.
   Use a separate folder for each page. For a private test, avoid shared,
   synced and web-hosted folders. Check the destination before continuing.
3. **Publish locally** appears once you have previewed the page and selected
   a new destination. It writes only `index.html`. Close the dialog
   or press **Esc** before confirming to leave the destination unchanged.
   **Copy local link** copies a file URL that includes your local folder
   path. It works on your device. Share the HTML file itself with readers.

To check an earlier publication, open the same note and choose the same
folder again. The dialog shows the published version and whether the editor
snapshot or rendered page has changed. Preview again and choose **Update
local copy** to replace it. **Remove copy…** asks for confirmation and
removes only the verified local page. Neither action changes the source
note or copies you have shared elsewhere.

## What the reader gets

The first visible heading supplies the title, with **Note** as the fallback.
Everything travels in one light HTML page. Local PNG, JPEG, GIF and WebP
references become single-frame PNGs without the original file metadata.
Math and supported Mermaid diagrams render locally. Web and email links
stay clickable. The page loads no remote resources. Following an external
link uses the browser as usual.

Rísta skips properties, hidden comments, configuration and revision history.
Links to other notes, missing or unsupported attachments, raw HTML, vault
queries and embedded notes get placeholders. Hidden or unindexed vault
images stay out. Standalone notes can use images within their own folder.
[Export size limits](document-export.md) also apply here. Fix incomplete
frontmatter or visible local paths if the preview stops. Review the visible
content yourself, including text inside images.

Rísta keeps version numbers, file identity and SHA-256 checksums in
`publications/` inside its settings folder. It checks them again before
an update or removal. An unfamiliar file, an outside edit, a renamed note
or a lost receipt can prevent verification. Recheck the folder or publish
to a new empty folder. For a write error, check permissions and free space
and retry. Nothing publishes automatically.

# Publiser ett notat lokalt

Åpne et lagret Markdown-notat, trykk **⌘K** og velg **Publiser notat lokalt…**.
Forhåndsvisningen tar med ulagrede endringer fra dette øyeblikket.

1. Kontroller sidetittel, bilder, eksterne lenker og utelatelser.
   Alle utelatte lenker telles. Listen viser hvert mål én gang og forklarer
   hvorfor det ble utelatt. Velg
   **Vis i nettleser** for å lese den nøyaktige HTML-filen. La dialogen
   stå åpen mens du leser gjennom teksten og ser på bildene.
2. Velg **Velg lokal mappe…** og bruk en egen mappe utenfor hvelvet.
   Unngå delte eller synkroniserte mapper og mapper som er tilgjengelige
   på nettet. Trykk **Esc** før bekreftelse for å avbryte.
3. **Publiser lokalt** skriver bare `index.html`. **Kopier lokal lenke**
   gir en filadresse med mappestien på enheten din. Del selve HTML-filen
   hvis andre skal lese den.

Velg samme notat og mappe igjen for å se versjon og upubliserte endringer.
Forhåndsvis på nytt og velg **Oppdater lokal kopi**, eller velg **Fjern
kopi…** og bekreft. Notatet og andre filer blir liggende.

Første synlige overskrift blir sidetittel, ellers brukes **Notat**.
Lokale bilder lagres som PNG uten opprinnelige metadata. Egenskaper,
skjulte kommentarer, historikk, andre notater og innhold som ikke støttes
blir utelatt. Nettlenker kan fortsatt åpnes. Kontroller synlig tekst,
kode og bilder før du deler. Rísta lagrer en lokal kvittering i
innstillingsmappen. Hvis filen er endret eller kvitteringen mangler,
kan du velge en annen tom mappe. Sjekk tilgang og ledig plass ved
skrivefeil og prøv igjen.
