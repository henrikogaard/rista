package no.ogard.rista;

import android.content.SharedPreferences;
import org.json.*;
import java.util.*;

record Portable(Map<String, Object> app, Map<String, Object> vault, List<String> skipped) {
    static final String SIZE = "editor_font_size", MODE = "appearance";
    static final List<String> MODES = Arrays.asList("system", "light", "dark");

    static Portable parse(String text) throws JSONException {
        JSONObject json = new JSONObject(text);
        if (!"rista-preferences".equals(json.opt("format")) || !Integer.valueOf(1).equals(json.opt("version")))
            throw new JSONException("Choose a Rísta preferences file in format version 1.");
        List<String> skipped = new ArrayList<>();
        return new Portable(fields(json, "app", skipped), fields(json, "vault", skipped), skipped);
    }

    private static Map<String, Object> fields(JSONObject json, String scope, List<String> skipped) {
        Map<String, Object> changes = new LinkedHashMap<>();
        JSONObject values = json.optJSONObject(scope);
        if (values == null) {
            if (json.has(scope)) skipped.add(scope);
            return changes;
        }
        for (Iterator<String> keys = values.keys(); keys.hasNext();) {
            String key = keys.next();
            Object v = values.opt(key);
            if ((MODE.equals(key) && MODES.contains(v))
                    || (SIZE.equals(key) && v instanceof Integer n && n >= 10 && n <= 28)) changes.put(key, v);
            else skipped.add(scope + "." + key);
        }
        return changes;
    }

    String preview(String target) {
        return "App defaults\n" + describe(app) + "\n\nVault overrides" +
                (target == null ? " (skipped)" : " for " + target) + "\n" + describe(vault)
                + "\n\nSkipped\n" + (skipped.isEmpty() ? "None" : String.join(", ", skipped))
                + "\n\nOther settings stay unchanged.";
    }

    private static String describe(Map<String, Object> values) {
        List<String> rows = new ArrayList<>();
        values.forEach((k,v) -> rows.add((MODE.equals(k) ? "Appearance" : "Editor size") + " → " + v));
        return rows.isEmpty() ? "No changes" : String.join("\n", rows);
    }

    static String prefix(String tree) { return tree.isEmpty() ? "" : tree + "|"; }

    void apply(SharedPreferences prefs, String target) {
        SharedPreferences.Editor edit = prefs.edit();
        app.forEach((key, value) -> edit.putString(key, value.toString()));
        if (!target.isEmpty()) vault.forEach((key, value) -> edit.putString(prefix(target) + key, value.toString()));
        edit.apply();
    }

    static String read(SharedPreferences prefs, String tree, String key) {
        return prefs.getString(prefix(tree) + key, prefs.getString(key, SIZE.equals(key) ? "17" : "system"));
    }

    static String export(SharedPreferences prefs, String tree) throws JSONException {
        JSONObject result = new JSONObject().put("format", "rista-preferences").put("version", 1)
                .put("platform", "android").put("app", new JSONObject().put(MODE, read(prefs, "", MODE))
                        .put(SIZE, Integer.parseInt(read(prefs, "", SIZE))));
        if (!tree.isEmpty()) {
            JSONObject vault = new JSONObject();
            for (String key : Arrays.asList(SIZE, MODE)) {
                String v = prefs.getString(prefix(tree) + key, null);
                if (v != null) vault.put(key, SIZE.equals(key) ? Integer.valueOf(v) : v);
            }
            if (vault.length() > 0) result.put("vault", vault);
        }
        return result.toString(2);
    }
}
