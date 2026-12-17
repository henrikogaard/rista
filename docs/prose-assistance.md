# Prose assistance

Open **Edit → Prose Assistance…** (⌘; on macOS) or choose **Prose assistance…**
from the command palette (⌘K). Use Live, Source or the editor in Split.
Tab and Shift-Tab move between the controls. Space flips a switch. Escape
returns to the note. Existing shortcuts take priority if ⌘; is already in use.

## While typing

Smart quotes, dashes and ellipses start off. Turn on each one separately.
The first selected language determines whether double quotes are “English”
or «Norwegian». With system languages, quotes follow the interface language.
An apostrophe after a letter becomes ’ as in *don’t*. In prose after a word,
`--` becomes — and `...` becomes …. Press ⌘Z immediately to keep what you
typed. Pasting never triggers a substitution. In Source with Vim enabled,
the modal editor keeps its own key handling. In notes over 32 KiB the syntax
check runs in the background. Moving on before it finishes keeps the literal
characters.

## Review a note

- **Spelling** uses the existing macOS dictionaries and your spelling
  preferences. Use **Choose…** beside Languages to check more than one language or
  return to **System languages**. A word accepted by any selected dictionary
  passes. Remove unavailable entries to resume checking. Other platforms
  can use the local grammar and punctuation rules without spelling.
- **Grammar** starts off. It suggests removing adjacent repeated words and
  correcting a small set of verb forms, such as *they is* → *they are* and
  *jeg være* → *jeg er*. It uses the selected languages or both English and
  Norwegian with system languages. These rules can miss errors or flag
  deliberate repetition.
- Review begins at the caret and wraps around. Select a replacement to
  apply just that suggestion, then use ⌘Z to undo. Ignore skips a grammar
  suggestion for this review or ignores a spelling in the open document.
  Turn either check off with its switch.

The rules run locally. Rísta passes extracted words to the macOS spelling
service and makes no network request. Code, math, links, URLs, tags and
frontmatter are excluded. Unfinished Markdown can cause extra text to
be skipped. No check updates a file by itself. Edits use normal note saving.

# Skrivehjelp

Velg **Edit → Skrivehjelp…** (⌘; på Mac) eller søk etter **Skrivehjelp**
i kommandopaletten (⌘K). Bruk direktevisning, kildevisning eller
redigeringsfeltet i delt visning. Flytt mellom valgene med Tab og
Skift-Tab, velg med mellomrom og gå tilbake med Escape. Egne hurtigtaster
har forrang hvis ⌘; allerede er i bruk.

## Mens du skriver

Smarte anførselstegn, tankestreker og tre prikker er slått av som standard.
Velg dem hver for seg. Det første språket i listen avgjør om du får
«norske» eller “engelske” anførselstegn. Med systemspråk følger tegnene
språket i programmet. Etter en bokstav får du apostrof som i *don’t*.
I løpende tekst etter et ord blir `--` til — og `...` til …. Trykk ⌘Z med
en gang for å beholde tegnene du skrev. Innliming utløser ingen erstatning.
I kildevisning med Vim på beholder Vim sin egen tastehåndtering. I notater
over 32 KiB kontrolleres syntaksen i bakgrunnen. Går du videre før kontrollen
er ferdig, beholdes tegnene du skrev.

## Se gjennom et notat

- **Stavekontroll** bruker ordbøkene i macOS og beholder språkvalgene dine.
  Bruk **Velg…** ved Språk for å kombinere flere språk eller gå tilbake til
  **Systemspråk**. Det holder at én ordbok godtar ordet. Fjern utilgjengelige
  språk for å fortsette kontrollen. På andre plattformer kan du bruke
  grammatikk og tegnsetting uten stavekontroll.
- **Grammatikk** er slått av som standard. Den foreslår å fjerne gjentatte
  ord og retter enkelte verbformer, for eksempel *jeg være* → *jeg er* og
  *they is* → *they are*. Reglene gjelder for valgte språk, eller både
  norsk og engelsk med systemspråk. De kan overse feil eller markere
  bevisste gjentakelser.
- Gjennomgangen starter ved markøren og fortsetter fra toppen etter siste
  linje. Velg en erstatning for å bruke ett forslag. Angre med ⌘Z. Ignorer
  hopper over et grammatikkforslag i denne gjennomgangen eller ser bort fra
  en skrivemåte i det åpne notatet. Slå av hver kontroll med bryteren.

Reglene kjører lokalt. Rísta sender enkeltord til stavekontrollen i macOS
uten å bruke nettet. Kode, matematikk, lenker, nettadresser, emneknagger
og metadata i starten av notatet er unntatt. Uferdig Markdown kan føre til
at mer tekst blir hoppet over. Kontrollen alene endrer ingen filer.
Endringer lagres på samme måte som annen tekst.
