package no.ogard.rista;

import static org.junit.Assert.*;
import java.util.*;
import org.junit.Test;

public class MarkdownTest {
    @Test public void tasksLeaveYamlCodeUnicodeAndLineEndingsAlone() {
        String source = "\ufeff---\r\n- [ ] metadata\r\n---\r\n~~~md\r\n- [x] literal\r\n~~~\r\n"
                + "  - [ ] ⚓ Skjærhalden\r\n%%custom%%\r\n![[ø.jpg]]";
        var tasks = Markdown.tasks(source);
        assertEquals(1, tasks.size());
        Markdown.Task task = tasks.get(0);
        assertEquals(source.replace("[ ] ⚓", "[x] ⚓"),
                new StringBuilder(source).replace(task.offset(), task.offset() + 1, task.replacement()).toString());
        assertEquals(1, Markdown.links(source).size());
    }

    @Test public void wikiReferencesEmbedsAndFragmentsResolveUnambiguously() {
        String text = "[[Places/Herføl#Tide|Walk]] [map][take] ![](../Media/Nord%20%2B.jpg)\n"
                + "[take]: Sound%20map.md\n\na \u0060[[literal]]\u0060 [net](https://example.org)";
        var links = Markdown.links(text);
        assertEquals(3, links.size());
        var paths = Arrays.asList("Places/Herføl.md","North/Herføl.md","Logbook/Sound map.md","Media/Nord +.jpg");
        String from = "Logbook/The last ferry.md";
        assertEquals("Places/Herføl.md", links.get(0).resolve(from, paths));
        assertEquals("Tide", links.get(0).fragment());
        assertEquals("Logbook/Sound map.md", links.get(1).resolve(from, paths));
        assertEquals("Media/Nord +.jpg", links.get(2).resolve(from, paths));
        assertNull(Markdown.links("[[Herføl]]").get(0).resolve(from, paths));
        assertNull(Markdown.links("[x](../../Places/Herføl.md)").get(0).resolve(from, paths));
    }

    @Test public void extensionlessWikiLinksFindLongMarkdownExtensions() {
        String from = "Logbook/Start.md";
        var files = Collections.singletonList("Places/Herføl.markdown");
        var links = Markdown.links("[[Places/Herføl]] [[Herføl]] [[../Places/Herføl]]");
        assertEquals(3, links.size());
        for (var link : links) assertEquals("Places/Herføl.markdown", link.resolve(from, files));
        assertNull(Markdown.links("[note](../Places/Herføl)").get(0).resolve(from, files));
    }

    @Test public void bareWikiNameCannotSilentlyPickASibling() {
        String from = "Logbook/Start.md";
        var files = Arrays.asList("Logbook/Herføl.md", "Places/Herføl.md");
        var links = Markdown.links("[[Herføl]] [[./Herføl.md]] [sibling](Herføl.md) [[Places/Herføl]]");
        assertNull(links.get(0).resolve(from, files));
        assertEquals("Logbook/Herføl.md", links.get(1).resolve(from, files));
        assertEquals("Logbook/Herføl.md", links.get(2).resolve(from, files));
        assertEquals("Places/Herføl.md", links.get(3).resolve(from, files));
    }

    @Test public void wikiStemSharedByBothExtensionsNeedsAnExplicitSuffix() {
        String from = "Logbook/Start.md";
        var files = Arrays.asList("Places/Herføl.md", "Places/Herføl.markdown");
        var links = Markdown.links("[[Herføl]] [[Places/Herføl]] [[Places/Herføl.md]] [[Places/Herføl.markdown]]");
        assertNull(links.get(0).resolve(from, files));
        assertNull(links.get(1).resolve(from, files));
        assertEquals("Places/Herføl.md", links.get(2).resolve(from, files));
        assertEquals("Places/Herføl.markdown", links.get(3).resolve(from, files));
    }

    @Test public void searchUsesOriginalUtf16OffsetsAndWraps() {
        String text = "İ🚢 Herføl\nHerføl";
        int first = Markdown.find(text, "HERFØL", 0);
        assertEquals(4, first);
        assertEquals(11, Markdown.find(text, "herføl", first + 1));
        assertEquals(first, Markdown.find(text, "herføl", text.length()));
        assertEquals(-1, Markdown.find(text, "halyards", 0));
    }
}
