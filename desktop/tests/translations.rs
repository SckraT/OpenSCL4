//! Completeness of the translations the window bundles from `translations/`.
//!
//! Which languages a `@tr` source needs is decided by the file it came from:
//!
//! - the window's own static text (pages, components, `strings.slint`, the tray) is translated to every language
//!   directory in `translations/`;
//! - the message catalog (`ui/messages.slint`) and the localization global (`ui/components/localized.slint`) carry
//!   the phrases and setting names that the device model supplies, so their strings need only the maintained Russian
//!   translation; the other languages fall back to the English source until both catalogs reach parity (#317, #318).
//!   A string that static text uses as well keeps the stricter rule.
//!
//! Those two files are model-sourced catalogs: `ui/messages.slint` (introduced with #317) and
//! `ui/components/localized.slint` (#318). A string only a catalog file uses needs the maintained Russian
//! translation; a string static window text uses as well keeps the stricter rule. A third model-sourced file is
//! added to [`CATALOG_FILES`].
//!
//! The #319 wave migrates the window state from ready-made strings to messages: the retired string fields
//! (`connection-reason`, `failure-text`, `add-error`, `error-label`, `error-unconfirmed`) and the `FailureText`
//! fallback have no reader left, so this test also checks that the window reads the phrases only as messages and
//! that an empty translation is rejected like a missing one.
//!
//! The rules are checked by [`translation_problems`] against a desktop crate root, so the same rules run on a fixture
//! as well as on this crate. A test copies this crate's own `ui/` sources and `translations/` documents to a
//! temporary crate, so the catalog rule is also checked against the real language documents. The simulated catalog
//! string is appended to `ui/messages.slint` when the copied tree already has that file, so its own strings keep
//! their translations used. Every entry a `.po` document has is still checked as before: it must be a string the
//! window uses, keep the source's placeholders and line breaks, name the same operating systems, have as many
//! non-empty plural forms as the document's header declares, and appear only once. The message keys the model
//! declares in `src/messages.rs` must each open a branch of the catalog whose source has a non-empty Russian
//! translation, and the catalog may not declare one identifier twice (#317).

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

/// Files that hold strings produced by the device model instead of the window's own static copy: the message
/// catalog (#317) and the localization global for setting names and option values (#318).
const CATALOG_FILES: [&str; 2] = ["ui/messages.slint", "ui/components/localized.slint"];

/// The one language the model-sourced catalogs are maintained in while the other languages fall back to the English
/// source.
const CATALOG_LANGUAGE: &str = "ru";

/// Where a `@tr` source came from, which decides the languages it must be translated to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    /// The window's own static text.
    Static,
    /// The message catalog or the localization global.
    Catalog,
}

/// The scope of a UI file, given its path relative to the desktop crate with `/` separators. A file that is not one
/// of [`CATALOG_FILES`] is static window text.
fn scope_of(relative_file: &str) -> Scope {
    if CATALOG_FILES.contains(&relative_file) {
        Scope::Catalog
    } else {
        Scope::Static
    }
}

/// One `@tr("…")` source and the UI file it came from.
struct Source {
    /// Path relative to the desktop crate, such as `ui/pages/settings.slint`.
    file: String,
    /// The first argument of the `@tr`, as written there: the `.po` `msgid`.
    string: String,
}

/// The first argument of every `@tr("…")` in the `.slint` files under `ui/`, with its file.
fn ui_sources(desktop: &Path) -> Vec<Source> {
    let mut files = Vec::new();
    slint_files(&desktop.join("ui"), &mut files);
    files.sort();
    let mut sources = Vec::new();
    for path in files {
        let file = path
            .strip_prefix(desktop)
            .expect("a scanned file is inside the desktop crate")
            .to_string_lossy()
            .replace('\\', "/");
        let text = fs::read_to_string(&path).unwrap();
        let mut rest = text.as_str();
        while let Some(start) = rest.find("@tr(") {
            rest = rest[start + 4..].trim_start();
            let string = rest.strip_prefix('"').expect("@tr takes a string");
            let mut end = 0;
            let bytes = string.as_bytes();
            while bytes[end] != b'"' {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            sources.push(Source {
                file: file.clone(),
                string: string[..end].to_string(),
            });
            rest = &string[end..];
        }
    }
    sources
}

/// Every `.slint` file under `dir`.
fn slint_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            slint_files(&path, found);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "slint")
        {
            found.push(path);
        }
    }
}

/// Every `.rs` file under `dir`.
fn rust_sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// The strings the UI uses, split by the file that uses them.
#[derive(Default)]
struct Strings {
    /// Strings of the window's own static text.
    static_text: BTreeSet<String>,
    /// Strings of the message catalog and the localization global.
    catalog: BTreeSet<String>,
}

impl Strings {
    /// Scans the `@tr` sources under the desktop crate's `ui/`.
    fn scan(desktop: &Path) -> Self {
        let mut strings = Self::default();
        for source in ui_sources(desktop) {
            match scope_of(&source.file) {
                Scope::Static => {
                    strings.static_text.insert(source.string);
                }
                Scope::Catalog => {
                    strings.catalog.insert(source.string);
                }
            }
        }
        strings
    }

    /// Every string the window uses, for the unused-translation rule.
    fn all(&self) -> BTreeSet<&str> {
        self.static_text
            .iter()
            .chain(&self.catalog)
            .map(String::as_str)
            .collect()
    }

    /// The strings a language must translate: static text in every language, catalog strings only in
    /// [`CATALOG_LANGUAGE`].
    fn required(&self, language: &str) -> BTreeSet<&str> {
        let mut required: BTreeSet<&str> = self.static_text.iter().map(String::as_str).collect();
        if language == CATALOG_LANGUAGE {
            required.extend(self.catalog.iter().map(String::as_str));
        }
        required
    }
}

/// An entry of a .po file whose strings are on one line each. For plurals, the msgid is the singular (the first
/// string of the @tr) and there is a translation for each plural form.
struct Entry {
    id: String,
    plural: bool,
    translations: Vec<String>,
}

fn po_entries(text: &str) -> Vec<Entry> {
    let quoted = |line: &str, key: &str| {
        line.strip_prefix(key).map(|s| {
            s.trim()
                .trim_start_matches('"')
                .trim_end_matches('"')
                .to_string()
        })
    };
    let mut entries: Vec<Entry> = Vec::new();
    for line in text.lines() {
        if let Some(id) = quoted(line, "msgid ") {
            entries.push(Entry {
                id,
                plural: false,
                translations: Vec::new(),
            });
        } else if line.starts_with("msgid_plural ") {
            if let Some(entry) = entries.last_mut() {
                entry.plural = true;
            }
        } else if let Some(value) = quoted(line, "msgstr ").or_else(|| {
            let rest = line.strip_prefix("msgstr[")?;
            quoted(rest.split_once("] ")?.1, "")
        }) && let Some(entry) = entries.last_mut()
        {
            entry.translations.push(value);
        }
    }
    entries.retain(|e| !e.id.is_empty());
    entries
}

/// How many plural forms the .po file's header says its language has.
fn plural_forms(text: &str) -> usize {
    let header = text
        .split("nplurals=")
        .nth(1)
        .expect("the header names the plural forms");
    header[..1].parse().unwrap()
}

/// The operating systems a string may name. A translation names one exactly when its string does, so wording reworded
/// for another system cannot keep the old name in a translation.
const SYSTEMS: [&str; 2] = ["Windows", "Linux"];

/// The placeholders of a string in order, such as ["{}", "{}"], which a translation must keep.
fn placeholders(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        found.push(&rest[start..start + end + 1]);
        rest = &rest[start + end + 1..];
    }
    found.sort_unstable();
    found
}

/// The translation documents of a desktop crate, one per language directory, in name order.
fn language_documents(desktop: &Path) -> Vec<(String, PathBuf)> {
    let mut documents = Vec::new();
    for entry in fs::read_dir(desktop.join("translations")).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            let language = entry.file_name().to_string_lossy().to_string();
            let path = entry.path().join("LC_MESSAGES/openscq30-desktop.po");
            documents.push((language, path));
        }
    }
    documents.sort();
    documents
}

/// The message keys the model declares in `desktop/src/messages.rs`: one `pub const NAME: &str = "value";` line per
/// key. The model field carries such a key instead of an English sentence (#317).
fn model_message_keys(desktop: &Path) -> Vec<String> {
    let path = desktop.join("src/messages.rs");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let mut keys = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("pub const ") else {
            continue;
        };
        let Some((name, value)) = rest.split_once(": &str = ") else {
            continue;
        };
        if !name.chars().all(|character| {
            character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_'
        }) {
            continue;
        }
        if let Some(value) = value
            .trim()
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix("\";"))
        {
            keys.push(value.to_owned());
        }
    }
    keys
}

/// The first `@tr("…")` source after the catalog's `"key"` comparison, which is the English source the branch of
/// that key returns.
fn catalog_source<'a>(catalog: &'a str, key: &str) -> Option<&'a str> {
    let marker = format!("\"{key}\"");
    let start = catalog.find(&marker)? + marker.len();
    let after = &catalog[start..];
    let call = after.find("@tr(\"")?;
    let source = &after[call + "@tr(\"".len()..];
    let end = source.find('"')?;
    Some(&source[..end])
}

/// The identifiers the message catalog declares a branch for, such as `if message.key == "connect.timed-out"` or
/// `if key == "reason.no-answer"`. The empty message's branch has no identifier and is not a word to translate.
fn catalog_branch_keys(catalog: &str) -> Vec<&str> {
    let mut keys = Vec::new();
    let mut rest = catalog;
    while let Some(index) = rest.find("== \"") {
        let after = &rest[index + "== \"".len()..];
        let Some(end) = after.find('"') else {
            break;
        };
        if end > 0 {
            keys.push(&after[..end]);
        }
        rest = after;
    }
    keys
}

/// The translation problems of a desktop crate root, whose `ui/` holds the `@tr` sources and whose `translations/`
/// holds the language documents. An empty result means every rule holds.
fn translation_problems(desktop: &Path) -> Vec<String> {
    let strings = Strings::scan(desktop);
    let used = strings.all();
    let documents = language_documents(desktop);
    let mut problems = Vec::new();
    if !strings.catalog.is_empty()
        && !documents
            .iter()
            .any(|(language, _)| language.as_str() == CATALOG_LANGUAGE)
    {
        problems.push(format!(
            "the message catalog and the localization global have no {CATALOG_LANGUAGE} translation document"
        ));
    }
    for (language, path) in documents {
        let po = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        let entries = po_entries(&po);
        let forms = plural_forms(&po);

        // One source string is one translation: a document that repeats an identifier cannot be trusted to
        // translate both occurrences, so the duplicate itself is a problem.
        let mut seen = BTreeSet::new();
        let duplicates: Vec<&str> = entries
            .iter()
            .map(|entry| entry.id.as_str())
            .filter(|id| !seen.insert(*id))
            .collect();
        if !duplicates.is_empty() {
            problems.push(format!(
                "{language} repeats translation identifiers: {duplicates:?}"
            ));
        }

        let translated: BTreeSet<_> = entries
            .iter()
            .filter(|e| !e.translations.is_empty() && e.translations.iter().all(|t| !t.is_empty()))
            .map(|e| e.id.clone())
            .collect();
        let required = strings.required(&language);
        let missing: Vec<_> = required
            .iter()
            .filter(|id| !translated.contains(**id))
            .collect();
        if !missing.is_empty() {
            problems.push(format!("{language} misses translations: {missing:?}"));
        }

        let unused: Vec<_> = entries
            .iter()
            .map(|e| &e.id)
            .filter(|id| !used.contains(id.as_str()))
            .collect();
        if !unused.is_empty() {
            problems.push(format!(
                "{language} has translations the window no longer uses: {unused:?}"
            ));
        }

        for entry in &entries {
            for translation in &entry.translations {
                for system in SYSTEMS {
                    if entry.id.contains(system) != translation.contains(system) {
                        problems.push(format!(
                            "{language} names {system} differently from {:?}: {translation:?}",
                            entry.id
                        ));
                    }
                }
            }
            if entry.plural {
                if forms != entry.translations.len() {
                    problems.push(format!(
                        "{language} has the wrong number of plural forms for {:?}",
                        entry.id
                    ));
                }
                if forms > 1 {
                    for translation in &entry.translations {
                        if !translation.contains("{n}") {
                            problems.push(format!(
                                "{language}: a plural form of {:?} lacks the number: {translation:?}",
                                entry.id
                            ));
                        }
                    }
                }
            } else {
                for translation in &entry.translations {
                    if placeholders(&entry.id) != placeholders(translation) {
                        problems.push(format!(
                            "{language} changes the placeholders of {:?}: {translation:?}",
                            entry.id
                        ));
                    }
                    if entry.id.contains("\\n") != translation.contains("\\n") {
                        problems.push(format!(
                            "{language} changes the line breaks of {:?}",
                            entry.id
                        ));
                    }
                }
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes a throwaway desktop crate root with the given UI files and translation documents.
    struct Fixture {
        root: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            let root = tempfile::tempdir().expect("a temporary desktop crate is created");
            fs::create_dir_all(root.path().join("ui")).unwrap();
            fs::create_dir_all(root.path().join("translations")).unwrap();
            Self { root }
        }

        fn path(&self) -> &Path {
            self.root.path()
        }

        /// Writes a UI file, creating its parent directories, such as `ui/pages/settings.slint`.
        fn ui(&self, relative_file: &str, source: &str) -> &Self {
            let path = self.path().join(relative_file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, source).unwrap();
            self
        }

        /// Adds one `@tr` source to a UI file, creating the file when it is absent and appending to it when it already
        /// exists. The real-tree test uses this for `ui/messages.slint`: once #317 adds that file, replacing it would
        /// drop the strings its translations are recorded for and the unused-translation rule would fail.
        fn append_ui(&self, relative_file: &str, source: &str) -> &Self {
            let path = self.path().join(relative_file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut text = fs::read_to_string(&path).unwrap_or_default();
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(source);
            text.push('\n');
            fs::write(path, text).unwrap();
            self
        }

        /// Copies this crate's own `ui/` Slint sources and `translations/` documents into the fixture, so a test
        /// can add a temporary catalog file to the language documents the window really ships.
        fn copy_real_tree(&self) -> &Self {
            let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
            let mut ui_files = Vec::new();
            slint_files(&manifest.join("ui"), &mut ui_files);
            for source in ui_files {
                self.copy(manifest, &source);
            }
            for (_, document) in language_documents(manifest) {
                self.copy(manifest, &document);
            }
            self
        }

        /// Copies one file of the real crate, keeping its path relative to the crate root.
        fn copy(&self, manifest: &Path, path: &Path) {
            let relative = path.strip_prefix(manifest).unwrap();
            let target = self.path().join(relative);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(path, target).unwrap();
        }

        /// Writes a language document whose header declares `nplurals` plural forms. `entries` are the `.po` entries
        /// on one line each, as the desktop catalogs are written.
        fn po(&self, language: &str, nplurals: usize, entries: &str) -> &Self {
            let directory = self
                .path()
                .join("translations")
                .join(language)
                .join("LC_MESSAGES");
            fs::create_dir_all(&directory).unwrap();
            let document = format!(
                "msgid \"\"\n\
                 msgstr \"\"\n\
                 \"Language: {language}\\n\"\n\
                 \"Plural-Forms: nplurals={nplurals}; plural=0;\\n\"\n\
                 \n\
                 {entries}"
            );
            fs::write(directory.join("openscq30-desktop.po"), document).unwrap();
            self
        }
    }

    /// A UI source line that contributes one `@tr` string to the scan.
    fn tr(text: &str) -> String {
        format!("text: @tr(\"{text}\");")
    }

    /// Appends one `.po` entry to a document of the fixture, as the desktop catalogs write each string on one line.
    fn append_po_entry(path: &Path, id: &str, translation: &str) {
        let mut document = fs::read_to_string(path).unwrap();
        document.push_str(&format!("\nmsgid \"{id}\"\nmsgstr \"{translation}\"\n"));
        fs::write(path, document).unwrap();
    }

    #[test]
    fn the_ui_file_decides_the_scope_of_its_strings() {
        assert_eq!(scope_of("ui/messages.slint"), Scope::Catalog);
        assert_eq!(scope_of("ui/components/localized.slint"), Scope::Catalog);
        assert_eq!(scope_of("ui/pages/settings.slint"), Scope::Static);
        assert_eq!(scope_of("ui/strings.slint"), Scope::Static);
    }

    /// The device model publishes the displayed English value of an option and lets the localization global
    /// translate it; it never translates a protocol code through a two-argument table of its own. The retired
    /// `PilotText.setting-option(setting, option)` and the Rust calls it generated (#318) must not come back, which
    /// no `.po` rule can observe.
    #[test]
    fn the_model_publishes_displayed_values_instead_of_translating_codes() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let types = fs::read_to_string(manifest.join("ui/types.slint")).unwrap();
        assert!(
            !types.contains("setting-option"),
            "the two-argument protocol-code translator is retired: a displayed English value is the translation key"
        );
        let mut sources = Vec::new();
        rust_sources(&manifest.join("src"), &mut sources);
        assert!(!sources.is_empty(), "the scanner found the Rust sources");
        for source in sources {
            let text = fs::read_to_string(&source).unwrap();
            assert!(
                !text.contains("invoke_setting_option"),
                "{} still calls the retired two-argument option translator",
                source.display()
            );
        }
    }

    /// A string only the message catalog and the localization global use needs the maintained Russian translation
    /// alone: the other languages fall back to the English source until the catalogs reach parity.
    #[test]
    fn a_catalog_string_needs_only_russian() {
        let desktop = Fixture::new();
        desktop.ui("ui/pages/settings.slint", &tr("Static text"));
        desktop.ui("ui/messages.slint", &tr("Could not change {}"));
        desktop.ui("ui/components/localized.slint", &tr("Sound mode"));
        desktop.po(
            "ru",
            3,
            "msgid \"Static text\"\nmsgstr \"Статический текст\"\n\n\
             msgid \"Could not change {}\"\nmsgstr \"Не удалось изменить {}\"\n\n\
             msgid \"Sound mode\"\nmsgstr \"Режим звука\"\n",
        );
        desktop.po(
            "de",
            2,
            "msgid \"Static text\"\nmsgstr \"Statischer Text\"\n",
        );
        desktop.po("ja", 1, "msgid \"Static text\"\nmsgstr \"静的テキスト\"\n");
        assert_eq!(translation_problems(desktop.path()), Vec::<String>::new());
    }

    #[test]
    fn every_interface_string_is_translated_in_the_languages_its_file_requires() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let problems = translation_problems(manifest);
        assert!(
            problems.is_empty(),
            "{} translation problem(s):\n{problems:#?}",
            problems.len()
        );
        let languages = language_documents(manifest).len();
        assert!(languages >= 15, "only {languages} languages");
    }

    /// The window's own static text is translated to every language in `translations/`.
    #[test]
    fn a_static_string_needs_every_language() {
        let desktop = Fixture::new();
        desktop.ui("ui/pages/settings.slint", &tr("Static text"));
        desktop.ui("ui/messages.slint", &tr("Catalog text"));
        desktop.po(
            "ru",
            3,
            "msgid \"Static text\"\nmsgstr \"Статический текст\"\n\n\
             msgid \"Catalog text\"\nmsgstr \"Текст каталога\"\n",
        );
        desktop.po("de", 2, "msgid \"Catalog text\"\nmsgstr \"Katalogtext\"\n");
        assert_eq!(
            translation_problems(desktop.path()),
            vec!["de misses translations: [\"Static text\"]".to_string()],
            "static text still needs every language, while the catalog string may stay English"
        );
    }

    /// A string only the message catalog and the localization global use still needs a Russian translation.
    #[test]
    fn a_catalog_string_still_needs_russian() {
        let desktop = Fixture::new();
        desktop.ui("ui/pages/settings.slint", &tr("Static text"));
        desktop.ui("ui/messages.slint", &tr("Catalog text"));
        desktop.po(
            "ru",
            3,
            "msgid \"Static text\"\nmsgstr \"Статический текст\"\n",
        );
        desktop.po(
            "de",
            2,
            "msgid \"Static text\"\nmsgstr \"Statischer Text\"\n",
        );
        assert_eq!(
            translation_problems(desktop.path()),
            vec!["ru misses translations: [\"Catalog text\"]".to_string()]
        );
    }

    /// A string that static text also uses keeps the stricter rule even when a catalog file uses it too.
    #[test]
    fn a_string_static_text_uses_needs_every_language() {
        let desktop = Fixture::new();
        desktop.ui("ui/pages/settings.slint", &tr("Shared text"));
        desktop.ui("ui/messages.slint", &tr("Shared text"));
        desktop.po("ru", 3, "msgid \"Shared text\"\nmsgstr \"Общий текст\"\n");
        desktop.po("de", 2, "");
        assert_eq!(
            translation_problems(desktop.path()),
            vec!["de misses translations: [\"Shared text\"]".to_string()]
        );
    }

    /// The committed form of the #314 check: on a copy of this crate's own Slint sources and language
    /// documents, a string added only to the message catalog is required in Russian alone, so adding it does not
    /// break the test; the same string used by static text as well needs all fifteen languages. The copy first
    /// gets the `ui/messages.slint` shape #317 adds, so the tested string is appended to an existing catalog file.
    #[test]
    fn a_catalog_string_added_to_the_real_catalogs_needs_only_russian() {
        let desktop = Fixture::new();
        desktop.copy_real_tree();
        assert_eq!(
            translation_problems(desktop.path()),
            Vec::<String>::new(),
            "the copied crate starts complete"
        );

        // Simulate the catalog file #317 adds to the real tree and its Russian translation: the copy now already
        // has a catalog file, and adding the tested string must append to it instead of replacing it.
        let existing_id = "Existing catalog sentence {}";
        desktop.append_ui("ui/messages.slint", &tr(existing_id));
        append_po_entry(
            &desktop
                .path()
                .join("translations")
                .join(CATALOG_LANGUAGE)
                .join("LC_MESSAGES/openscq30-desktop.po"),
            existing_id,
            "Существующее предложение каталога {}",
        );
        assert_eq!(
            translation_problems(desktop.path()),
            Vec::<String>::new(),
            "the copied crate with an existing catalog starts complete"
        );

        let id = "Simulated catalog sentence {}";
        desktop.append_ui("ui/messages.slint", &tr(id));
        assert_eq!(
            translation_problems(desktop.path()),
            vec![format!("{CATALOG_LANGUAGE} misses translations: [{id:?}]")],
            "only the maintained language must translate the appended string, and the existing string stays used"
        );

        let languages = language_documents(desktop.path());
        assert_eq!(
            languages.len(),
            15,
            "the copy keeps every translation document of the desktop"
        );
        append_po_entry(
            &desktop
                .path()
                .join("translations")
                .join(CATALOG_LANGUAGE)
                .join("LC_MESSAGES/openscq30-desktop.po"),
            id,
            "Симулированное предложение каталога {}",
        );
        assert_eq!(
            translation_problems(desktop.path()),
            Vec::<String>::new(),
            "the other languages fall back to the English source"
        );

        desktop.ui("ui/pages/simulated_static.slint", &tr(id));
        let expected: Vec<String> = languages
            .iter()
            .filter(|(language, _)| language != CATALOG_LANGUAGE)
            .map(|(language, _)| format!("{language} misses translations: [{id:?}]"))
            .collect();
        assert_eq!(
            translation_problems(desktop.path()),
            expected,
            "the same string in static window text needs all fifteen languages"
        );
    }

    /// #317 adds `ui/messages.slint` to the real tree, so the real-tree check above has to append its simulated
    /// string to the copied file instead of replacing it: a replaced file loses its own catalog strings and the
    /// translations recorded for them are reported as unused.
    #[test]
    fn adding_a_catalog_string_keeps_the_strings_of_an_existing_catalog_file() {
        let desktop = Fixture::new();
        desktop.ui("ui/messages.slint", &tr("Existing catalog text"));
        desktop.po(
            "ru",
            3,
            "msgid \"Existing catalog text\"\nmsgstr \"Существующий текст каталога\"\n",
        );
        desktop.po("de", 2, "");
        assert_eq!(
            translation_problems(desktop.path()),
            Vec::<String>::new(),
            "the fixture starts complete"
        );

        let id = "Simulated catalog sentence {}";
        desktop.append_ui("ui/messages.slint", &tr(id));
        assert_eq!(
            translation_problems(desktop.path()),
            vec![format!("{CATALOG_LANGUAGE} misses translations: [{id:?}]")],
            "the file's own string stays used while the appended one needs Russian alone"
        );
    }

    /// Once a catalog file exists, the language its strings are maintained in needs a translation document.
    #[test]
    fn a_catalog_needs_its_maintained_language_document() {
        let desktop = Fixture::new();
        desktop.ui("ui/messages.slint", &tr("Catalog text"));
        desktop.po("de", 2, "");
        let problems = translation_problems(desktop.path());
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("no ru translation document")),
            "{problems:#?}"
        );
    }

    #[test]
    fn an_unused_translation_is_reported() {
        let desktop = Fixture::new();
        desktop.ui("ui/pages/settings.slint", &tr("Used"));
        desktop.po(
            "de",
            2,
            "msgid \"Used\"\nmsgstr \"Benutzt\"\n\nmsgid \"Retired\"\nmsgstr \"Entfallen\"\n",
        );
        let problems = translation_problems(desktop.path());
        assert!(
            problems.iter().any(|problem| problem.contains("Retired")),
            "{problems:#?}"
        );
    }

    #[test]
    fn a_placeholder_mismatch_is_reported() {
        let desktop = Fixture::new();
        desktop.ui("ui/pages/settings.slint", &tr("Imported {n} profiles"));
        desktop.po(
            "de",
            2,
            "msgid \"Imported {n} profiles\"\nmsgstr \"Profile importiert\"\n",
        );
        let problems = translation_problems(desktop.path());
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("placeholders")),
            "{problems:#?}"
        );
    }

    #[test]
    fn a_line_break_mismatch_is_reported() {
        let desktop = Fixture::new();
        desktop.ui("ui/pages/settings.slint", &tr("First\\nsecond"));
        desktop.po(
            "de",
            2,
            "msgid \"First\\nsecond\"\nmsgstr \"Erste zweite\"\n",
        );
        let problems = translation_problems(desktop.path());
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("line breaks")),
            "{problems:#?}"
        );
    }

    #[test]
    fn a_missing_plural_form_is_reported() {
        let desktop = Fixture::new();
        desktop.ui("ui/pages/settings.slint", &tr("One profile"));
        desktop.po(
            "ru",
            3,
            "msgid \"One profile\"\nmsgid_plural \"{} profiles\"\n\
             msgstr[0] \"Один профиль\"\nmsgstr[1] \"{} профиля\"\n",
        );
        let problems = translation_problems(desktop.path());
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("wrong number of plural forms")),
            "{problems:#?}"
        );
    }

    #[test]
    fn a_differently_named_operating_system_is_reported() {
        let desktop = Fixture::new();
        desktop.ui("ui/pages/settings.slint", &tr("Pair in Windows settings"));
        desktop.po(
            "de",
            2,
            "msgid \"Pair in Windows settings\"\nmsgstr \"In den Einstellungen koppeln\"\n",
        );
        let problems = translation_problems(desktop.path());
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("names Windows")),
            "{problems:#?}"
        );
    }

    /// The pilot's action and gesture labels are translated as whole units: an action name must not stay the
    /// raw wire id, and the gesture/source strings must keep their placeholder arguments in every language.
    #[test]
    fn the_pilot_action_names_are_localized() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let ru =
            fs::read_to_string(manifest.join("translations/ru/LC_MESSAGES/openscq30-desktop.po"))
                .unwrap();
        let entries = po_entries(&ru);
        let translation = |id: &str| {
            entries
                .iter()
                .find(|entry| entry.id == id)
                .and_then(|entry| entry.translations.first())
                .unwrap_or_else(|| panic!("the Russian catalog misses {id:?}"))
                .clone()
        };
        for id in [
            "Volume up",
            "Volume down",
            "Previous song",
            "Next song",
            "Ambient sound mode",
            "Voice assistant",
            "Play/pause",
            "Bass up",
            "Gaming mode",
            "Disabled",
            "Reset buttons",
            "Action {}",
            "Device {}",
            "{}: {}",
        ] {
            let localized = translation(id);
            assert!(!localized.is_empty(), "the Russian catalog misses {id:?}");
            assert_eq!(
                placeholders(id),
                placeholders(&localized),
                "{id:?} changes its placeholders: {localized:?}"
            );
        }
        // The English source value is the msgid; the Russian catalog localizes the same action.
        assert_eq!(
            translation("Volume up"),
            "Увеличить громкость",
            "an action name is translated, not shown as its wire id"
        );
        assert_eq!(
            translation("Reset buttons"),
            "Сбросить настройки кнопок",
            "the accepted-acknowledgement reset has a localized name"
        );
    }

    /// One source string is one translation: a document that repeats an identifier is not accepted, because the
    /// window cannot tell which of the two translations it would show.
    #[test]
    fn a_duplicate_translation_identifier_is_reported() {
        let desktop = Fixture::new();
        desktop.ui("ui/pages/settings.slint", &tr("Used"));
        desktop.po("de", 2, "msgid \"Used\"\nmsgstr \"Benutzt\"\n");
        append_po_entry(
            &desktop
                .path()
                .join("translations/de/LC_MESSAGES/openscq30-desktop.po"),
            "Used",
            "Noch benutzt",
        );
        let problems = translation_problems(desktop.path());
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("repeats translation identifiers")),
            "{problems:#?}"
        );
    }

    /// Every message key the model declares opens a catalog branch whose English source has a non-empty Russian
    /// translation. The model field carries the key alone (#317), so a missing branch or an untranslated source is
    /// a phrase the window would silently drop from the Russian interface.
    #[test]
    fn every_model_message_key_has_a_catalog_branch_and_a_translated_source() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let catalog = fs::read_to_string(manifest.join("ui/messages.slint"))
            .expect("ui/messages.slint is readable");
        let russian = fs::read_to_string(
            manifest
                .join("translations")
                .join(CATALOG_LANGUAGE)
                .join("LC_MESSAGES/openscq30-desktop.po"),
        )
        .unwrap();
        let translated: BTreeSet<String> = po_entries(&russian)
            .into_iter()
            .filter(|entry| {
                !entry.translations.is_empty()
                    && entry
                        .translations
                        .iter()
                        .all(|translation| !translation.is_empty())
            })
            .map(|entry| entry.id)
            .collect();
        let keys = model_message_keys(manifest);
        assert!(
            keys.len() >= 8,
            "the model declares only {} message keys; the scan is broken",
            keys.len()
        );
        let mut problems = Vec::new();
        for key in &keys {
            assert!(
                !key.contains(' '),
                "a message key is an identifier, not UI copy: {key:?}"
            );
            let Some(source) = catalog_source(&catalog, key) else {
                problems.push(format!(
                    "the model key {key:?} has no branch in ui/messages.slint"
                ));
                continue;
            };
            if source.is_empty() {
                problems.push(format!(
                    "the catalog branch of model key {key:?} returns no @tr source"
                ));
                continue;
            }
            if !translated.contains(source) {
                problems.push(format!(
                    "{CATALOG_LANGUAGE} has no non-empty translation for {source:?}, the source of model key {key:?}"
                ));
            }
        }
        assert!(problems.is_empty(), "{problems:#?}");
    }

    /// An empty translation is as wrong as a missing one for the model-sourced catalogs: the window would show an
    /// empty phrase where the device model has something to explain (#319).
    #[test]
    fn an_empty_catalog_translation_is_reported() {
        let desktop = Fixture::new();
        desktop.ui("ui/messages.slint", &tr("Catalog text"));
        desktop.po("ru", 3, "msgid \"Catalog text\"\nmsgstr \"\"\n");
        assert_eq!(
            translation_problems(desktop.path()),
            vec![format!(
                "{CATALOG_LANGUAGE} misses translations: [\"Catalog text\"]"
            )],
            "an empty translation is a missing one"
        );
    }

    /// The window reads the migrated phrases only as messages: the retired string fields and the `FailureText`
    /// fallback have no reader left, and `AppState` declares the message fields instead (#319). The structural half
    /// of the guard is in `desktop/src/messages.rs`.
    #[test]
    fn the_window_reads_the_migrated_phrases_only_as_messages() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let types = fs::read_to_string(manifest.join("ui/types.slint")).unwrap();
        for field in [
            "connection-message",
            "failure-message",
            "add-error-message",
            "error-message",
        ] {
            assert!(
                types.contains(&format!("in property <UiMessage> {field};")),
                "AppState.{field} must be a UiMessage"
            );
        }
        for retired in [
            "in property <string> connection-reason;",
            "in property <string> failure-text;",
            "in property <string> add-error;",
            "in property <string> error-label;",
            "in property <bool> error-unconfirmed;",
            // The old failure-kind fallback lost its reader with the phrases; the banner and failure rows read the
            // typed message instead (#319 review).
            "in property <FailureKind> failure-kind;",
        ] {
            assert!(
                !types.contains(retired),
                "the retired state field is still declared: {retired}"
            );
        }
        let mut files = Vec::new();
        slint_files(&manifest.join("ui"), &mut files);
        assert!(!files.is_empty(), "the scanner found the UI sources");
        for path in files {
            let text = fs::read_to_string(&path).unwrap();
            assert!(
                !text.contains("FailureText"),
                "{} still uses the retired FailureText fallback",
                path.display()
            );
            for retired in [
                "connection-reason",
                "failure-text",
                "add-error",
                "error-label",
                "error-unconfirmed",
            ] {
                assert!(
                    !reads_state(&text, retired),
                    "{} still reads the retired state field {retired}",
                    path.display()
                );
            }
        }
    }

    /// Whether a UI source reads `AppState.<name>` as a whole property. The occurrence must end at the name, so the
    /// message field whose name starts with a retired one (`add-error-message` versus `add-error`) is not counted.
    fn reads_state(text: &str, name: &str) -> bool {
        let pattern = format!("AppState.{name}");
        let mut rest = text;
        while let Some(index) = rest.find(&pattern) {
            let after = &rest[index + pattern.len()..];
            if !after.starts_with(|character: char| {
                character.is_ascii_alphanumeric() || character == '-' || character == '_'
            }) {
                return true;
            }
            rest = after;
        }
        false
    }

    /// The catalog declares each identifier once: two branches of one key would make the resolved sentence depend
    /// on their order, and the translation rules could not say which branch a key means.
    #[test]
    fn the_message_catalog_has_one_branch_per_identifier() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let catalog = fs::read_to_string(manifest.join("ui/messages.slint"))
            .expect("ui/messages.slint is readable");
        let keys = catalog_branch_keys(&catalog);
        assert!(
            keys.len() >= 12,
            "the catalog declares only {} branches; the scan is broken",
            keys.len()
        );
        let mut seen = BTreeSet::new();
        let duplicates: Vec<&str> = keys.into_iter().filter(|key| !seen.insert(*key)).collect();
        assert!(
            duplicates.is_empty(),
            "ui/messages.slint declares these identifiers twice: {duplicates:?}"
        );
    }
}
