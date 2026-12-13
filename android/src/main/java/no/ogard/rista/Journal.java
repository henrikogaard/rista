package no.ogard.rista;

import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.*;
import java.util.*;

// All operations run on the workspace's serial executor. Never put editor contents in a Bundle.
final class Journal extends SQLiteOpenHelper {
    Journal(Context context) { super(context, "journal.db", null, 1); }

    @Override public void onCreate(SQLiteDatabase db) {
        db.execSQL("CREATE TABLE notes(k TEXT UNIQUE,tree,path,uri,original,body,media,dirty)");
        db.execSQL("CREATE TABLE history(k,changed,body)");
        db.execSQL("CREATE TABLE shares(digest TEXT PRIMARY KEY,k,received)");
    }

    @Override public void onUpgrade(SQLiteDatabase db, int oldVersion, int newVersion) {
        throw new IllegalStateException("Unsupported journal version");
    }

    void put(Note n) {
        getWritableDatabase().execSQL("INSERT OR REPLACE INTO notes VALUES(?,?,?,?,?,?,?,?)",
                new Object[]{n.key(), n.tree(), n.path(), n.uri(), n.base(), n.text(), n.media(), n.dirty() ? 1 : 0});
    }

    private String scalar(String sql, String... args) {
        try (SQLiteStatement s = getReadableDatabase().compileStatement(sql)) {
            s.bindAllArgsAsStrings(args);
            return s.simpleQueryForString();
        } catch (SQLiteDoneException empty) { return null; }
    }

    Note latest() { return get(scalar("SELECT k FROM notes ORDER BY rowid DESC LIMIT 1")); }

    Note get(String key) {
        if (key == null) return null;
        try (Cursor c = getReadableDatabase().rawQuery("SELECT tree,path,uri,media FROM notes WHERE k=?", new String[]{key})) {
            if (!c.moveToFirst()) return null;
            // Fetch bodies outside CursorWindow so large notes don't exceed its per-row limit.
            return new Note(c.getString(0), c.getString(1), c.getString(2),
                    scalar("SELECT original FROM notes WHERE k=?", key),
                    scalar("SELECT body FROM notes WHERE k=?", key), c.getString(3));
        }
    }

    record Entry(String key, String path, String tree) {}
    List<Entry> drafts() {
        List<Entry> rows = new ArrayList<>();
        try (Cursor c = getReadableDatabase().rawQuery(
                "SELECT k,path,tree FROM notes WHERE dirty=1 ORDER BY rowid DESC", null)) {
            while (c.moveToNext()) rows.add(new Entry(c.getString(0), c.getString(1), c.getString(2)));
        }
        return rows;
    }

    void archive(Note note) {
        SQLiteDatabase db = getWritableDatabase();
        db.execSQL("INSERT INTO history VALUES(?,?,?)", new Object[]{note.key(), System.currentTimeMillis(), note.text()});
        db.execSQL("DELETE FROM history WHERE k=? AND rowid NOT IN "
                + "(SELECT rowid FROM history WHERE k=? ORDER BY rowid DESC LIMIT 12)",
                new Object[]{note.key(), note.key()});
    }

    Map<Long, Date> versions(String key) {
        Map<Long, Date> items = new LinkedHashMap<>();
        try (Cursor c = getReadableDatabase().rawQuery(
                "SELECT rowid,changed FROM history WHERE k=? ORDER BY rowid DESC", new String[]{key})) {
            while (c.moveToNext()) items.put(c.getLong(0), new Date(c.getLong(1)));
        }
        return items;
    }

    String version(long id) {
        return scalar("SELECT body FROM history WHERE rowid=?", Long.toString(id));
    }

    Note duplicate(String digest, long now) {
        return get(scalar("SELECT k FROM shares WHERE digest=? AND received >= ? + 0",
                digest, Long.toString(now - 90000)));
    }

    void receive(Note draft, String digest, long now) {
        SQLiteDatabase db = getWritableDatabase();
        db.beginTransaction();
        try {
            put(draft);
            db.execSQL("DELETE FROM shares WHERE received < ?", new Object[]{now - 90000});
            db.execSQL("INSERT OR REPLACE INTO shares VALUES(?,?,?)", new Object[]{digest, draft.key(), now});
            db.setTransactionSuccessful();
        } finally { db.endTransaction(); }
    }

    Note bind(Note local, String tree) throws Note.Conflict {
        Note bound = local.bind(tree);
        SQLiteDatabase db = getWritableDatabase();
        db.beginTransaction();
        try {
            if (get(bound.key()) != null) throw new Note.Conflict();
            put(bound);
            db.execSQL("UPDATE shares SET k=? WHERE k=?", new Object[]{bound.key(), local.key()});
            db.execSQL("UPDATE history SET k=? WHERE k=?", new Object[]{bound.key(), local.key()});
            db.execSQL("DELETE FROM notes WHERE k=?", new Object[]{local.key()});
            db.setTransactionSuccessful();
            return bound;
        } finally { db.endTransaction(); }
    }
}
