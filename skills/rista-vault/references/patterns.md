# Choosing a native treatment

Start from a question the writer already asks. If a folder works as it is,
recommend keeping it. Read representative content before interpreting a count.

| What you find | What to try in Rísta | How to check the result |
| --- | --- | --- |
| Several direct notes, no introduction | For personal browsing, try **Gallery** or **List** first. For a shared landing page, use the folder introduction below. | Confirm the cards, pin order and original file paths. |
| Repeated metadata or a manually maintained index | Reuse the writer's field names and types in a separate `.base` table. Consider cards for visual projects or a calendar for actual dates. | Compare exact row membership with the originals. Look for missing values and nested folders. |
| An existing index with a considered reading order | Keep its prose and sequence. Link to a companion report for live data. | Follow the original links, including heading and block targets. |
| Checkboxes scattered through projects | Use **Task agenda** before adding metadata. Keep each task in its source note. Add `@due(2027-01-08)` only for an agreed date, before a trailing block ID. | Compare the open count and jump from a task to its source line. Preserve custom states, priorities and recurrence unless meanings match. |
| Many links, aliases or identical note names | Use backlinks and the graph to inspect connections. For confirmed ambiguities use `[[Projects/Harbour/Plan\|Plan]]` with the actual vault-relative path. | Resolve the intended destination, aliases and embeds. Keep an ambiguous target unchanged until confirmed. |
| Long pages, dense research or wide tables | Try the outline, heading rail and **Writing typography**. If requested, use a note-local `wide` class for a wide table. | Check a narrow pane and ensure other notes keep their width. |
| Existing `.canvas`, `.base`, templates or query blocks | Inspect with **Check vault compatibility…**. Keep working constructs as they are. | Check actual cards, rows, links and results in the app. A syntax check alone is insufficient. |

## A small transformation

The original field note might read like this.

```markdown
# Last crossing

I held the recorder below the rail to keep it out of the wind. For a few seconds the engine and the gulls were exactly the same pitch.

## Listening position

At the end of the pier, facing the lighthouse. The first clear wash of water is on [[Take 03]].

- [x] Mark the engine cut
- [ ] Check the last ten seconds on headphones
```

The [finished note](../assets/Harbour/Last%20crossing.md) keeps that body.
A one-sentence description gives its card a purpose. In this example the writer
has chosen Draft and Ready as their workflow and ferry as the shared tag.
Use their existing vocabulary. Never infer that a task is finished or a draft
is ready. The [second note](../assets/Harbour/Take%2003.md) uses a small table
because the editor needs to compare cuts by timestamp. Its link goes straight
to the recording position.

Copy the whole [Harbour](../assets/Harbour) directory into an empty test
vault as a child named `Harbour`. Click the folder name. [Harbour.md](../assets/Harbour/Harbour.md)
pins both notes in reading order. Open [Sessions.base](../assets/Harbour/Sessions.base)
to see the same two files by status. The introduction has no ferry tag, so
it should stay out of the report. There is one unfinished task.

## Compose a quiet page

- Give each heading a job. Keep stable anchors. Put the observation or decision first, then evidence, then any actual next step. A short note can remain a single paragraph.
- A card description should add information beyond the title. Prefer “Where the sound changes as the ferry clears the pier” to “Notes about the ferry”.
- Use one relevant local cover when available. Set `cover: coast.svg` only if that file exists beside the note. Check the crop in Live and Gallery. Avoid duplicate inline images, invented filenames, decorative banners and repeated callouts. Keep essential information in text.
- Link on the phrase the reader would follow. Leave ordinary prose unlinked when there is no useful destination. Preserve names, language, quotations, uncertainty and citation provenance.
- For a shared dashboard, edit the existing folder-named Markdown introduction or the `README.md` already serving that role. Pin direct child Markdown filenames only. Respect the existing sort and filters. Personal **Sections** choices can override the shared layout.
- A CSS class is a name, not an imported stylesheet. Keep unknown `cssclasses`. Rísta understands `wide`, `narrow` and `readable` plus named local JSON snippets. Prefer per-vault typography before changing many notes. A custom snippet must exist on each Mac. Never install it silently.

## Obsidian-specific decisions

A vault is already a folder of notes. Do not route it through a collection
exporter or create a second nested vault. Preserve `.obsidian`, `.rista` and
plugin data separately from any public examples. Do not regenerate existing
Base or Canvas files just to change their styling.

A supported Dataview fence can stay. For example, this is a read-only list
of open tasks in the sample folder.

```dataview
TASK
FROM "Harbour"
WHERE !completed
```

DataviewJS, inline queries and scripted templates need individual review.
A Tasks plugin query may filter custom statuses differently. Preserve the
original block. Offer a separate declarative report only if the author can
compare its results. When no equivalent exists, name the lost behavior and
leave that workflow in place. Never run scripts to discover their output.

For detailed syntax see the [compatibility guide](https://github.com/henrikogaard/rista/blob/v0.5.0/docs/vault-settings-import.md),
[reports](https://github.com/henrikogaard/rista/blob/v0.5.0/docs/structured-reports.md)
and [Coast Journal](https://github.com/henrikogaard/rista/tree/v0.5.0/docs/fixtures/Coast%20Journal).
