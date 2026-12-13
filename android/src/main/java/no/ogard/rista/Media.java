package no.ogard.rista;

import android.content.*;
import android.net.Uri;
import android.util.AtomicFile;
import android.webkit.MimeTypeMap;
import java.io.*;
import java.security.*;
import java.util.*;
import static java.nio.charset.StandardCharsets.UTF_8;

final class Media {
    private static final int LIMIT = 8 * 1024 * 1024;
    private final Documents files;
    private final File dir;

    Media(Context context, Documents files) {
        this.files = files;
        dir = new File(context.getNoBackupFilesDir(), "media");
    }

    private static String digest(byte[] data) {
        try {
            return android.util.Base64.encodeToString(MessageDigest.getInstance("SHA-256").digest(data),
                    android.util.Base64.NO_WRAP | android.util.Base64.URL_SAFE | android.util.Base64.NO_PADDING);
        } catch (NoSuchAlgorithmException e) { throw new AssertionError(e); }
    }

    Note receive(Intent intent, String tree) throws IOException {
        String body = Objects.toString(intent.getCharSequenceExtra(Intent.EXTRA_TEXT), "");
        Uri stream = intent.getParcelableExtra(Intent.EXTRA_STREAM);
        if (body.trim().isEmpty() && stream == null) throw new IOException("Share text, a link, an image or a PDF.");
        String id = digest((tree + "\0" + body + "\0" + stream).getBytes(UTF_8));
        long now = System.currentTimeMillis();
        Note duplicate = files.journal.duplicate(id, now);
        if (duplicate != null) return duplicate;
        Note draft = Note.capture(tree, body, java.time.LocalDateTime.now());
        if (stream != null) draft = attach(draft, stream, draft.text().length());
        files.journal.receive(draft, id, now);
        return draft;
    }

    Note attach(Note note, Uri uri, int cursor) throws IOException {
        if (!"content".equals(uri.getScheme())) throw new IOException("Choose a file in the system picker.");
        String mime = files.resolver.getType(uri);
        if (!Arrays.asList("image/png","image/jpeg","image/gif","image/webp","application/pdf").contains(mime))
            throw new IOException("Choose a PNG, JPEG, GIF, WebP or PDF.");
        byte[] data = files.bytes(uri, LIMIT);
        String name = digest(data) + "." + MimeTypeMap.getSingleton().getExtensionFromMimeType(mime);
        AtomicFile local = new AtomicFile(new File(dir, name));
        FileOutputStream out = local.startWrite();
        try { out.write(data); local.finishWrite(out); }
        catch (IOException e) { local.failWrite(out); throw e; }
        StringBuilder path = new StringBuilder();
        for (int i = 0; i < note.path().length(); i++) if (note.path().charAt(i) == '/') path.append("../");
        String link = (mime.startsWith("image/") ? "!" : "") + "[Attachment](" + path + "attachments/" + name + ")";
        return note.attach(name, note.text().substring(0, cursor) + link + note.text().substring(cursor));
    }

    void flush(Note note) throws IOException {
        for (String name : note.media().split("\n")) {
            if (name.isEmpty() || !note.text().contains(name)) continue;
            String path = "attachments/" + name;
            String mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substring(name.lastIndexOf('.') + 1));
            byte[] bytes = new AtomicFile(new File(dir, name)).readFully();
            String uri = files.destination(note.tree(), path, mime, true);
            if (uri == null) {
                uri = files.destination(note.tree(), path, mime, false);
                files.output(uri, bytes);
            }
            if (!Arrays.equals(bytes, files.bytes(Uri.parse(uri), LIMIT)))
                throw new IOException("Attachment differs on disk. Check the attachments folder before retrying.");
        }
    }
}
