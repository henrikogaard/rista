# Writing goals and statistics

[Norsk bokmål](#skrivemål-og-statistikk)

Open a note and press ⌘K. Choose **Writing goals**, enter either or both
targets, or click one of the usual sizes, and choose **Save**. Clear a field or enter zero to remove a goal.
Escape cancels. Reaching a target leaves the editor in focus.

- **Words in this note** compares the entire note with your target. Save an
  untitled note first. Rísta remembers the target by path in local settings
  and updates the path when you rename or move the note inside Rísta. Save As
  and moves outside the app leave the target at the old path. Opening another
  note at that path reuses it. No goal or progress is written to Markdown.
- **New words in this session** counts net new words in this tab from the moment you set
  the goal. Starting at 300 words and reaching 320 shows 20. Deleting or
  undoing ten words brings it back to 10. Progress bottoms out at zero.
  Adjusting the target keeps the original starting point. Clear it, save
  and set it again to restart. Closing the tab or quitting ends the session.

## Choose what you see

Open **Settings → Toolbars and status bar** (⌘,). Under **Status bar**, use
the switches to show or hide words, characters, reading time, the selection and
each goal. **Zen** beside each figure controls it separately in Zen mode
(⌘⇧Enter). Zen starts empty. To hide all figures, hide each one and turn
off its Zen button. This preserves the goals. The status bar still reports
unsaved edits, conflicts and missing links. Each window remembers its choices.

## What counts

Rísta counts the Markdown source after a short typing pause. Each run of
non-whitespace counts as one word, including standalone markers, YAML
frontmatter, link destinations and fenced code. For example, `# Hi` counts
as two words, `[Hi](url)` as one and `你好世界` as one. Characters are Unicode
scalar values including spaces and line breaks. A combined accent or emoji
can contain several. Reading time rounds up at 200 words per minute.

In Source and Split the active selection uses those same rules. In Live,
it covers the selected text in the editable block, excluding hidden block
prefixes. Preview has no editor selection. Compact windows keep selection
counts even when the line and column are hidden.

## Skrivemål og statistikk

Åpne et notat og trykk ⌘K. Velg **Skrivemål**, fyll ut ett eller begge
feltene, eller klikk på en av de vanlige størrelsene, og velg **Lagre**. Tøm et felt eller skriv null for å fjerne et mål.
Escape avbryter. Du kan fortsette å skrive når du når målet.

- **Ord i dette notatet** gjelder hele notatet. Lagre et nytt notat først. Rísta
  husker målet i lokale innstillinger og oppdaterer filstien når du flytter
  notatet eller endrer navnet i Rísta. Ved **Lagre som** og flytting utenfor
  appen blir målet igjen på den gamle stien. Et annet notat på samme sti får
  det samme målet. Verken mål eller fremdrift skrives til Markdown-filen.
- **Nye ord i denne økten** teller netto nye ord i fanen fra du angir målet. Øker teksten
  fra 300 til 320 ord, viser telleren 20. Sletter du ti ord eller angrer
  tilsvarende, viser den 10. Telleren går aldri under null. Du kan justere
  målet uten å miste fremdrift. Tøm feltet, lagre og angi målet på nytt for
  å starte på nytt. Økten slutter når du lukker fanen eller avslutter appen.

Åpne **Innstillinger → Verktøylinjer og statuslinje** (⌘,). Under
**Statuslinje** bruker du bryterne til å vise eller skjule ord, tegn, lesetid,
markert tekst og hvert mål. Velg **Zen** ved siden av hvert tall du vil se
i Zen-modus (⌘⇧Enter). Som standard er alle tall skjult der. Du kan skjule
alle tall begge steder uten å miste målene. Statuslinjen viser fortsatt
ulagrede endringer, konflikter og manglende lenker. Valgene gjelder per vindu.

Rísta teller i Markdown-kilden etter en kort skrivepause. Mellomrom,
tabulatorer og linjeskift skiller ordene. Markører, YAML-metadata, lenkemål
og kode teller med. `# Hei` teller som to ord, `[Hei](url)` som ett og
`你好世界` som ett. Rísta teller Unicode-kodepunkter, også mellomrom og
linjeskift. Et aksenttegn eller en emoji kan bestå av flere kodepunkter.
Lesetiden rundes opp til hele minutter med 200 ord i minuttet.

I kildemodus og delt modus gjelder de samme reglene for markert tekst.
I direkteforhåndsvisning telles teksten du markerer i den aktive blokken,
uten skjulte markører foran blokken. Forhåndsvisning har ingen
redigeringsmarkering. I smale vinduer vises tallene for markert tekst
selv om linje og kolonne er skjult.
