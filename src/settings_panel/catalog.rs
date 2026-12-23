//! One set of destinations for the settings window and command palette.
use super::{hotkeys, CommandSpec, Kbd, Keystroke, Language, Settings};
use crate::scoped_preferences::FIELDS;

// Keep each label, search terms and the precise fields Reset owns together.
// Actions such as opening the extensions folder have no fields to reset.
macro_rules! catalog {
    ($( $group:ident ($en:literal, $nb:literal) {
        $( $id:ident ($name:literal, $norwegian:literal, $keywords:literal) [$($field:ident),*]; )+
    })+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Category { $($group,)+ }
        impl Category {
            pub(super) const ALL: &'static [Self] = &[$(Self::$group,)+];
            pub(crate) fn label(self, language: Language) -> &'static str {
                match self { $(Self::$group => language.text($en, $nb),)+ }
            }
        }

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Setting { $($( $id, )+)+ }
        impl Setting {
            pub(super) const ALL: &'static [Self] = &[$($(Self::$id,)+)+];
            pub(super) fn category(self) -> Category {
                match self { $($(Self::$id => Category::$group,)+)+ }
            }
            pub(super) fn label(self, language: Language) -> &'static str {
                match self { $($(Self::$id => language.text($name, $norwegian),)+)+ }
            }
            fn keywords(self) -> &'static str {
                match self { $($(Self::$id => concat!($keywords, $(" ", stringify!($field)),*),)+)+ }
            }
            pub(super) fn fields(self) -> &'static [&'static str] {
                match self { $($(Self::$id => &[$(stringify!($field)),*],)+)+ }
            }
            pub(super) fn reset(self, settings: &mut Settings) {
                let defaults = Settings::default();
                match self { $($(Self::$id => { $(settings.$field = defaults.$field;)* },)+)+ }
            }
            pub(super) fn is_default(self, settings: &Settings, defaults: &Settings) -> bool {
                match self { $($(Self::$id => true $(&& settings.$field == defaults.$field)*,)+)+ }
            }
        }
    };
}

catalog! {
    General("General", "Generelt") {
        Language("Navigation language", "Navigasjonsspråk", "english norsk bokmål språk interface") [language];
        Transfer("Transfer preferences", "Overfør innstillinger", "export import profile backup move another mac file eksport import sikkerhetskopi flytt fil") [];
        Config("Open settings folder", "Åpne innstillingsmappen", "settings.json config JSON preferences innstillinger advanced avansert") [];
        Vault("Vault preferences", "Hvelvinnstillinger", "vault settings hvelv innstillinger app defaults note style standardvalg notatstil overrides egne valg") [];
    }
    Appearance("Appearance", "Utseende") {
        Mode("Appearance", "Utseende", "light dark system lys mørk theme tema") [appearance];
        Dark("Dark palette", "Mørk palett", "theme colours colors natt tema farger") [dark_theme];
        Light("Light palette", "Lys palett", "theme colours colors dag tema farger") [light_theme];
        Gallery("Theme gallery", "Temagalleri", "browse themes tema galleri install themes installer tema") [];
        Themes("Your own palette", "Egen palett", "create theme lag tema edit colours colors rediger farger edit colors custom reload themes last inn temaer på nytt") [];
    }
    Typography("Typography", "Typografi") {
        Font("Source font", "Skrifttype i kildevisning", "editor font typeface tekst skrift") [editor_font_family];
        NoteSize("Note text size", "Tekststørrelse i notater", "editor font size zoom skriftstørrelse tekststørrelse") [editor_font_size];
        UiSize("Interface size", "Størrelse på grensesnitt", "ui size text font size skriftstørrelse") [ui_font_size];
        WritingTypography("Writing typography", "Skrift og sideoppsett", "font layout spacing line height linjeavstand brødtekst") [];
    }
    Editor("Editor", "Redigering") {
        Wrap("Soft wrap", "Tekstbryting", "word wrap line wrap long lines linjebryting bryt linjer") [soft_wrap];
        Lines("Line numbers", "Linjenumre", "gutter lines linjenummer") [show_line_numbers];
        Tabs("Tab size", "Tabulatorbredde", "indent spaces innrykk mellomrom") [tab_size];
        View("View mode", "Visningsmodus", "default view standardvisning active pane aktiv rute live source split preview direkte kilde delt forhåndsvisning") [view_mode];
        Properties("Properties", "Egenskaper", "this window dette vinduet workspace window arbeidsvinduet frontmatter metadata expanded collapsed hidden utvidet sammenfoldet skjult") [properties_visibility];
        Vim("Vim mode", "Vim-modus", "modal vi") [vim_mode];
        Extract("After extracting text", "Etter uttrekk av tekst", "extract link embed nothing lenke bygg inn ingenting") [extract_behavior];
        Spelling("Spell checking", "Stavekontroll", "spellcheck system languages choose custom dictionary spelling velg språk ordbok rettskriving systemspråk") [spellcheck_enabled, spellcheck_languages];
    }
    Workspace("Workspace", "Arbeidsområde") {
        Density("Workspace density", "Tetthet i arbeidsområdet", "spacing compact comfortable spacious avstand kompakt behagelig romslig") [density];
        Colors("Graph colours", "Graffarger", "colors folder tag mappe tagg farger graf") [graph_colors];
        Depth("Local graph depth", "Dybde i lokal graf", "graph graf local depth lokal dybde") [local_graph_depth];
        Shown("Graph shows", "Grafen viser", "graph graf filter hide show orphans unresolved attachments images skjul vis uten lenker bilder vedlegg") [graph_hidden];
        Presets("Workspace presets", "Forhåndsvalg for arbeidsområdet", "preset layout writer knowledge journal projects developer skriving kunnskap dagbok prosjekter utvikling oppsett") [];
        Layouts("Saved layouts", "Lagrede oppsett", "save load rename delete workspace layout tabs windows lagre last arbeidsoppsett faner") [];
    }
    Panels("Panels", "Paneler") {
        Panels("Arrange panels", "Ordne paneler", "sidebar inspector navigation pinned notes calendar outline backlinks tags properties folder icons colours colors width density order sidepanel inspektør navigasjon festet kalender disposisjon tilbakelenker mappeikoner mappefarger bredde rekkefølge") [];
    }
    Toolbars("Toolbars and status bar", "Verktøylinjer og statuslinje") {
        Toolbars("Toolbars and status bar", "Verktøylinjer og statuslinje", "developer tools agent terminal toolbar hide pin order buttons shortcuts status bar reading time words characters selection writing goals zen skrivemål øktmål tegn markering backlinks properties modes width utviklerverktøy verktøylinje skjul fest rekkefølge knapper lesetid ord tilbakelenker egenskaper moduser lesebredde") [];
    }
    Files("Files and attachments", "Filer og vedlegg") {
        OtherFiles("Show non-Markdown files", "Vis andre filer enn Markdown", "all files attachments bilder vedlegg") [show_other_files];
        Attachments("Attachment folder", "Vedleggsmappe", "images files pictures bilder vedlegg") [attachments_dir];
    }
    Notes("Daily notes and templates", "Dagsnotater og maler") {
        Templates("Template folder", "Malmappe", "templates maler") [templates_dir];
        DailyFolder("Daily note folder", "Mappe for dagsnotater", "journal dagbok") [daily_dir];
        DailyFormat("Daily note format", "Format for dagsnotater", "date today dato i dag") [daily_format];
        UniqueFolder("Unique note folder", "Mappe for unike notater", "zettelkasten") [unique_note_dir];
        UniqueFormat("Unique note format", "Format for unike notater", "zettelkasten") [unique_note_format];
        Week("Weekly note folder · format", "Ukesnotat · mappe og format", "periodic week uke") [weekly_dir, weekly_format];
        Month("Monthly note folder · format", "Månedsnotat · mappe og format", "periodic month måned") [monthly_dir, monthly_format];
        Quarter("Quarterly note folder · format", "Kvartalsnotat · mappe og format", "periodic quarter kvartal") [quarterly_dir, quarterly_format];
        Year("Yearly note folder · format", "Årsnotat · mappe og format", "periodic year år") [yearly_dir, yearly_format];
    }
    Shortcuts("Keyboard shortcuts", "Tastatursnarveier") {
        Hotkeys("Keyboard shortcuts", "Tastatursnarveier", "hotkeys keymap bindings snarveier hurtigtaster spill inn record") [];
    }
    Extensions("Extensions", "Utvidelser") {
        PluginAccess("Plugins", "Programtillegg", "manage plugins review access permissions api administrer utvidelser tilgang tillatelser") [];
        Plugins("Open extensions folder", "Åpne utvidelsesmappen", "tools plugins JSON verktøy programtillegg") [];
        Directory("Plugin directory", "Utvidelseskatalog", "catalog install browse previous versions katalog installer tidligere versjoner") [];
        Snippets("Style snippets", "Stilutdrag", "cssclasses css styles JSON stiler") [enabled_style_snippets];
    }
    Terminal("Agents and terminal", "Agenter og terminal") {
        Agents("Agent setup", "Agentoppsett", "acp adapter preset configuration oppsett") [];
        TerminalFont("Terminal font", "Skrifttype i terminalen", "monospace skrifttype") [terminal_font];
        TerminalSize("Terminal font size", "Skriftstørrelse i terminalen", "text size font size tekststørrelse") [terminal_font_size];
        Shell("Shell", "Kommandotolk", "zsh bash powershell shell") [terminal_shell];
    }
}

/// The Extensions page keeps one kind of extension on each tab.
const EXTENSION_TABS: [(Setting, &str, &str); 3] = [
    (Setting::PluginAccess, "Plugins", "Programtillegg"),
    (Setting::Directory, "Directory", "Katalog"),
    (Setting::Snippets, "Snippets", "Stilutdrag"),
];

/// The tabs this profile has. One tab alone needs no tab bar.
pub(super) fn extension_tabs(settings: &Settings) -> Vec<(Setting, &'static str, &'static str)> {
    EXTENSION_TABS
        .into_iter()
        .filter(|(id, ..)| Target::Setting(*id).available(settings))
        .collect()
}

/// The tab a setting of the Extensions page sits on.
pub(super) fn extension_tab(id: Setting) -> Setting {
    match id {
        Setting::Plugins => Setting::PluginAccess,
        other => other,
    }
}

impl Category {
    /// Where a link to this page lands. Extensions opens on its first tab,
    /// so the one preference a vault keeps there is named instead.
    pub(crate) fn link(self) -> Target {
        match self {
            Self::Extensions => Target::Setting(Setting::Snippets),
            page => Target::Category(page),
        }
    }
}

/// The page a vault preference is changed on. `None` when a menu, a
/// command or a folder sets it, so there is no page to send anyone to.
pub(crate) fn field_page(key: &str) -> Option<Category> {
    match key {
        // The writing page keeps these. The catalog lists that page as one row.
        "typography" | "column_width" | "readable_width" => Some(Category::Typography),
        _ => Setting::ALL
            .iter()
            .find(|setting| setting.fields().contains(&key))
            .map(|setting| setting.category()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scope {
    Selected,
    App,
    Vault,
    Window,
    Pane,
}

impl Scope {
    pub(super) fn label(self, language: Language, editing_vault: bool) -> &'static str {
        match self {
            Self::Selected if editing_vault => language.text("This vault", "Dette hvelvet"),
            Self::Selected => language.text("App defaults", "Standardvalg"),
            Self::App => language.text("All vaults", "Alle hvelv"),
            Self::Vault => language.text("This vault", "Dette hvelvet"),
            Self::Window => language.text("Workspace window", "Arbeidsvinduet"),
            Self::Pane => language.text("Active pane", "Aktiv rute"),
        }
    }
}

impl Setting {
    pub(super) fn scope(self) -> Scope {
        let fields = self.fields();
        match self {
            Self::View => Scope::Pane,
            // Properties is part of the live window layout even when remembered for a vault.
            Self::Properties | Self::Toolbars | Self::Panels => Scope::Window,
            // Kept for the open vault whichever way the selector points.
            Self::Presets | Self::PluginAccess | Self::Directory => Scope::Vault,
            // These destinations follow the selector but manage their own fields.
            Self::Vault
            | Self::WritingTypography
            | Self::Gallery
            | Self::Themes
            | Self::Hotkeys => Scope::Selected,
            _ if FIELDS.iter().any(|(key, ..)| fields.contains(key)) => Scope::Selected,
            _ => Scope::App,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Target {
    Category(Category),
    Setting(Setting),
    Shortcut(CommandSpec),
}

impl PartialEq for Target {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Category(a), Self::Category(b)) => a == b,
            (Self::Setting(a), Self::Setting(b)) => a == b,
            (Self::Shortcut(a), Self::Shortcut(b)) => a.id == b.id,
            _ => false,
        }
    }
}

impl Target {
    pub(crate) const TEMPLATES: Self = Self::Setting(Setting::Templates);
    pub(crate) const TYPOGRAPHY: Self = Self::Category(Category::Typography);
    pub(crate) const PANELS: Self = Self::Category(Category::Panels);
    pub(crate) const PRESETS: Self = Self::Setting(Setting::Presets);
    pub(crate) const LAYOUTS: Self = Self::Setting(Setting::Layouts);
    pub(crate) const TRANSFER: Self = Self::Setting(Setting::Transfer);
    pub(crate) const EXTENSIONS: Self = Self::Category(Category::Extensions);
    pub(crate) const GALLERY: Self = Self::Setting(Setting::Gallery);

    pub(crate) fn available(self, settings: &Settings) -> bool {
        let layout = &settings.toolbar_layout;
        match self {
            Self::Shortcut(spec) => layout.allows_command(spec.id),
            Self::Setting(Setting::Plugins | Setting::PluginAccess | Setting::Directory) => {
                layout.show_developer_tools
            }
            _ => self.category() != Category::Terminal || layout.show_developer_tools,
        }
    }

    pub(super) fn category(self) -> Category {
        match self {
            Self::Category(category) => category,
            Self::Setting(id) => id.category(),
            Self::Shortcut(_) => Category::Shortcuts,
        }
    }

    pub(super) fn label(self, language: Language) -> &'static str {
        match self {
            Self::Category(category) => category.label(language),
            Self::Setting(id) => id.label(language),
            Self::Shortcut(spec) => spec.label(language),
        }
    }

    pub(super) fn shows(self, id: Setting) -> bool {
        match self {
            Self::Category(category) => category == id.category(),
            Self::Setting(selected) => selected == id,
            Self::Shortcut(_) => id == Setting::Hotkeys,
        }
    }

    pub(super) fn controls(self, settings: &Settings) -> impl Iterator<Item = Setting> + '_ {
        Setting::ALL
            .iter()
            .copied()
            .filter(move |&id| self.shows(id) && Self::Setting(id).available(settings))
    }

    pub(super) fn has_scope_selector(self, settings: &Settings) -> bool {
        self.controls(settings)
            .any(|id| id.scope() == Scope::Selected)
    }
}

pub(crate) struct Entry {
    pub target: Target,
    pub title: String,
    pub keywords: String,
}

impl Entry {
    pub(super) fn matches(&self, query: &str) -> bool {
        query
            .split_whitespace()
            .all(|word| self.keywords.contains(word))
    }
}

pub(super) fn search(index: &[Entry], query: &str) -> Vec<Target> {
    let query = query.trim().to_lowercase();
    let mut matches: Vec<_> = index
        .iter()
        .filter(|entry| entry.matches(&query))
        .map(|entry| entry.target)
        .collect();
    // Keep keyboard traversal in display order. Within each group, a label
    // prefix (e.g. Line numbers) outranks a keyword (Soft wrap's "long lines").
    matches.sort_by_cached_key(|target| {
        let prefix = [Language::English, Language::Norwegian]
            .iter()
            .any(|&language| target.label(language).to_lowercase().starts_with(&query));
        (matches!(target, Target::Shortcut(_)), !prefix)
    });
    matches
}

pub(crate) fn key_label(shortcut: &str) -> String {
    shortcut
        .split_whitespace()
        .map(|key| {
            Keystroke::parse(key)
                .map(|key| Kbd::format(&key))
                .unwrap_or_else(|_| key.to_string())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn shortcut_terms(spec: CommandSpec, shortcut: Option<String>) -> String {
    let shortcut = shortcut.unwrap_or_default();
    // Record writes e.g. "alt-cmd-9". Retain that spelling and include
    // Command-first notation, including for each stroke in a chord.
    let keys = shortcut
        .replace(
            "secondary-",
            if cfg!(target_os = "macos") {
                "cmd-"
            } else {
                "ctrl-"
            },
        )
        .split_whitespace()
        .map(|stroke| match stroke.split_once("cmd-") {
            Some((modifiers, key)) => format!("cmd-{modifiers}{key}"),
            None => stroke.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ");
    let symbols = keys
        .replace("cmd-", "⌘")
        .replace("alt-", "⌥")
        .replace("shift-", "⇧")
        .replace("ctrl-", "⌃");
    format!(
        "{} {} {} {} {} {}",
        spec.id,
        key_label(&shortcut),
        shortcut,
        keys,
        keys.replace('-', "+"),
        symbols
    )
}

pub(super) fn shortcut_matches(spec: CommandSpec, query: &str, shortcut: Option<String>) -> bool {
    let terms = format!(
        "{} {} {}",
        spec.english,
        spec.norwegian,
        shortcut_terms(spec, shortcut)
    )
    .to_lowercase();
    query.split_whitespace().all(|word| terms.contains(word))
}

pub(crate) fn entries(language: Language, shortcut: impl Fn(&str) -> Option<String>) -> Vec<Entry> {
    Setting::ALL
        .iter()
        .copied()
        .map(Target::Setting)
        .chain(hotkeys::commands().into_iter().map(Target::Shortcut))
        .map(|target| {
            let category = target.category();
            let label = target.label(language);
            let group = category.label(language);
            let title = if group == label {
                label.to_string()
            } else {
                format!("{group} · {label}")
            };
            let extra = match target {
                Target::Setting(id) => id.keywords().to_string(),
                Target::Shortcut(spec) => shortcut_terms(spec, shortcut(spec.id)),
                Target::Category(_) => unreachable!(),
            };
            let keywords = format!(
                "{} {} {} {} {extra}",
                target.label(Language::English),
                target.label(Language::Norwegian),
                category.label(Language::English),
                category.label(Language::Norwegian)
            )
            .to_lowercase();
            Entry {
                target,
                title,
                keywords,
            }
        })
        .collect()
}

impl Setting {
    pub(super) fn default_label(self, defaults: &Settings, language: Language) -> Option<String> {
        let toggle = |on| {
            if on {
                language.text("On", "På")
            } else {
                language.text("Off", "Av")
            }
        };
        let root = language.text("Vault root", "Hvelvrot");
        Some(match self {
            Self::Language => "English".into(),
            Self::Mode => language.text("Dark", "Mørk").into(),
            Self::Dark => defaults.dark_theme.clone(),
            Self::Light => defaults.light_theme.clone(),
            Self::Font => defaults.editor_font_family.clone(),
            Self::NoteSize => format!("{} px", defaults.editor_font_size),
            Self::UiSize => format!("{} px", defaults.ui_font_size),
            Self::View => language.text("Live", "Direkte").into(),
            Self::Wrap => toggle(defaults.soft_wrap).into(),
            Self::Vim => toggle(defaults.vim_mode).into(),
            Self::Properties => language.text("Collapsed", "Sammenfoldet").into(),
            Self::Lines => toggle(defaults.show_line_numbers).into(),
            Self::Tabs => defaults.tab_size.to_string(),
            Self::Extract => language.text("Link", "Lenke").into(),
            Self::Spelling => format!(
                "{} · {}",
                toggle(defaults.spellcheck_enabled),
                language.text("System languages", "Systemspråk")
            ),
            Self::Density => language.text("Compact", "Kompakt").into(),
            Self::Colors | Self::Snippets => toggle(false).into(),
            Self::Depth => defaults.local_graph_depth.to_string(),
            Self::Shown => language.text("Everything", "Alt").into(),
            Self::OtherFiles => toggle(defaults.show_other_files).into(),
            Self::Attachments => defaults.attachments_dir.clone(),
            Self::Templates => defaults.templates_dir.clone(),
            Self::DailyFolder | Self::UniqueFolder => root.into(),
            Self::DailyFormat => defaults.daily_format.clone(),
            Self::UniqueFormat => defaults.unique_note_format.clone(),
            Self::Week => format!("{root} · {}", defaults.weekly_format),
            Self::Month => format!("{root} · {}", defaults.monthly_format),
            Self::Quarter => format!("{root} · {}", defaults.quarterly_format),
            Self::Year => format!("{root} · {}", defaults.yearly_format),
            Self::TerminalFont => defaults.terminal_font.clone(),
            Self::TerminalSize => format!("{} px", defaults.terminal_font_size),
            Self::Shell => super::DEFAULT_SHELL.into(),
            Self::Toolbars
            | Self::Hotkeys
            | Self::Vault
            | Self::Gallery
            | Self::WritingTypography
            | Self::Plugins
            | Self::PluginAccess
            | Self::Directory
            | Self::Transfer
            | Self::Presets
            | Self::Layouts
            | Self::Panels
            | Self::Themes
            | Self::Config
            | Self::Agents => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vault_preference_names_the_page_that_changes_it() {
        let without: Vec<&str> = FIELDS
            .iter()
            .map(|field| field.0)
            .filter(|key| field_page(key).is_none())
            .collect();
        // Menus, commands and folders set these. No page is promised for them.
        assert_eq!(
            without,
            [
                "focus_dimming",
                "focus_mode",
                "typewriter_mode",
                "preview_follows_source",
                "tree_sort",
                "folder_file_list",
                "link_format",
                "user_ignore_filters",
                "folder_templates",
                "period_templates",
            ]
        );
        assert_eq!(field_page("dark_theme"), Some(Category::Appearance));
        assert_eq!(field_page("readable_width"), Some(Category::Typography));
        assert_eq!(field_page("weekly_format"), Some(Category::Notes));
        assert_eq!(field_page("no_such_field"), None);
        // Snippets sit on the last tab of Extensions, so the link names them.
        assert!(Category::Extensions.link() == Target::Setting(Setting::Snippets));
        assert!(Category::Editor.link() == Target::Category(Category::Editor));
    }

    #[test]
    fn a_preference_has_one_name_on_every_page() {
        for setting in Setting::ALL {
            let [key] = setting.fields() else { continue };
            let Some((_, en, nb)) = FIELDS.iter().find(|field| field.0 == *key) else {
                continue;
            };
            assert_eq!(*en, setting.label(Language::English));
            assert_eq!(*nb, setting.label(Language::Norwegian));
        }
        // So have the sidebar and the densities, which other pages draw too.
        for page in [
            include_str!("../preset_picker.rs"),
            include_str!("../panel_navigation.rs"),
        ] {
            assert!(!page.contains("idefelt") && !page.contains("Komfortabel"));
        }
    }

    #[test]
    fn editor_groups_follow_the_scope_of_each_setting_and_direct_result() {
        let settings = Settings::default();
        let editor = Target::Category(Category::Editor);
        let expected = [
            (Setting::Wrap, Scope::Selected),
            (Setting::Lines, Scope::Selected),
            (Setting::Tabs, Scope::Selected),
            (Setting::View, Scope::Pane),
            (Setting::Properties, Scope::Window),
            (Setting::Vim, Scope::App),
            (Setting::Extract, Scope::App),
            (Setting::Spelling, Scope::App),
        ];
        assert_eq!(
            editor
                .controls(&settings)
                .map(|id| (id, id.scope()))
                .collect::<Vec<_>>(),
            expected
        );
        assert!(editor.has_scope_selector(&settings));
        for (id, scope) in expected {
            let target = Target::Setting(id);
            assert!(target.controls(&settings).eq([id]));
            assert_eq!(
                target.has_scope_selector(&settings),
                scope == Scope::Selected
            );
        }
    }

    #[test]
    fn scope_selector_follows_available_destinations_and_shortcut_editors() {
        let settings = Settings::default();
        for id in [
            Setting::Language,
            Setting::Toolbars,
            Setting::TerminalFont,
            Setting::Config,
        ] {
            assert!(!Target::Setting(id).has_scope_selector(&settings));
        }
        for id in [
            Setting::WritingTypography,
            Setting::Gallery,
            Setting::Snippets,
            Setting::Week,
        ] {
            assert!(Target::Setting(id).has_scope_selector(&settings));
        }
        let shortcut = Target::Shortcut(hotkeys::command("open_settings").unwrap());
        assert!(shortcut.has_scope_selector(&settings));
        assert!(shortcut.controls(&settings).eq([Setting::Hotkeys]));
    }

    #[test]
    fn writing_hides_developer_destinations_but_keeps_the_bilingual_restore_control() {
        let settings = Settings {
            toolbar_layout: crate::toolbar_layout::ToolbarLayout::writing(),
            ..Settings::default()
        };
        let mut index = entries(Language::English, |_| None);
        index.retain(|e| e.target.available(&settings));
        for term in ["agent", "terminal", "utviklerverktøy"] {
            assert!(matches!(
                search(&index, term).as_slice(),
                [Target::Setting(Setting::Toolbars)]
            ));
        }
        assert!(search(&index, "open_tools").is_empty());
    }

    #[test]
    fn all_categories_have_controls_and_bilingual_search() {
        assert_eq!(Category::ALL.len(), 12);
        for &category in Category::ALL {
            assert!(Setting::ALL.iter().any(|id| id.category() == category));
        }
        let index = entries(Language::English, |_| None);
        for &id in Setting::ALL {
            for language in [Language::English, Language::Norwegian] {
                assert!(index.iter().any(|entry| {
                    matches!(entry.target, Target::Setting(found) if found == id)
                        && entry.matches(&id.label(language).to_lowercase())
                }));
            }
        }
        assert!(index.iter().any(|entry| {
            matches!(entry.target, Target::Setting(Setting::Wrap))
                && entry.matches("editor wrap")
                && entry.matches("tekstbryting")
        }));
        assert!(!index.iter().any(|entry| entry.matches("zzzzzzzz")));
    }

    #[test]
    fn control_names_come_before_related_keywords_in_either_language() {
        let index = entries(Language::Norwegian, |_| None);
        for (query, expected) in [
            ("default view", Setting::View),
            ("standardvisning", Setting::View),
            ("LINE", Setting::Lines),
            ("Linjenumre", Setting::Lines),
            ("Edit colours", Setting::Themes),
            ("rediger farger", Setting::Themes),
            ("System languages", Setting::Spelling),
            ("Choose languages", Setting::Spelling),
            ("Systemspråk", Setting::Spelling),
            ("Velg språk", Setting::Spelling),
        ] {
            assert!(
                matches!(search(&index, query).first(), Some(Target::Setting(id)) if *id == expected),
                "{query}"
            );
        }
    }

    #[test]
    fn mixed_search_keeps_setting_matches_together_before_shortcut_editors() {
        let index = entries(Language::Norwegian, |_| None);
        for query in ["theme", "tema"] {
            let found = search(&index, query);
            let split = found
                .iter()
                .position(|target| matches!(target, Target::Shortcut(_)))
                .unwrap();
            assert!(found[..split]
                .iter()
                .any(|target| matches!(target, Target::Setting(Setting::Dark))));
            assert!(found[split..]
                .iter()
                .all(|target| matches!(target, Target::Shortcut(_))));
            assert!(found[split..].iter().any(
                |target| matches!(target, Target::Shortcut(spec) if spec.id == "theme_gallery")
            ));
        }
    }

    #[test]
    fn panels_rank_ahead_of_their_shortcut_editors_in_both_languages() {
        let index = entries(Language::English, |_| None);
        for (id, category) in [
            (Setting::Vault, Category::General),
            (Setting::Gallery, Category::Appearance),
            (Setting::WritingTypography, Category::Typography),
        ] {
            assert!(Target::Category(category).shows(id));
            for language in [Language::English, Language::Norwegian] {
                let query = id.label(language);
                assert!(
                    matches!(search(&index, query).first(), Some(Target::Setting(found)) if *found == id),
                    "{query}"
                );
                assert!(id.default_label(&Settings::default(), language).is_none());
            }
        }
    }

    #[test]
    fn find_remapped_shortcut_by_name_id_or_keys_without_running_it() {
        let index = entries(Language::Norwegian, |id| {
            (id == "open_settings").then(|| "cmd-alt-9".into())
        });
        let item = index.iter().find(|item| item.matches("cmd-alt-9")).unwrap();
        assert!(matches!(item.target, Target::Shortcut(spec) if spec.id == "open_settings"));
        for term in [
            "settings",
            "innstillinger",
            "open_settings",
            "⌘⌥9",
            "cmd+alt+9",
        ] {
            assert!(item.matches(term), "{}", term);
        }
    }

    #[test]
    fn native_shortcut_search_uses_the_active_platform_modifier() {
        let spec = hotkeys::command("open_project_search").unwrap();
        let modifier = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        for key in [format!("{modifier}-shift-f"), format!("{modifier}+shift+f")] {
            assert!(
                shortcut_matches(spec, &key, spec.default.map(str::to_owned)),
                "{key}"
            );
        }
    }

    #[test]
    fn recorded_bindings_also_match_command_first_notation() {
        let spec = hotkeys::command("open_project_search").unwrap();
        for term in ["alt-cmd-9", "cmd-alt-9", "cmd+alt+9", "⌘⌥9"] {
            assert!(
                shortcut_matches(spec, term, Some("alt-cmd-9".into())),
                "{term}"
            );
        }
    }

    #[test]
    fn reset_preserves_unrelated_settings_in_upgraded_profiles() {
        let mut settings: Settings = serde_json::from_str(
            r#"{"editor_font_size":22,"daily_format":"DD.MM","language":"norwegian"}"#,
        )
        .unwrap();
        Setting::NoteSize.reset(&mut settings);
        assert_eq!(
            settings.editor_font_size,
            Settings::default().editor_font_size
        );
        assert_eq!(settings.daily_format, "DD.MM");
        assert_eq!(settings.language, Language::Norwegian);
    }

    #[test]
    fn former_dialogs_are_pages_with_a_place_a_scope_and_bilingual_search() {
        let settings = Settings::default();
        for (id, category, scope) in [
            (Setting::Transfer, Category::General, Scope::App),
            (Setting::Config, Category::General, Scope::App),
            (Setting::Presets, Category::Workspace, Scope::Vault),
            (Setting::Layouts, Category::Workspace, Scope::App),
            (Setting::Panels, Category::Panels, Scope::Window),
            (Setting::PluginAccess, Category::Extensions, Scope::Vault),
            (Setting::Directory, Category::Extensions, Scope::Vault),
        ] {
            assert_eq!(id.category(), category, "{id:?}");
            assert_eq!(id.scope(), scope, "{id:?}");
            assert!(id.fields().is_empty(), "{id:?}");
            assert!(Target::Setting(id).available(&settings), "{id:?}");
            assert!(!Target::Setting(id).has_scope_selector(&settings), "{id:?}");
            for language in [Language::English, Language::Norwegian] {
                assert!(id.default_label(&settings, language).is_none(), "{id:?}");
            }
        }
        let index = entries(Language::English, |_| None);
        for (query, expected) in [
            ("arrange panels", Setting::Panels),
            ("ordne paneler", Setting::Panels),
            ("transfer preferences", Setting::Transfer),
            ("overfør innstillinger", Setting::Transfer),
            ("workspace presets", Setting::Presets),
            ("forhåndsvalg", Setting::Presets),
            ("saved layouts", Setting::Layouts),
            ("lagrede oppsett", Setting::Layouts),
            ("plugin directory", Setting::Directory),
            ("utvidelseskatalog", Setting::Directory),
            ("manage plugins", Setting::PluginAccess),
            ("administrer utvidelser", Setting::PluginAccess),
            ("settings.json", Setting::Config),
        ] {
            assert!(
                matches!(search(&index, query).first(), Some(Target::Setting(id)) if *id == expected),
                "{query}"
            );
        }
    }

    #[test]
    fn commands_open_the_page_that_replaced_their_dialog() {
        let settings = Settings::default();
        for (target, shown) in [
            (Target::PANELS, Setting::Panels),
            (Target::PRESETS, Setting::Presets),
            (Target::LAYOUTS, Setting::Layouts),
            (Target::TRANSFER, Setting::Transfer),
            (Target::TYPOGRAPHY, Setting::WritingTypography),
            (Target::EXTENSIONS, Setting::PluginAccess),
            (Target::TEMPLATES, Setting::Templates),
        ] {
            assert!(target.available(&settings));
            assert!(
                target.controls(&settings).any(|id| id == shown),
                "{shown:?}"
            );
        }
    }

    #[test]
    fn plugin_pages_need_developer_tools_and_advanced_is_gone() {
        let extensions = Target::Category(Category::Extensions);
        assert!(extensions.controls(&Settings::default()).eq([
            Setting::PluginAccess,
            Setting::Plugins,
            Setting::Directory,
            Setting::Snippets,
        ]));
        let writing = Settings {
            toolbar_layout: crate::toolbar_layout::ToolbarLayout::writing(),
            ..Settings::default()
        };
        assert!(extensions.controls(&writing).eq([Setting::Snippets]));
        // Each kind of extension has a tab, and the folder sits with the plugins.
        let tabs = |settings: &Settings| -> Vec<Setting> {
            extension_tabs(settings).iter().map(|tab| tab.0).collect()
        };
        assert_eq!(
            tabs(&Settings::default()),
            [Setting::PluginAccess, Setting::Directory, Setting::Snippets]
        );
        assert_eq!(tabs(&writing), [Setting::Snippets]);
        for id in extensions.controls(&Settings::default()) {
            assert!(
                tabs(&Settings::default()).contains(&extension_tab(id)),
                "{id:?}"
            );
        }
        assert_eq!(extension_tab(Setting::Plugins), Setting::PluginAccess);
        for language in [Language::English, Language::Norwegian] {
            assert!(Category::ALL
                .iter()
                .all(|category| { !matches!(category.label(language), "Advanced" | "Avansert") }));
        }
        assert_eq!(Setting::Config.category(), Category::General);
    }
}
