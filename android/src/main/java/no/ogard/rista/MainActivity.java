package no.ogard.rista;

import android.app.*;
import android.content.*;
import android.content.res.Configuration;
import android.net.Uri;
import android.os.*;
import android.text.*;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.time.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.function.*;
import static android.content.Intent.*;
import static java.nio.charset.StandardCharsets.UTF_8;

public final class MainActivity extends Activity {
    private static final int FOLDER = 1, FILE = 2, ATTACH = 3, BIND = 4, IMPORT = 5, EXPORT = 6;
    private static final int GRANTS = FLAG_GRANT_READ_URI_PERMISSION | FLAG_GRANT_WRITE_URI_PERMISSION;
    private static final ExecutorService IO = Executors.newSingleThreadExecutor();
    private static final ExecutorService INDEX = Executors.newSingleThreadExecutor();
    private final Deque<String> trail = new ArrayDeque<>();
    private final Queue<Runnable> incoming = new ArrayDeque<>();
    private SharedPreferences prefs;
    private Documents files;
    private Journal journal;
    private Media media;
    private Workspace ui;
    private Note note;
    private volatile Note queued;
    private String tree, query = "";
    private boolean busy, loading, inbox;
    private volatile int generation;
    private Map<String, String> paths = Collections.emptyMap();

    @Override protected void attachBaseContext(Context base) {
        super.attachBaseContext(base);
        prefs = base.getSharedPreferences("workspace", MODE_PRIVATE);
        tree = prefs.getString("tree", "");
        String mode = Portable.read(prefs, tree, Portable.MODE);
        if (!mode.equals("system")) {
            Configuration override = new Configuration();
            override.uiMode = mode.equals("dark") ? Configuration.UI_MODE_NIGHT_YES : Configuration.UI_MODE_NIGHT_NO;
            applyOverrideConfiguration(override);
        }
    }

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        journal = new Journal(getApplicationContext());
        files = new Documents(getApplicationContext(), journal);
        media = new Media(this, files);
        ui = new Workspace(this);
        ui.editor.addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            public void onTextChanged(CharSequence s, int start, int before, int count) {}
            public void afterTextChanged(Editable s) {
                if (loading || note == null) return;
                note = note.edit(s.toString());
                checkpoint(note);
            }
        });
        if (Build.VERSION.SDK_INT >= 33) getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
        if (state != null) {
            query = state.getString("query", "");
            ui.query.setText(query);
            inbox = state.getBoolean("inbox");
        }
        refresh();
        Intent launch = getIntent();
        if (state == null && !ACTION_MAIN.equals(launch.getAction())
                && (launch.getFlags() & FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0) dispatch(launch);
        else if (prefs.getBoolean("editing", false)) work(journal::latest, n -> {
            if (n != null) display(n, state == null ? prefs.getInt("cursor", 0) : state.getInt("cursor"));
        });
    }

    @Override protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        out.putString("query", query);
        out.putBoolean("inbox", inbox);
        out.putInt("cursor", ui.editor.getSelectionStart());
    }

    @Override protected void onPause() {
        if (note != null) prefs.edit().putInt("cursor", ui.editor.getSelectionStart()).apply();
        super.onPause();
    }

    @Override protected void onDestroy() {
        generation++;
        IO.execute(journal::close);
        super.onDestroy();
    }

    @Override protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        if (busy) incoming.add(() -> dispatch(intent)); else dispatch(intent);
    }

    private void dispatch(Intent intent) {
        String vault = tree;
        switch (Objects.toString(intent.getAction(), "")) {
            case ACTION_SEND -> work(() -> media.receive(intent, vault), this::open);
            case "no.ogard.rista.capture" -> capture();
            case "no.ogard.rista.inbox" -> inbox();
            case "no.ogard.rista.today" -> today();
        }
    }

    private <T> void work(Callable<T> action, Consumer<T> done) {
        if (busy) { message("Finishing the last action…"); return; }
        busy = true;
        ui.editor.setEnabled(false);
        IO.execute(() -> {
            try {
                T result = action.call();
                finishWork(() -> done.accept(result));
            } catch (Exception error) { finishWork(() -> failure(error)); }
        });
    }

    private void finishWork(Runnable callback) {
        runOnUiThread(() -> {
            if (isDestroyed() || isFinishing()) return;
            busy = false;
            ui.editor.setEnabled(note != null);
            callback.run();
            while (!busy && !incoming.isEmpty()) incoming.remove().run();
        });
    }

    private void checkpoint(Note draft) {
        queued = draft;
        ui.status.setText("Keeping draft…");
        IO.execute(() -> {
            if (queued != draft && queued.key().equals(draft.key())) return;
            try {
                journal.put(draft);
                runOnUiThread(() -> {
                    if (note == draft && !isDestroyed() && ui.status.getText().toString().equals("Keeping draft…"))
                        ui.status.setText(draft.dirty() ? "Draft on device" : "Local copy · Tools to reload");
                });
            } catch (RuntimeException e) {
                runOnUiThread(() -> { if (!isDestroyed()) ui.status.setText("Draft storage failed. Share a copy now."); });
            }
        });
    }

    private void failure(Exception error) {
        String reason = error instanceof SecurityException ? Documents.unavailable().getMessage() : error.getMessage();
        AlertDialog.Builder alert = new AlertDialog.Builder(this).setTitle(error instanceof Note.Conflict ? "File conflict" : "Could not finish")
                .setMessage(reason == null ? "Check file access and available storage." : reason)
                .setNegativeButton("Keep editing", null).setNeutralButton("Open…", (d, i) -> openMenu());
        if (note != null) alert.setPositiveButton("Save a copy", (d, i) -> copy());
        alert.show();
    }

    private void message(String text) { Toast.makeText(this, text, Toast.LENGTH_LONG).show(); }

    private void choose(String title, List<String> labels, IntConsumer select) {
        if (labels.isEmpty()) { message("No " + title.toLowerCase(Locale.ROOT)); return; }
        new AlertDialog.Builder(this).setTitle(title).setItems(labels.toArray(new String[0]),
                (dialog, index) -> select.accept(index)).setNegativeButton("Cancel", null).show();
    }

    private void prompt(String title, String hint, Consumer<String> submit) {
        EditText input = ui.field(hint);
        FrameLayout fields = new FrameLayout(this);
        fields.setPadding(ui.dp(24), ui.dp(12), ui.dp(24), ui.dp(8));
        fields.addView(input, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        new AlertDialog.Builder(this).setTitle(title).setView(fields).setNegativeButton("Cancel", null)
                .setPositiveButton("Continue", (d, i) -> {
                    String value = input.getText().toString();
                    if (!value.trim().isEmpty()) submit.accept(value);
                }).show();
    }

    void openMenu() {
        choose("Open", Arrays.asList("Choose vault", "Open Markdown file", "New note", "Local drafts", "Refresh vault"), i -> {
            switch (i) {
                case 0 -> pick(FOLDER);
                case 1 -> pick(FILE);
                case 2 -> prompt("New note", "Note name", name -> {
                    if (name.matches(".*[/\\\\:*?\"<>|].*") || name.startsWith(".")) { message("Enter a file name without a folder."); return; }
                    create(Markdown.note(name) ? name : name + ".md", "");
                });
                case 3 -> drafts();
                case 4 -> refresh();
            }
        });
    }

    private void pick(int request) {
        Intent intent;
        if (request == FOLDER || request == BIND) intent = new Intent(ACTION_OPEN_DOCUMENT_TREE);
        else if (request == EXPORT) intent = new Intent(ACTION_CREATE_DOCUMENT).addCategory(CATEGORY_OPENABLE)
                .setType("application/json").putExtra(EXTRA_TITLE, "rista-preferences.json");
        else intent = new Intent(ACTION_OPEN_DOCUMENT).addCategory(CATEGORY_OPENABLE).setType("*/*");
        try { startActivityForResult(intent.addFlags(GRANTS | FLAG_GRANT_PERSISTABLE_URI_PERMISSION), request); }
        catch (ActivityNotFoundException e) { message("No document picker is available."); }
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (result != RESULT_OK || data == null || data.getData() == null) return;
        if (busy) incoming.add(() -> picked(request, data)); else picked(request, data);
    }

    // Lint reads the operands one at a time and misses that GRANTS masks the flags to read and write.
    @android.annotation.SuppressLint("WrongConstant")
    private void picked(int request, Intent data) {
        Uri uri = data.getData();
        if (request == IMPORT || request == EXPORT) { preferencesFile(request, uri); return; }
        if (request == ATTACH) {
            Note current = note;
            int cursor = Math.max(0, ui.editor.getSelectionStart());
            if (current != null) work(() -> media.attach(current, uri, cursor), this::open);
            return;
        }
        try { getContentResolver().takePersistableUriPermission(uri, data.getFlags() & GRANTS); }
        catch (SecurityException e) { failure(e); return; }
        if (request == FILE) work(() -> {
            String path = files.name(uri);
            if (!Markdown.note(path)) throw new IOException("Choose an .md or .markdown file.");
            return load("", path, uri.toString());
        }, this::open);
        else {
            Note local = note;
            work(() -> files.name(Documents.root(uri.toString())), name -> {
                tree = uri.toString();
                prefs.edit().putString("tree", tree).putString("name", name).apply();
                if (request == BIND && local != null && local.uri().isEmpty() && local.tree().isEmpty()) {
                    work(() -> journal.bind(local, tree), n -> { display(n, n.text().length()); save(true); });
                } else {
                    prefs.edit().putBoolean("editing", false).apply();
                    recreate();
                }
            });
        }
    }

    private Note load(String vault, String path, String uri) throws IOException {
        Note cached = journal.get(Note.open(vault, path, uri, "").key());
        if (cached != null && cached.dirty()) return cached;
        return Note.open(vault, path, uri, files.read(uri));
    }

    private void open(Note next) {
        if (note != null && !next.key().equals(note.key())) trail.push(note.key());
        display(next, next.base() == null ? next.text().length() : 0);
    }

    private void display(Note next, int cursor) {
        note = next;
        loading = true;
        ui.show(next, tree);
        ui.editor.setTextSize(Integer.parseInt(Portable.read(prefs, next.tree(), Portable.SIZE)));
        ui.editor.setText(next.text());
        ui.editor.requestFocus();
        // Gaining focus may move the insertion point to the end of the buffer.
        ui.editor.setSelection(Math.min(next.text().length(), Math.max(cursor, 0)));
        loading = false;
        prefs.edit().putBoolean("editing", true).apply();
        checkpoint(next);
        if (!next.dirty()) ui.status.setText("Local copy · Tools to reload");
    }

    void capture() {
        if (!busy) open(Note.capture(tree, "", LocalDateTime.now()));
    }

    void today() {
        String day = LocalDate.now().toString();
        create(day + ".md", "# " + day + "\n\n");
    }

    private void create(String path, String body) {
        Note draft = Note.fresh(tree, path, body);
        work(() -> {
            Note local = journal.get(draft.key());
            if (local != null && local.dirty()) return local;
            String uri = draft.tree().isEmpty() ? null : files.destination(draft.tree(), path, "", true);
            return uri == null ? draft : load(draft.tree(), path, uri);
        }, this::open);
    }

    void save() { save(false); }

    private void save(boolean changedTree) {
        Note current = note;
        if (current == null || busy) return;
        if (current.tree().isEmpty() && current.uri().isEmpty()) { pick(BIND); return; }
        int cursor = ui.editor.getSelectionStart();
        work(() -> {
            media.flush(current);
            Note saved;
            try { saved = files.save(current); }
            catch (Exception error) {
                Note staged = journal.get(current.key());
                if (staged != null && !staged.uri().isEmpty() && current.uri().isEmpty())
                    runOnUiThread(() -> { if (note == current) note = staged; });
                throw error;
            }
            journal.put(saved);
            return saved;
        }, saved -> {
            display(saved, cursor);
            ui.status.setText("Saved · " + saved.path());
            if (changedTree) recreate();
            else if (!saved.tree().isEmpty()) refresh();
        });
    }

    private void copy() {
        open(note.copy(""));
        pick(BIND);
    }

    private void drafts() {
        work(journal::drafts, rows -> {
            List<String> labels = new ArrayList<>();
            for (var row : rows) labels.add(row.path() + (tree.equals(row.tree()) ? "" : "\n" + Uri.decode(row.tree())));
            choose("Local drafts", labels, i -> work(() -> journal.get(rows.get(i).key()), this::open));
        });
    }

    private void library() {
        note = null;
        trail.clear();
        prefs.edit().putBoolean("editing", false).apply();
        ui.show(null, tree);
        ui.editor.setText("");
        ui.status.setText("");
    }

    void back() {
        if (busy) { message("Finishing the last action…"); return; }
        if (!trail.isEmpty()) {
            String key = trail.pop();
            work(() -> journal.get(key), previous -> { if (previous == null) library(); else display(previous, 0); });
        } else if (note != null) library();
        else if (inbox || !query.isEmpty()) {
            ui.query.setText("");
            search();
        } else finish();
    }

    // Android 16 calls the callback registered in onCreate and earlier versions
    // call this, so one press never goes back twice.
    @android.annotation.SuppressLint("GestureBackNavigation")
    @Override public void onBackPressed() { back(); }

    @Override public boolean onKeyShortcut(int key, KeyEvent event) {
        if (event.isCtrlPressed()) {
            switch (key) {
                case KeyEvent.KEYCODE_S -> save();
                case KeyEvent.KEYCODE_N -> capture();
                case KeyEvent.KEYCODE_O -> openMenu();
                case KeyEvent.KEYCODE_F -> {
                    if (event.isShiftPressed() || note == null) {
                        if (!ui.wide) library();
                        ui.query.requestFocus();
                    } else find();
                }
                default -> { return super.onKeyShortcut(key, event); }
            }
            return true;
        }
        return super.onKeyShortcut(key, event);
    }

    void search() {
        query = ui.query.getText().toString().trim();
        inbox = false;
        refresh();
    }

    void inbox() {
        if (busy) return;
        if (!ui.wide) library();
        ui.query.setText("");
        query = "";
        inbox = true;
        refresh();
        if (tree.isEmpty()) drafts();
    }

    private void refresh() {
        int version = ++generation;
        String scope = tree, term = query;
        boolean onlyInbox = inbox;
        ui.heading.setText(onlyInbox ? "Inbox" : prefs.getString("name", "Rísta"));
        if (scope.isEmpty()) return;
        ui.summary.setText("Reading vault…");
        Note open = note;
        INDEX.execute(() -> {
            try {
                Map<String, String> index = files.index(scope);
                List<String> hits = new ArrayList<>();
                int skipped = 0;
                for (String path : index.keySet()) {
                    if (version != generation) return;
                    if (!Markdown.note(path) || (onlyInbox && !path.startsWith("Inbox/"))) continue;
                    if (!term.isEmpty() && Markdown.find(path, term, 0) < 0) {
                        try {
                            String body = open != null && scope.equals(open.tree()) && path.equals(open.path())
                                    ? open.text() : files.read(index.get(path));
                            if (Markdown.find(body, term, 0) < 0) continue;
                        } catch (Exception ignored) { skipped++; continue; }
                    }
                    hits.add(path);
                }
                String summary = (hits.size() == 1 ? "1 note" : hits.size() + " notes")
                        + (skipped > 0 ? " · " + skipped + " unavailable" : "");
                runOnUiThread(() -> {
                    if (version != generation) return;
                    paths = index;
                    ui.summary.setText(summary);
                    ui.rows(hits, i -> {
                        String path = hits.get(i);
                        work(() -> load(scope, path, index.get(path)), n -> {
                            open(n);
                            if (!term.isEmpty()) select(term, 0);
                        });
                    });
                });
            } catch (Exception e) {
                runOnUiThread(() -> {
                    if (version == generation) ui.summary.setText("Vault unavailable. Open the folder again or use Local drafts.");
                });
            }
        });
    }

    void tools() {
        if (note == null || busy) return;
        choose("Note tools", Arrays.asList("Find", "Tasks", "Links and attachments", "Attach file", "History",
                "Save a copy", "Reload from file", "Share text", "Local drafts", "Open…"), i -> {
            switch (i) {
                case 0 -> find();
                case 1 -> tasks();
                case 2 -> links();
                case 3 -> {
                    if (note.tree().isEmpty() && !note.uri().isEmpty()) message("Open the containing folder to attach files.");
                    else pick(ATTACH);
                }
                case 4 -> history();
                case 5 -> copy();
                case 6 -> reload();
                case 7 -> {
                    if (note.text().getBytes(UTF_8).length > 200000) message("Use the file provider to share this large note.");
                    else startActivity(Intent.createChooser(new Intent(ACTION_SEND).setType("text/plain")
                            .putExtra(EXTRA_TEXT, note.text()), "Share Markdown"));
                }
                case 8 -> drafts();
                case 9 -> openMenu();
            }
        });
    }

    private void find() {
        prompt("Find in note", "Text to find", term -> {
            if (!select(term, ui.editor.getSelectionEnd())) message("No matches");
        });
    }

    private boolean select(String term, int start) {
        int pos = Markdown.find(note.text(), term, start);
        if (pos < 0) return false;
        ui.editor.requestFocus();
        ui.editor.setSelection(pos, pos + term.length());
        return true;
    }

    private void tasks() {
        List<Markdown.Task> tasks = Markdown.tasks(note.text());
        List<String> labels = new ArrayList<>();
        for (var t : tasks) labels.add((t.done() ? "Completed · " : "Open · ") + t.label());
        labels.add("Insert task");
        choose("Toggle task", labels, i -> {
            if (i == tasks.size()) ui.editor.getText().insert(ui.editor.getSelectionStart(), "\n- [ ] ");
            else {
                var task = tasks.get(i);
                ui.editor.getText().replace(task.offset(), task.offset() + 1, task.replacement());
                ui.editor.setSelection(task.offset());
            }
        });
    }

    private void links() {
        Note source = note;
        if (source.tree().isEmpty()) { message("Open a vault to follow links."); return; }
        var links = Markdown.links(source.text());
        List<String> labels = new ArrayList<>();
        for (var link : links) labels.add(link.path() + (link.fragment().isEmpty() ? "" : "#" + link.fragment()));
        choose("Links and attachments", labels, i -> {
            var link = links.get(i);
            String path = link.resolve(source.path(), paths.keySet());
            if (!tree.equals(source.tree()) || path == null) { message("Missing or ambiguous link. Open and refresh this vault."); return; }
            String uri = paths.get(path);
            if (Markdown.note(path)) work(() -> load(source.tree(), path, uri), n -> {
                open(n);
                if (!link.fragment().isEmpty()) select(Uri.decode(link.fragment()), 0);
            });
            else try {
                startActivity(new Intent(ACTION_VIEW, Uri.parse(uri)).addFlags(FLAG_GRANT_READ_URI_PERMISSION));
            } catch (ActivityNotFoundException | SecurityException e) { message("No viewer available for this attachment."); }
        });
    }

    private void history() {
        Note current = note;
        work(() -> journal.versions(current.key()), versions -> {
            List<String> labels = new ArrayList<>();
            for (Date date : versions.values()) labels.add(date.toString());
            choose("History", labels, i -> work(() -> journal.version(new ArrayList<>(versions.keySet()).get(i)), text ->
                    new AlertDialog.Builder(this).setTitle("Restore as draft?").setMessage(text)
                            .setNegativeButton("Cancel", null).setPositiveButton("Restore", (d, j) ->
                                    work(() -> { journal.archive(current); return current.edit(text); }, this::open)).show()));
        });
    }

    private void reload() {
        Note current = note;
        if (current.uri().isEmpty()) { message("This draft has no saved file yet."); return; }
        new AlertDialog.Builder(this).setTitle("Reload from file?").setMessage("The current text will remain in History.")
                .setNegativeButton("Cancel", null).setPositiveButton("Reload", (d, i) -> work(() -> {
                    String body = files.read(current.uri());
                    journal.archive(current);
                    return Note.open(current.tree(), current.path(), current.uri(), body);
                }, this::open)).show();
    }

    void settings() {
        choose("Workspace", Arrays.asList("Local drafts", "Import preferences", "Export preferences", "App appearance",
                "App editor size", "Use app defaults for this vault"), i -> {
            switch (i) {
                case 0 -> drafts();
                case 1 -> pick(IMPORT);
                case 2 -> pick(EXPORT);
                case 3 -> choose("App appearance", Portable.MODES, j -> {
                    prefs.edit().putString(Portable.MODE, Portable.MODES.get(j)).apply();
                    recreate();
                });
                case 4 -> prompt("App editor size", "10–28", size -> {
                    if (!size.matches("1[0-9]|2[0-8]")) { message("Enter a size from 10 to 28"); return; }
                    prefs.edit().putString(Portable.SIZE, size).apply();
                    recreate();
                });
                case 5 -> {
                    if (tree.isEmpty()) return;
                    String prefix = Portable.prefix(tree);
                    prefs.edit().remove(prefix + Portable.MODE).remove(prefix + Portable.SIZE).apply();
                    recreate();
                }
            }
        });
    }

    private void preferencesFile(int request, Uri uri) {
        if (request == EXPORT) work(() -> {
            files.output(uri.toString(), Portable.export(prefs, tree).getBytes(UTF_8));
            return "Preferences exported";
        }, this::message);
        else work(() -> Portable.parse(new String(files.bytes(uri, 256 * 1024), UTF_8)), plan -> {
            if (tree.isEmpty() || plan.vault().isEmpty()) preview(plan, "");
            else choose("Apply vault values?", Arrays.asList("App defaults only", "Include " + prefs.getString("name", "this vault")),
                    i -> preview(plan, i == 0 ? "" : tree));
        });
    }

    private void preview(Portable plan, String target) {
        new AlertDialog.Builder(this).setTitle("Import preferences?").setMessage(plan.preview(
                target.isEmpty() ? null : prefs.getString("name", "this vault")))
                .setNegativeButton("Cancel", null).setPositiveButton("Apply", (d, i) -> {
                    plan.apply(prefs, target);
                    recreate();
                }).show();
    }
}
