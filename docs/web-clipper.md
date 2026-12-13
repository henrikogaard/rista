# Web clipper · Nettutklipp

[På norsk](#nettutklipp)

## Web clipper

The clipper targets Safari on macOS. It uses bookmarklets, small scripts you
run on the current page. The offline browser check uses macOS WebKit. Safari's
bookmarks UI and other browsers have not been verified.

### Before clipping

Open [web-clipper.html](web-clipper.html) as a **local file** in your browser.
In a packaged Mac app, use **Show Package Contents → Contents → Resources**
to find it. From a checkout, open the file in `docs/`. Drag the actions you
want onto your bookmarks bar. Remove those bookmarks to stop using them.

Use only on trusted HTTP(S) pages. The browser must allow bookmarklets and
file downloads. No extension, browsing history, clipboard, account, or hosted
clipper is needed. The script runs in the page's context, so a page can
interfere with it. Browser settings and page policies can block it. The
download contains the captured content, including full URLs and any query
parameters. Check them for private information before saving or sharing.
Use a local download folder if you want to avoid browser or folder sync.

### Capture and review

1. On a page, invoke **Selection** after highlighting text, **Article** for
   the first article, main region or page body, **Image** and then click the
   desired picture, or **Bookmark** for just the title and URL. Esc stops
   image picking. The clipper uses loaded page content and makes no requests.
2. Open the downloaded `.ristaclip` with Rísta. Use **⌘O** or
   `rista ~/Downloads/your-file.ristaclip` if needed. This also works when
   Rísta is closed. The preview shows editable Markdown and local thumbnails.
3. Check the title, URL and local time. Select a vault folder with **Choose…**
   or type its absolute path. Leave **Inbox** as the folder, type a relative
   subfolder or clear the field to save at the vault root. Missing subfolders
   are created on save. Hidden folders, traversal and symlinks beneath the
   vault root are refused.
4. Keep an image checked to save a PNG. Uncheck it to keep a link or
   description, or delete its `{{image:1}}` marker to omit it entirely.
   **Save clip** (⌘Return) creates the note. **Cancel** (Esc) writes nothing
   to the vault. The original download stays in place in either case.

The note uses the Inbox timestamp and title for its filename, with `created`,
`title` and `source` in YAML. Local image paths are relative to the note in
`assets/`. Existing files are never replaced. If the timestamp and shortened
title collide, change the beginning of the title or choose another folder.
A failed save keeps the preview open for corrections.

### Limits

The converter keeps basic headings, emphasis, lists, quotes, code and web
links. It does not reproduce layouts, interactive content or frames. Complex
pages may work better as selections. At most eight distinct images are
offered as snapshots. Images are scaled down to 2,048 pixels per side and
two million pixels total per image. Animation becomes a still. Unloaded,
unreadable, oversized or cross-origin images without canvas access fall back
to web links or descriptions. The image budget is 5 MiB of base64 data,
with 2 MiB per PNG, 8 MiB per download and 2 MiB per finished note.

## Nettutklipp

Utklipp er laget for Safari på Mac. Nettlesertesten bruker WebKit på macOS
uten nett. Selve bokmerkelinjen i Safari og andre nettlesere er ikke testet.

### Før du begynner

Åpne [web-clipper.html](web-clipper.html) som en **lokal fil** i nettleseren.
Høyreklikk på Mac-appen og velg **Vis innholdet i pakken → Contents →
Resources**, eller finn filen i `docs/` i kildekoden. Dra ønskede handlinger
til bokmerkelinjen. Du kan fjerne bokmerkene når som helst.

Bruk bokmerkene på HTTP(S)-sider du stoler på. Nettleseren må tillate
skriptbokmerker og nedlasting av filer. Du trenger ingen utvidelse eller
konto. Skriptet leser verken nettleserloggen eller utklippstavlen og sender
ingenting til en utklippstjeneste. Det kjører i nettsidens kontekst. Siden
kan påvirke skriptet, og nettleseren eller siden kan blokkere det.
Nedlastingen inneholder innholdet du klipper ut og hele nettadresser med
eventuelle søkeparametere. Se etter private opplysninger før du lagrer eller
deler. Velg en lokal nedlastingsmappe hvis du vil unngå synkronisering.

### Klipp ut og lagre

1. Merk tekst og velg **Utvalg**. **Artikkel** bruker den første artikkelen,
   hovedområdet eller innholdet på siden. Velg **Bilde** og klikk på bildet
   du vil lagre, eller avbryt med Esc. **Bokmerke** tar bare med tittel og
   nettadresse. Utklippet bruker det som allerede er lastet på siden.
2. Åpne den nedlastede `.ristaclip`-filen med Rísta. Du kan bruke **⌘O**
   eller `rista ~/Downloads/filnavn.ristaclip`. Dette virker også når Rísta
   er lukket. Du får se redigerbar Markdown og miniatyrbilder.
3. Kontroller tittel, nettadresse og lokal tid. Velg hvelv med **Velg…**
   eller skriv inn hele stien. Behold **Inbox**, skriv inn en relativ
   undermappe eller tøm feltet for å lagre i roten. Manglende undermapper
   opprettes ved lagring. Skjulte mapper, `..` og symbolske lenker under
   hvelvroten er ikke tillatt.
4. Avmerkede bilder lagres som PNG. Fjern avmerkingen for å beholde en lenke
   eller beskrivelse. Slett markøren `{{image:1}}` for å utelate bildet helt.
   Velg **Lagre utklipp** (⌘Retur) eller **Avbryt** (Esc). Avbryter du,
   endres ingenting i hvelvet. Nedlastingen blir liggende i begge tilfeller.

Notatet får filnavn fra tidspunkt og tittel som i innboksen. YAML-feltene
er `created`, `title` og `source`. Bilder får relative lenker til `assets/`
ved siden av notatet. Eksisterende filer overskrives aldri. Ved navnekollisjon
kan du endre starten av tittelen eller velge en annen mappe. Ved feil kan du
rette utklippet i forhåndsvisningen og prøve igjen.

### Begrensninger

Utklippet beholder enkle overskrifter, utheving, lister, sitater, kode og
nettlenker. Sideoppsett, interaktivt innhold og rammer følger ikke med.
Bruk gjerne **Utvalg** på kompliserte sider. Opptil åtte ulike bilder kan
lagres lokalt. Hvert bilde skaleres ned til høyst 2 048 piksler per side og
to millioner piksler totalt. Animasjoner blir stillbilder. Bilder som mangler,
er for store eller ikke kan leses fra en annen nettadresse, blir lenker eller
beskrivelser. Grensene er 5 MiB med base64-data til sammen, 2 MiB per PNG,
8 MiB per nedlasting og 2 MiB per ferdig notat.

## Offline check · Frakoblet test

From the repository root on macOS with Xcode, use a fresh output directory.
The WebKit test uses an in-memory article and a nonpersistent browser session.
It checks all four downloads, including selection boundaries, a relative link,
a PNG and an unavailable image.

Kjør fra rotmappen i prosjektet på Mac med Xcode og en ny utdatamappe.
WebKit-testen bruker en syntetisk artikkel og en midlertidig nettleserøkt.
Den kontrollerer alle fire nedlastinger, avgrenset utvalg, en relativ lenke,
et PNG-bilde og et utilgjengelig bilde.

```sh
qa="$(mktemp -d)"
mkdir "$qa/clips"
clang -fobjc-arc -framework Cocoa -framework WebKit scripts/test-web-clipper.m -o "$qa/web-test"
"$qa/web-test" "$qa/clips"
cargo test --locked --offline web_clip
```

Open the resulting files in Rísta with a test vault. Save the article, then
change the selection's title or folder to resolve the name collision. Check
the relative image paths on disk. Cancel a bookmark and check that the vault
does not change.

Åpne filene i Rísta med et testhvelv. Lagre artikkelen. Endre tittelen eller
mappen for utvalget når filnavnene kolliderer. Kontroller de relative
bildestiene på disken. Avbryt et bokmerke og sjekk at hvelvet er uendret.
