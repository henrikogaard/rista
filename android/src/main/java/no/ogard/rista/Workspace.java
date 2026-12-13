package no.ogard.rista;

import android.app.Activity;
import android.os.Build;
import android.text.*;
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
    final TextView heading, path, status, summary;
    final ListView list;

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
        heading = label("Rísta", 21, R.color.ink);
        heading.setMaxLines(1);
        bar(library, heading, button("Open", app::openMenu), button("More", app::settings));
        query = new EditText(app);
        query.setHint("Search vault");
        query.setSingleLine();
        query.setTextSize(16);
        query.setMinHeight(dp(48));
        query.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_SEARCH);
        query.setOnEditorActionListener((v, action, event) -> { app.search(); return true; });
        bar(library, query, button("Search", app::search));
        bar(library, null, button("Capture", app::capture), button("Today", app::today), button("Inbox", app::inbox));
        summary = label("Open a vault or capture a thought offline.", 14, R.color.subtle);
        library.addView(summary);
        list = new ListView(app);
        library.addView(list, new LinearLayout.LayoutParams(MATCH_PARENT, 0, 1));
        page = column();
        root.addView(page, new LinearLayout.LayoutParams(0, MATCH_PARENT, 1));
        path = label("Choose a note", 16, R.color.ink);
        bar(page, path, button("Save", app::save), button("Tools", app::tools));
        if (!wide) path.setOnClickListener(v -> app.back());
        editor = new EditText(app);
        editor.setId(R.id.editor);
        editor.setGravity(Gravity.TOP | Gravity.START);
        editor.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        editor.setHint("Write Markdown");
        editor.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        editor.setTextColor(app.getColor(R.color.ink));
        editor.setBackground(null);
        editor.setPadding(dp(18), dp(14), dp(18), dp(16));
        editor.setLineSpacing(0, 1.18f);
        editor.setSaveEnabled(false);
        page.addView(editor, new LinearLayout.LayoutParams(MATCH_PARENT, 0, 1));
        status = label("", 13, R.color.subtle);
        status.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        page.addView(status);
        show(false);
        app.setContentView(root);
    }

    void show(boolean editing) {
        library.setVisibility(!wide && editing ? View.GONE : View.VISIBLE);
        page.setVisibility(wide || editing ? View.VISIBLE : View.GONE);
        editor.setEnabled(editing);
    }

    void rows(List<String> names, IntConsumer selected) {
        list.setAdapter(new ArrayAdapter<>(host, android.R.layout.simple_list_item_1, names) {
            @Override public View getView(int position, View recycled, ViewGroup parent) {
                TextView row = (TextView) super.getView(position, recycled, parent);
                row.setTextSize(16);
                row.setTextColor(host.getColor(R.color.ink));
                row.setSingleLine(false);
                row.setMaxLines(3);
                row.setEllipsize(TextUtils.TruncateAt.END);
                row.setMinHeight(dp(52));
                row.setHeight(Math.max(dp(52), row.getLineHeight() * 3 + dp(8)));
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
        label.setPadding(dp(14), dp(8), dp(8), dp(8));
        label.setText(text);
        label.setMaxLines(2);
        label.setEllipsize(TextUtils.TruncateAt.END);
        return label;
    }

    private Button button(String name, Runnable action) {
        Button b = new Button(host, null, android.R.attr.borderlessButtonStyle);
        b.setAllCaps(false);
        b.setMinHeight(dp(48));
        b.setMinWidth(dp(48));
        b.setPadding(dp(4), dp(6), dp(4), dp(6));
        b.setText(name);
        b.setOnClickListener(v -> action.run());
        return b;
    }

    private void bar(LinearLayout parent, View title, Button... actions) {
        LinearLayout row = new LinearLayout(host);
        row.setGravity(Gravity.CENTER_VERTICAL);
        if (title != null) row.addView(title, new LinearLayout.LayoutParams(0, WRAP_CONTENT, 1));
        for (Button b : actions) row.addView(b, new LinearLayout.LayoutParams(0, WRAP_CONTENT, title == null ? 1 : .55f));
        parent.addView(row, MATCH_PARENT, WRAP_CONTENT);
        View border = new View(host);
        border.setBackgroundColor(host.getColor(R.color.line));
        parent.addView(border, MATCH_PARENT, 1);
    }
}
