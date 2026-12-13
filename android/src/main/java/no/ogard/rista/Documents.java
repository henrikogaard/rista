package no.ogard.rista;

import android.content.*;
import android.database.Cursor;
import android.net.Uri;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.provider.OpenableColumns;
import java.io.*;
import java.nio.ByteBuffer;
import java.util.*;
import static android.provider.DocumentsContract.*;
import static java.nio.charset.StandardCharsets.UTF_8;

final class Documents implements Note.Storage {
    static final int NOTE_LIMIT = 2 * 1024 * 1024;
    final ContentResolver resolver;
    final Journal journal;

    Documents(Context context, Journal journal) {
        resolver = context.getContentResolver();
        this.journal = journal;
    }

    String name(Uri uri) throws IOException {
        try (Cursor c = resolver.query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c == null || !c.moveToFirst() || c.isNull(0)) throw unavailable();
            return c.getString(0);
        }
    }

    static Uri root(String tree) {
        Uri grant = Uri.parse(tree);
        return buildDocumentUriUsingTree(grant, getTreeDocumentId(grant));
    }

    static IOException unavailable() {
        return new IOException("File unavailable. Reconnect the provider or choose the same folder or file again.");
    }

    record Child(Uri uri, boolean folder) {}

    private Map<String, Child> children(Uri folder) throws IOException {
        Map<String, Child> rows = new TreeMap<>();
        Uri list = buildChildDocumentsUriUsingTree(folder, getDocumentId(folder));
        String[] columns = {Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE};
        try (Cursor c = resolver.query(list, columns, null, null, null)) {
            if (c == null || c.getExtras().getBoolean(DocumentsContract.EXTRA_LOADING)
                    || c.getExtras().containsKey(DocumentsContract.EXTRA_ERROR)) throw unavailable();
            while (c.moveToNext()) {
                String name = c.getString(1);
                if (name == null || name.isEmpty() || name.startsWith(".") || name.contains("/") || name.contains("\n")) continue;
                boolean dir = Document.MIME_TYPE_DIR.equals(c.getString(2));
                if (dir && (name.equals("node_modules") || name.equals("target") || name.equals("dist"))) continue;
                Child row = new Child(buildDocumentUriUsingTree(folder, c.getString(0)), dir);
                if (rows.put(name, row) != null) throw new IOException("Duplicate names in this folder. Open a single file.");
            }
        }
        return rows;
    }

    Map<String, String> index(String tree) throws IOException {
        Map<String, String> files = new TreeMap<>(Comparator.naturalOrder());
        Map<Uri, String> queue = new LinkedHashMap<>();
        Set<Uri> visited = new HashSet<>();
        queue.put(root(tree), "");
        while (!queue.isEmpty()) {
            Uri dir = queue.keySet().iterator().next();
            String prefix = queue.remove(dir);
            if (!visited.add(dir)) continue;
            for (var item : children(dir).entrySet()) {
                String path = prefix + item.getKey();
                if (item.getValue().folder) queue.put(item.getValue().uri, path + "/");
                else files.put(path, item.getValue().uri.toString());
            }
        }
        return files;
    }

    private Uri create(Uri parent, String name, String mime) throws IOException {
        Uri created = createDocument(resolver, parent, mime, name);
        if (created == null) throw unavailable();
        if (!name.equals(name(created))) throw new IOException("Provider changed the name. Inspect the folder before retrying.");
        return created;
    }

    // Resolve each segment through the picker grant. Never synthesize a provider's document ID.
    String destination(String tree, String path, String mime, boolean allowExisting) throws IOException {
        Uri parent = root(tree);
        String[] parts = path.split("/", -1);
        for (int i = 0; i < parts.length; i++) {
            String name = parts[i];
            if (name.isEmpty() || name.startsWith(".") || name.contains("\\") || name.contains("\n"))
                throw new IOException("Choose a visible Markdown file name.");
            boolean folder = i < parts.length - 1;
            Child existing = children(parent).get(name);
            if (existing == null) {
                if (allowExisting) return null;
                parent = create(parent, name, folder ? Document.MIME_TYPE_DIR : mime);
            } else {
                if (folder != existing.folder || (!folder && !allowExisting)) throw new Note.Conflict();
                parent = existing.uri;
            }
        }
        return parent.toString();
    }

    byte[] bytes(Uri uri, int limit) throws IOException {
        try (InputStream input = resolver.openInputStream(uri)) {
            if (input == null) throw unavailable();
            ByteArrayOutputStream data = new ByteArrayOutputStream();
            byte[] buffer = new byte[16384];
            for (int n; (n = input.read(buffer)) != -1;) {
                if (data.size() + n > limit) throw new IOException("File exceeds " + limit / 1024 + " KiB.");
                data.write(buffer, 0, n);
            }
            return data.toByteArray();
        }
    }

    @Override public String read(String uri) throws IOException {
        String body = UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes(Uri.parse(uri), NOTE_LIMIT))).toString();
        if (body.indexOf('\0') >= 0) throw new IOException("Choose a UTF-8 Markdown file.");
        return body;
    }

    void output(String uri, byte[] data) throws IOException {
        try (OutputStream out = resolver.openOutputStream(Uri.parse(uri), "wt")) {
            if (out == null) throw unavailable();
            out.write(data);
        }
    }

    @Override public void write(String uri, String body) throws IOException { output(uri, body.getBytes(UTF_8)); }
    @Override public void archive(Note n) { journal.archive(n); }
    @Override public void stage(Note n) { journal.put(n); }
    @Override public String create(Note n) throws IOException {
        return destination(n.tree(), n.path(), "text/markdown", false);
    }

    Note save(Note n) throws IOException {
        if (!UTF_8.newEncoder().canEncode(n.text()) || n.text().getBytes(UTF_8).length > NOTE_LIMIT || n.text().indexOf('\0') >= 0)
            throw new IOException("Use at most 2 MiB of UTF-8 Markdown without NUL characters.");
        if (!n.uri().isEmpty() && !n.tree().isEmpty()
                && !n.uri().equals(destination(n.tree(), n.path(), "", true))) throw new Note.Conflict();
        return n.save(this);
    }
}
