package no.ogard.rista;

import java.net.URLDecoder;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.*;
import java.util.regex.*;

final class Markdown {
    static boolean note(String path) {
        String lower = path.toLowerCase(Locale.ROOT);
        return lower.endsWith(".md") || lower.endsWith(".markdown");
    }

    static int find(String source, String query, int from) {
        if (query.isEmpty()) return -1;
        Matcher match = Pattern.compile(query, Pattern.LITERAL | Pattern.CASE_INSENSITIVE | Pattern.UNICODE_CASE)
                .matcher(source);
        return match.find(Math.min(source.length(), Math.max(0, from))) || match.find(0) ? match.start() : -1;
    }

    private static final Pattern TASK = Pattern.compile(
            "^(?:[ \\t]*>)*[ \\t]*(?:[-*+]|[0-9]+[.)])\\s+\\[([ xX])]\\s+(.*)");
    private static final Pattern LINK = Pattern.compile(
            "\\[\\[([^\\]\\n|]+)(?:\\|[^\\]\\n]*)?]]|\\[[^\\]\\n]*]\\((?:<([^>]+)>|([^\\s)]+))(?:\\s+\"[^\"]*\")?\\)"
            + "|\\[[^\\]\\n]*]\\[([^\\]\\n]+)]");
    private static final Pattern REF = Pattern.compile("^\\s*\\[([^]]+)]:\\s*<?([^\\s>]+)");
    private static final Pattern INLINE = Pattern.compile("(\u0060+).*?\\1");
    private static final Pattern LINE = Pattern.compile("(?m)^.*$");

    record Task(int offset, boolean done, String label) {
        String replacement() { return done ? " " : "x"; }
    }

    static List<Task> tasks(String text) {
        List<Task> result = new ArrayList<>();
        scan(text, (line, offset) -> {
            Matcher m = TASK.matcher(line);
            if (m.matches()) result.add(new Task(offset + m.start(1), !m.group(1).equals(" "), m.group(2)));
        });
        return result;
    }

    private static void scan(String text, java.util.function.BiConsumer<String, Integer> visit) {
        boolean yaml = false;
        String fence = "";
        Matcher lines = LINE.matcher(text);
        while (lines.find()) {
            String line = lines.group(), trim = line.trim();
            if (lines.start() == 0 && (trim.equals("---") || trim.equals("\ufeff---"))) yaml = true;
            else if (yaml) {
                if (trim.equals("---") || trim.equals("...")) yaml = false;
            } else if (!fence.isEmpty()) {
                if (trim.startsWith(fence) && trim.replace(fence.substring(0, 1), "").isEmpty()) fence = "";
            } else if (trim.startsWith("\u0060\u0060\u0060") || trim.startsWith("~~~")) {
                int i = 3;
                while (i < trim.length() && trim.charAt(i) == trim.charAt(0)) i++;
                fence = trim.substring(0, i);
            } else visit.accept(line, lines.start());
        }
    }

    static List<Link> links(String text) {
        Map<String, String> refs = new HashMap<>();
        scan(text, (line, pos) -> {
            Matcher m = REF.matcher(line);
            if (m.find()) refs.put(m.group(1).toLowerCase(Locale.ROOT), m.group(2));
        });
        List<Link> result = new ArrayList<>();
        scan(text, (line, pos) -> {
            Matcher m = LINK.matcher(INLINE.matcher(line).replaceAll(""));
            while (m.find()) {
                String value = m.group(1) != null ? m.group(1) : m.group(2) != null ? m.group(2)
                        : m.group(3) != null ? m.group(3) : refs.get(m.group(4).toLowerCase(Locale.ROOT));
                if (value == null || value.contains(":") || value.startsWith("//")) continue;
                String[] parts = value.split("#", 2);
                try {
                    String path = m.group(1) != null ? parts[0] : URLDecoder.decode(parts[0].replace("+", "%2B"), "UTF-8");
                    result.add(new Link(path, parts.length > 1 ? parts[1] : "", m.group(1) != null));
                } catch (Exception ignored) { /* Leave malformed escapes untouched. */ }
            }
        });
        return result;
    }

    record Link(String path, String fragment, boolean wiki) {
        String resolve(String from, Collection<String> files) {
            if (path.isEmpty()) return from;
            if (path.contains("\0") || path.contains("\\") || path.contains(":")) return null;
            String target = path.startsWith("/") ? path.substring(1) : path;
            Path relative = Paths.get(from).resolveSibling(target).normalize();
            if (relative.isAbsolute() || relative.startsWith("..")) return null;
            if (wiki && !path.contains("/")) return uniqueBasename(files);
            String local = relative.toString();
            for (String name : wiki || path.startsWith("/") ? new String[]{target, local} : new String[]{local, target}) {
                if (files.contains(name)) return name;
                boolean shortName = files.contains(name + ".md");
                boolean longName = wiki && files.contains(name + ".markdown");
                if (shortName && longName) return null;
                if (shortName) return name + ".md";
                if (longName) return name + ".markdown";
            }
            return null;
        }

        private String uniqueBasename(Collection<String> files) {
            String unique = null;
            String md = path + ".md", markdown = path + ".markdown";
            for (String file : files) {
                String name = file.substring(file.lastIndexOf('/') + 1);
                if (name.equalsIgnoreCase(path) || name.equalsIgnoreCase(md) || name.equalsIgnoreCase(markdown)) {
                    if (unique != null) return null;
                    unique = file;
                }
            }
            return unique;
        }
    }
}
