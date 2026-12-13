package no.ogard.rista;

import static org.junit.Assert.*;
import android.content.*;
import android.os.SystemClock;
import android.widget.EditText;
import androidx.test.core.app.ActivityScenario;
import androidx.test.core.app.ApplicationProvider;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import java.util.*;
import java.util.concurrent.atomic.AtomicBoolean;
import org.json.*;
import org.junit.Test;
import org.junit.runner.RunWith;

@RunWith(AndroidJUnit4.class)
public class WorkspaceTest {
    private final Context context = ApplicationProvider.getApplicationContext();

    @Test public void importIsScopedPreviewedAndPortable() throws Exception {
        String tree = "content://example/tree/Secret";
        SharedPreferences prefs = context.getSharedPreferences("test-" + UUID.randomUUID(), Context.MODE_PRIVATE);
        String fixture = """
                {"format":"rista-preferences","version":1,"platform":"macos",
                 "app":{"appearance":"light","editor_font_size":18,"show_line_numbers":true},
                 "vault":{"appearance":"dark","editor_font_size":20,"snippets":["private"]}}
                """;
        Portable plan = Portable.parse(fixture);
        assertTrue(plan.preview(null).contains("app.show_line_numbers"));
        assertTrue(plan.preview(null).contains("vault.snippets"));
        assertTrue(prefs.getAll().isEmpty());
        plan.apply(prefs, "");
        assertEquals("light", Portable.read(prefs, tree, Portable.MODE));
        assertEquals("18", Portable.read(prefs, tree, Portable.SIZE));
        plan.apply(prefs, tree);
        assertEquals("dark", Portable.read(prefs, tree, Portable.MODE));
        assertEquals("20", Portable.read(prefs, tree, Portable.SIZE));
        assertEquals("light", Portable.read(prefs, "other", Portable.MODE));
        Portable.parse(fixture.replace("20", "29").replace("dark", "pink")).apply(prefs, tree);
        assertEquals("20", Portable.read(prefs, tree, Portable.SIZE));
        String json = Portable.export(prefs, tree);
        assertFalse(json.contains("Secret") || json.contains("private") || json.contains("show_line_numbers"));
        assertEquals("android", new JSONObject(json).getString("platform"));
        assertEquals(20, Portable.parse(json).vault().get(Portable.SIZE));
        for (String invalid : Arrays.asList(fixture.replace("version\":1", "version\":2"),
                fixture.replace("rista-preferences", "other"))) {
            try { Portable.parse(invalid); fail("Unsupported file was accepted"); }
            catch (JSONException expected) { /* rejected */ }
        }
    }

    @Test public void reopenJournalWithUnicodeHistoryPendingAttachmentAndDuplicateDelivery() throws Exception {
        String digest = UUID.randomUUID().toString();
        Note draft = Note.fresh("", "Inbox/" + digest + ".md", "Skjærhalden")
                .attach("image.jpg", "北\n![](../attachments/image.jpg)");
        long now = System.currentTimeMillis();
        try (Journal j = new Journal(context)) {
            j.receive(draft, digest, now);
            j.archive(draft);
            j.bind(draft, "content://example/tree/test");
        }
        try (Journal j = new Journal(context)) {
            Note pending = j.duplicate(digest, now + 1000);
            assertEquals(draft.bind("content://example/tree/test"), pending);
            assertNull(j.get(draft.key()));
            assertEquals(pending.text(), j.version(j.versions(pending.key()).keySet().iterator().next()));
            assertNull(j.duplicate(digest, now + 91000));
        }
    }

    @Test public void sharedDraftSurvivesEditingAndActivityRecreation() {
        String unique = UUID.randomUUID().toString();
        Intent share = new Intent(context, MainActivity.class).setAction(Intent.ACTION_SEND)
                .setType("text/plain").putExtra(Intent.EXTRA_TEXT, unique)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
        try (ActivityScenario<MainActivity> scenario = ActivityScenario.launch(share)) {
            awaitEditor(scenario, unique);
            scenario.onActivity(screen -> screen.<EditText>findViewById(R.id.editor).append("⚓ Herføl"));
            scenario.recreate();
            awaitEditor(scenario, unique + "\n⚓ Herføl");
            scenario.onActivity(screen -> screen.onNewIntent(share));
            awaitEditor(scenario, unique + "\n⚓ Herføl");
            try (Journal journal = new Journal(context)) {
                assertEquals(1, journal.drafts().stream().filter(row -> journal.get(row.key()).text().contains(unique)).count());
            }
        }
    }

    private void awaitEditor(ActivityScenario<MainActivity> scenario, String expected) {
        long end = SystemClock.elapsedRealtime() + 10000;
        AtomicBoolean ready = new AtomicBoolean();
        do {
            scenario.onActivity(activity -> {
                EditText editor = activity.findViewById(R.id.editor);
                ready.set(editor.isEnabled() && editor.getText().toString().contains(expected));
            });
            if (ready.get()) return;
            SystemClock.sleep(25);
        } while (SystemClock.elapsedRealtime() < end);
        fail("Editor did not restore the expected draft");
    }
}
