package no.ogard.rista;

import static org.junit.Assert.*;
import java.io.IOException;
import java.time.LocalDateTime;
import java.util.*;
import org.junit.Test;

public class NoteTest {
    static class Provider implements Note.Storage {
        String disk;
        Note pending;
        boolean failReadBack;
        int creates, writes;
        List<String> history = new ArrayList<>();

        public String create(Note note) throws IOException {
            if (disk != null) throw new Note.Conflict();
            creates++;
            disk = "";
            return "picked";
        }
        public String read(String uri) throws IOException {
            if (disk == null || (failReadBack && writes > 0)) throw new IOException("Offline");
            return disk;
        }
        public void stage(Note note) { pending = note; }
        public void archive(Note note) { history.add(note.text()); }
        public void write(String uri, String body) { writes++; disk = body; }
    }

    private final Provider files = new Provider();
    private final Note old = Note.open("tree", "Skjærhalden.md", "picked", "abc");

    @Test public void sameLengthConflictAndDeletionNeverWrite() {
        files.disk = "xyz";
        assertThrows(Note.Conflict.class, () -> old.edit("mine").save(files));
        files.disk = null;
        assertThrows(IOException.class, () -> old.edit("mine").save(files));
        assertEquals(0, files.writes);
    }

    @Test public void snapshotBeforeWriteAndIdempotentReadBack() throws Exception {
        files.disk = "abc";
        Note saved = old.edit("new").save(files);
        assertEquals(Collections.singletonList("abc"), files.history);
        assertFalse(saved.dirty());
        saved.save(files);
        assertEquals(1, files.writes);
    }

    @Test public void resumeCreatedDocumentAfterProcessLossWithoutRecreatingOrRewriting() throws Exception {
        Note capture = Note.capture("tree", "北", LocalDateTime.of(2026,6,12,8,9,10));
        assertTrue(capture.path().startsWith("Inbox/2026-06-12 0809 "));
        assertEquals("---\ncreated: 2026-06-12T08:09:10\n---\n北\n", capture.text());
        files.failReadBack = true;
        assertThrows(IOException.class, () -> capture.save(files));
        assertEquals("picked", files.pending.uri());
        files.failReadBack = false;
        assertFalse(files.pending.save(files).dirty());
        assertEquals(1, files.creates);
        assertEquals(1, files.writes);
    }

    @Test public void anExistingEmptyDailyNoteIsNeverClaimed() {
        files.disk = "";
        assertThrows(Note.Conflict.class, () -> Note.fresh("tree", "2026-06-12.md", "a").save(files));
        assertEquals(0, files.writes);
    }

    @Test public void mismatchedReadBackKeepsOriginalAndDraft() {
        files.disk = "abc";
        Provider broken = new Provider() {
            @Override public void write(String uri, String body) { disk = "truncated"; }
        };
        broken.disk = files.disk;
        assertThrows(IOException.class, () -> old.edit("mine").save(broken));
        assertEquals("abc", broken.history.get(0));
        assertEquals("mine", broken.pending.text());
        assertThrows(Note.Conflict.class, () -> broken.pending.save(broken));
    }
}
