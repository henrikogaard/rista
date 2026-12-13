package no.ogard.rista;

import java.io.IOException;
import java.time.LocalDateTime;
import java.time.format.DateTimeFormatter;
import java.util.Locale;
import java.util.UUID;

// null baseline means the destination must not exist, even if it is empty.
record Note(String tree, String path, String uri, String base, String text, String media) {
    static Note open(String tree, String path, String uri, String text) {
        return new Note(tree, path, uri, text, text, "");
    }

    static Note fresh(String tree, String path, String text) {
        return new Note(tree, path, "", null, text, "");
    }

    static Note capture(String tree, String body, LocalDateTime date) {
        String stamp = date.format(DateTimeFormatter.ofPattern("yyyy-MM-dd HHmm", Locale.ROOT));
        String created = date.format(DateTimeFormatter.ofPattern("yyyy-MM-dd'T'HH:mm:ss", Locale.ROOT));
        return fresh(tree, "Inbox/" + stamp + " " + suffix() + ".md",
                "---\ncreated: " + created + "\n---\n" + body + (body.endsWith("\n") ? "" : "\n"));
    }

    static String suffix() { return UUID.randomUUID().toString().substring(0, 8); }
    boolean dirty() { return !text.equals(base) || !media.isEmpty(); }
    String key() { return tree.isEmpty() && !uri.isEmpty() ? uri : tree + "\n" + path; }
    Note edit(String body) { return new Note(tree, path, uri, base, body, media); }
    Note bind(String vault) { return new Note(vault, path, uri, base, text, media); }

    Note attach(String name, String body) {
        return new Note(tree, path, uri, base, body, media + name + "\n");
    }

    Note copy(String vault) {
        String stem = path.replaceFirst("(?i)\\.(md|markdown)$", "");
        return new Note(vault, stem + " copy " + suffix() + ".md", "", null, text, media);
    }

    static class Conflict extends IOException {
        Conflict() { super("The file changed or this name is taken. Your draft is safe."); }
    }

    interface Storage {
        String create(Note note) throws IOException;
        String read(String uri) throws IOException;
        void stage(Note note);
        void archive(Note note);
        void write(String uri, String body) throws IOException;
    }

    Note save(Storage store) throws IOException {
        store.stage(this);
        Note target = this;
        if (base == null) {
            target = new Note(tree, path, store.create(this), "", text, media);
            // Retry this exact URI, including after process death during a write.
            store.stage(target);
        }
        String current = store.read(target.uri);
        if (!current.equals(text)) {
            if (!current.equals(target.base)) throw new Conflict();
            if (base != null) store.archive(open(tree, path, uri, current));
            store.write(target.uri, text);
            if (!store.read(target.uri).equals(text))
                throw new IOException("Provider did not confirm the saved bytes. Check the file before retrying.");
        }
        return open(tree, path, target.uri, text);
    }
}
