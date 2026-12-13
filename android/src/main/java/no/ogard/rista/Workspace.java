package no.ogard.rista;

import android.app.Activity;
import android.graphics.Typeface;
import android.os.Build;
import android.text.*;
import android.text.style.*;
import android.view.*;
import android.widget.*;
import java.util.*;
import java.util.function.*;
import static android.view.ViewGroup.LayoutParams.*;

final class Workspace {
    final Activity host;
    final boolean wide;
    final LinearLayout root, library, page;
    final EditText query, editor;
    final TextView heading, status, summary;
    final ListView list;
    private final TextView path;
    private String currentPath;

    Workspace(MainActivity app) {
        host = app;
        wide = app.getResources().getConfiguration().screenWidthDp >= 720;
        root = column();
        root.setOrientation(LinearLayout.HORIZONTAL);
        if (Build.VERSION.SDK_INT >= 30) {
            app.getWindow().setDecorFitsSystemWindows(false);
            root.setOnApplyWindowInsetsListener((v, insets) -> {
                var edges = insets.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
                v.setPadding(edges.left, edges.top, edges.right, edges.bottom);
                return insets;
            });
        }
        library = column();
        library.setBackgroundColor(app.getColor(R.color.panel));
        root.addView(library, wide ? dp(304) : MATCH_PARENT, MATCH_PARENT);
        heading = label("Rísta", 20, R.color.ink);
        heading.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        bar(library, heading, button("Open", app::openMenu), button("More", app::settings));
        query = field("Search vault");
        query.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_SEARCH);
        query.setOnEditorActionListener((v, action, event) -> { app.search(); return true; });
        bar(library, query, button("Search", app::search));
        bar(library, null, button("Capture", app::capture), button("Today", app::today), button("Inbox", app::inbox));
        separator(library);
        summary = label("Open a vault or capture a thought offline.", 13, R.color.subtle);
        library.addView(summary);
        list = new ListView(app);
        list.setPadding(dp(8), 0, dp(8), 0);
        list.setDivider(null);
        list.setDrawSelectorOnTop(true);
        library.addView(list, new LinearLayout.LayoutParams(MATCH_PARENT, 0, 1));
        page = column();
        root.addView(page, new LinearLayout.LayoutParams(0, MATCH_PARENT, 1));
        int gutter = dp(wide ? 24 : 18);
        path = label("Choose a note", 16, R.color.ink);
        path.setPaddingRelative(gutter, dp(8), dp(8), dp(8));
        bar(page, path, button("Save", app::save), button("Tools", app::tools));
        separator(page);
        if (!wide) {
            path.setMinHeight(dp(48));
            path.setGravity(Gravity.CENTER_VERTICAL);
            path.setOnClickListener(v -> app.back());
        }
        editor = new EditText(app);
        editor.setId(R.id.editor);
        editor.setGravity(Gravity.TOP | Gravity.START);
        editor.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        editor.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        editor.setTextColor(app.getColor(R.color.ink));
        editor.setBackground(null);
        editor.setHintTextColor(app.getColor(R.color.subtle));
        editor.setPadding(gutter, dp(20), gutter, dp(16));
        editor.setLineSpacing(0, 1.25f);
        editor.setSaveEnabled(false);
        page.addView(editor, new LinearLayout.LayoutParams(MATCH_PARENT, 0, 1));
        status = label("", 13, R.color.subtle);
        status.setPaddingRelative(gutter, dp(8), gutter, dp(8));
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        page.addView(status);
        show(null, "");
        app.setContentView(root);
    }

    void show(Note note, String vault) {
        boolean editing = note != null;
        path.setText(editing ? noteTitle(note.path(), wide ? "" : "‹ ", true) : "Choose a note");
        path.setContentDescription(editing ? (wide ? "" : "Back to notes, ") + note.path() : null);
        currentPath = editing && note.tree().equals(vault) ? note.path() : null;
        list.invalidateViews();
        library.setVisibility(!wide && editing ? View.GONE : View.VISIBLE);
        page.setVisibility(wide || editing ? View.VISIBLE : View.GONE);
        editor.setHint(editing ? "Write Markdown" : null);
        editor.setEnabled(editing);
    }

    private CharSequence noteTitle(String name, String prefix, boolean current) {
        int slash = name.lastIndexOf('/');
        var title = new SpannableStringBuilder(prefix).append(name.substring(slash + 1));
        if (current) title.setSpan(new TypefaceSpan("sans-serif-medium"), 0,
                title.length(), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        if (slash > 0) {
            int start = title.length() + 1;
            title.append('\n').append(name, 0, slash);
            if (!prefix.isEmpty()) title.setSpan(
                    new LeadingMarginSpan.Standard(Math.round(path.getPaint().measureText(prefix))),
                    start, title.length(), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            title.setSpan(new RelativeSizeSpan(.85f), start, title.length(), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            title.setSpan(new ForegroundColorSpan(host.getColor(R.color.subtle)), start,
                    title.length(), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
        return title;
    }

    void rows(List<String> names, IntConsumer selected) {
        list.setAdapter(new ArrayAdapter<>(host, android.R.layout.simple_list_item_1, names) {
            @Override public View getView(int position, View recycled, ViewGroup parent) {
                TextView row = (TextView) super.getView(position, recycled, parent);
                String name = names.get(position);
                boolean current = name.equals(currentPath);
                String display = name.endsWith(".md") ? name.substring(0, name.length() - 3) : name;
                row.setText(noteTitle(display, "", current));
                row.setContentDescription(current ? "Current note, " + name : name);
                row.setBackgroundResource(current ? R.drawable.current_note : 0);
                row.setPaddingRelative(dp(8), dp(8), dp(8), dp(8));
                row.setTextSize(15);
                row.setTextColor(host.getColor(R.color.ink));
                row.setSingleLine(false);
                row.setMaxLines(3);
                row.setEllipsize(TextUtils.TruncateAt.END);
                row.setMinHeight(dp(48));
                return row;
            }
        });
        list.setOnItemClickListener((v, item, i, id) -> selected.accept(i));
    }

    int dp(int n) { return Math.round(n * host.getResources().getDisplayMetrics().density); }

    private LinearLayout column() {
        LinearLayout col = new LinearLayout(host);
        col.setOrientation(LinearLayout.VERTICAL);
        return col;
    }

    private TextView label(String text, int size, int color) {
        TextView label = new TextView(host);
        label.setTextSize(size);
        label.setTextColor(host.getColor(color));
        label.setPaddingRelative(dp(16), dp(8), dp(8), dp(8));
        label.setText(text);
        label.setMaxLines(2);
        label.setEllipsize(TextUtils.TruncateAt.END);
        return label;
    }

    EditText field(String hint) {
        EditText input = new EditText(host);
        input.setHint(hint);
        input.setSingleLine();
        input.setTextSize(15);
        input.setTextColor(host.getColor(R.color.ink));
        input.setHintTextColor(host.getColor(R.color.subtle));
        input.setBackgroundResource(R.drawable.text_field);
        input.setPaddingRelative(dp(12), dp(8), dp(12), dp(8));
        input.setMinHeight(dp(48));
        return input;
    }

    private Button button(String name, Runnable action) {
        Button b = new Button(host, null, android.R.attr.borderlessButtonStyle);
        b.setAllCaps(false);
        b.setTextColor(host.getColor(R.color.ink));
        b.setLetterSpacing(0);
        b.setMinHeight(dp(48));
        b.setMinWidth(dp(48));
        b.setMinimumWidth(dp(48));
        b.setPadding(dp(10), dp(6), dp(10), dp(6));
        b.setText(name);
        b.setOnClickListener(v -> action.run());
        return b;
    }

    private void bar(LinearLayout parent, View title, Button... actions) {
        LinearLayout row = new LinearLayout(host);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPaddingRelative(title instanceof EditText ? dp(16) : 0, 0, dp(6), 0);
        if (title != null) row.addView(title, new LinearLayout.LayoutParams(0, WRAP_CONTENT, 1));
        for (Button b : actions) row.addView(b, title == null
                ? new LinearLayout.LayoutParams(0, WRAP_CONTENT, 1)
                : new LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT));
        parent.addView(row, MATCH_PARENT, WRAP_CONTENT);
    }

    private void separator(LinearLayout parent) {
        View border = new View(host);
        border.setBackgroundColor(host.getColor(R.color.line));
        parent.addView(border, MATCH_PARENT, 1);
    }
}
