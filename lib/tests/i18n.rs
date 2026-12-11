//! The library's Fluent catalogs and the Russian dictionary the window shares with them.
//!
//! `lib/i18n/<language>/openscq30-lib.ftl` is the catalog behind `fl!` and the `#[translate]` derive. Fluent
//! falls back to the `en` message when a language lacks one, so an incomplete catalog is invisible at runtime.
//! The first test pins the gaps measured on `682dde797` in [`KNOWN_MISSING`] and fails when a language misses
//! more messages than recorded or no longer matches the recorded count (a closed gap lowers it in the same
//! change), as well as when a language defines a message no `en` catalog has.
//!
//! The library and the window translate the same device concepts: the setting names, the factory preset names
//! and the other model-supplied option values appear in both the library's `ru` dictionary and the window's
//! `ru` gettext catalog. The second test pins that duplication: every concept whose English text the two
//! catalogs share (an `en` Fluent value that is also a gettext `msgid`) must have the same Russian wording,
//! apart from the recorded [`KNOWN_DIFFERENT_WORDING`] exceptions, and the recorded number of shared concepts
//! is exact. The rule compares plain sentences, so a shared concept that carried a placeholder or was a plural
//! source would be reported instead of silently compared; neither happens today. The placeholders and plural
//! forms of the window catalog itself stay checked by `desktop/tests/translations.rs`.
//!
//! The window's Russian `.po` document is read from the sibling `desktop` crate. It is the maintained Russian
//! translation of the `@tr` sources (the other languages fall back to the English source for the model-sourced
//! catalog strings until they reach parity), and this crate's dictionary duplicates those names for the clients
//! that do not draw the window.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

/// The language every other catalog is compared against.
const REFERENCE_LANGUAGE: &str = "en";

/// The language both maintained dictionaries translate.
const RUSSIAN_LANGUAGE: &str = "ru";

/// The window's maintained Russian catalog, relative to the workspace root.
const WINDOW_CATALOG: &str = "desktop/translations/ru/LC_MESSAGES/openscq30-desktop.po";

/// The number of messages each language still misses, measured on `682dde797` before this test existed. The
/// dedup plan (Ф5, Q9=a) names the largest gaps (`pl` translates 2 of the 303 `en` messages, `bn` 8, `fr` 33);
/// this table records the measurement for every language. The count is exact: a language that misses more fails
/// on the new gap, and a language that closes part of its gap fails until the number is lowered, so the table
/// never keeps room for a future regression. Translate the messages and lower the number in the same change;
/// never raise one without recording the new gap here.
const KNOWN_MISSING: &[(&str, usize)] = &[
    ("arz", 227),
    ("bn", 295),
    ("de", 167),
    ("es", 23),
    ("fr", 270),
    ("he", 124),
    ("id", 68),
    ("it", 136),
    ("ja", 180),
    ("ko", 69),
    ("pl", 301),
    ("pt-BR", 45),
    ("ru", 4),
    ("tr", 62),
    ("uk", 104),
];

/// The shared concepts whose Russian wording already differs between the two catalogs, so the identity test
/// fails only on a new divergence. The difference is the catalogs' wording of one concept, not two concepts:
/// the preset name `Podcast`, the battery state `Charging`, the spatial-audio scene `Fixed` and the light modes
/// `Breathing` and `Flash`. A divergence that disappears makes its exception stale and fails the test; unifying
/// the wording removes the entry in the same change.
const KNOWN_DIFFERENT_WORDING: &[&str] = &["breathing", "charging", "fixed", "flash", "podcast"];

/// The number of concepts the two Russian catalogs share, measured on `682dde797`. The dedup plan's floor was
/// 103 (Ф5, Q9=a); the test pins the measured count so losing a shared concept fails, and a new shared concept
/// raises the number in the same change. `docs/development.md` records the same count.
const SHARED_CONCEPTS: usize = 151;

/// This crate's source directory.
fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The workspace root, which holds the sibling `desktop` crate.
fn workspace_root() -> &'static Path {
    manifest_dir()
        .parent()
        .expect("the lib crate is a workspace member")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// The language directories under `lib/i18n/`, with their Fluent document, in language order.
fn catalogs(root: &Path) -> Vec<(String, PathBuf)> {
    let directory = root.join("i18n");
    let entries = fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", directory.display()));
    let mut catalogs = Vec::new();
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| {
            panic!("cannot read an entry of {}: {error}", directory.display())
        });
        let file_type = entry
            .file_type()
            .unwrap_or_else(|error| panic!("cannot inspect {}: {error}", entry.path().display()));
        if !file_type.is_dir() {
            continue;
        }
        let language = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path().join("openscq30-lib.ftl");
        assert!(
            path.is_file(),
            "the {language} language directory carries no openscq30-lib.ftl"
        );
        catalogs.push((language, path));
    }
    catalogs.sort_by(|left, right| left.0.cmp(&right.0));
    catalogs
}

/// The messages a Fluent document defines, as identifier to value.
fn fluent_messages(document: &str) -> BTreeMap<String, String> {
    let mut messages = BTreeMap::new();
    let mut current: Option<(String, String)> = None;
    for line in document.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((identifier, value)) = fluent_message_start(line) {
            if let Some(message) = current.take() {
                insert_message(&mut messages, message);
            }
            current = Some((identifier, value));
        } else if let Some((_, value)) = current.as_mut() {
            // A continuation of a select expression: it belongs to the message above it.
            value.push('\n');
            value.push_str(line.trim());
        }
    }
    if let Some(message) = current {
        insert_message(&mut messages, message);
    }
    messages
}

/// The identifier and the start of the value of a Fluent message, when `line` starts one. A continuation of a
/// multi-line value is indented, which keeps it out of this scan.
fn fluent_message_start(line: &str) -> Option<(String, String)> {
    if line.starts_with(|character: char| character.is_whitespace()) {
        return None;
    }
    let (identifier, value) = line.split_once('=')?;
    let identifier = identifier.trim_end();
    let starts_with_letter =
        identifier.starts_with(|character: char| character.is_ascii_alphabetic());
    let has_identifier_characters = identifier
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'));
    if !starts_with_letter || !has_identifier_characters {
        return None;
    }
    Some((identifier.to_owned(), value.to_owned()))
}

/// Records one message, trimming the value and rejecting a repeated identifier.
fn insert_message(messages: &mut BTreeMap<String, String>, (identifier, value): (String, String)) {
    let replaced = messages.insert(identifier.clone(), value.trim().to_owned());
    assert!(
        replaced.is_none(),
        "the catalog defines {identifier:?} twice"
    );
}

/// One entry of a gettext document. A plural entry carries its `msgid_plural` as the identifier and its forms
/// as `msgstr[n]`, which are not one translation.
struct GettextEntry {
    id: String,
    translation: String,
    plural: bool,
}

/// How the quoted lines of the gettext entry being read are attributed.
#[derive(Clone, Copy)]
enum GettextPart {
    Id,
    Translation,
    /// A plural form, or a part of an entry this scan does not read.
    Other,
}

/// The entries of a gettext document, in file order.
fn gettext_entries(document: &str) -> Vec<GettextEntry> {
    let mut entries: Vec<GettextEntry> = Vec::new();
    let mut current: Option<GettextEntry> = None;
    let mut part = GettextPart::Other;
    for line in document.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        if line.starts_with("msgid_plural") {
            if let Some(entry) = current.as_mut() {
                entry.plural = true;
            }
            part = GettextPart::Other;
        } else if line.starts_with("msgstr[") {
            part = GettextPart::Other;
        } else if let Some(id) = line.strip_prefix("msgid ") {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            current = Some(GettextEntry {
                id: unquoted(id),
                translation: String::new(),
                plural: false,
            });
            part = GettextPart::Id;
        } else if let Some(translation) = line.strip_prefix("msgstr ") {
            if let Some(entry) = current.as_mut() {
                entry.translation = unquoted(translation);
            }
            part = GettextPart::Translation;
        } else if let Some(rest) = line.strip_prefix('"') {
            let text = rest.strip_suffix('"').unwrap_or(rest);
            if let Some(entry) = current.as_mut() {
                match part {
                    GettextPart::Id => entry.id.push_str(text),
                    GettextPart::Translation => entry.translation.push_str(text),
                    GettextPart::Other => {}
                }
            }
        }
    }
    entries.extend(current);
    entries
}

/// The text of a quoted gettext value, without its surrounding quotes.
fn unquoted(value: &str) -> String {
    let value = value.trim();
    let value = value.strip_prefix('"').unwrap_or(value);
    let value = value.strip_suffix('"').unwrap_or(value);
    value.to_owned()
}

/// The messages of one language, from the catalogs of [`catalogs`].
fn catalog_messages(catalogs: &[(String, PathBuf)], language: &str) -> BTreeMap<String, String> {
    let (_, path) = catalogs
        .iter()
        .find(|(catalog_language, _)| catalog_language.as_str() == language)
        .unwrap_or_else(|| panic!("lib/i18n has no {language} catalog"));
    fluent_messages(&read(path))
}

/// The problems one language catalog has against the reference: messages `en` does not define, and a missing
/// count other than the recorded one. The recorded count is exact, so a language that grew a gap and a language
/// that closed one are both reported: the first needs the message translated, the second needs the number
/// lowered. Since the record is a count, a language that grew a gap reports only how far it grew; a language
/// that must stay complete names the messages it misses.
fn catalog_problems(
    language: &str,
    reference: &BTreeSet<&str>,
    messages: &BTreeSet<&str>,
    recorded: usize,
) -> Vec<String> {
    let mut problems = Vec::new();
    let extra: Vec<&str> = messages.difference(reference).copied().collect();
    if !extra.is_empty() {
        problems.push(format!(
            "{language} defines messages {REFERENCE_LANGUAGE} does not: {extra:?}"
        ));
    }
    let missing: Vec<&str> = reference.difference(messages).copied().collect();
    if missing.len() == recorded {
        return problems;
    }
    if missing.len() < recorded {
        problems.push(format!(
            "{language} misses only {} of {} messages while the recorded gap is {recorded}; lower the number to \
             keep the recorded gap exact",
            missing.len(),
            reference.len()
        ));
    } else if recorded == 0 {
        problems.push(format!(
            "{language} must be complete but misses {} of {} messages: {missing:?}",
            missing.len(),
            reference.len()
        ));
    } else {
        problems.push(format!(
            "{language} misses {} of {} messages, {} more than the recorded gap {recorded}; translate the new \
             messages or record the larger gap",
            missing.len(),
            reference.len(),
            missing.len() - recorded
        ));
    }
    problems
}

/// The shared concepts of the two Russian catalogs and the problems of their Russian wording.
///
/// A concept is shared when the `en` Fluent value is also a gettext `msgid`; the tuple carries the message
/// identifier, the English source and the window's Russian wording. A divergence is a problem unless its
/// identifier is a recorded exception, and an exception whose divergence has disappeared is stale and a
/// problem too. A shared concept with a placeholder or a plural gettext source is reported as well: the rule
/// compares plain sentences, and such a concept needs a rule of its own.
fn identity_problems<'a>(
    reference: &'a BTreeMap<String, String>,
    russian: &BTreeMap<String, String>,
    window: &BTreeMap<&'a str, &'a str>,
    plural_sources: &BTreeSet<&str>,
    exceptions: &BTreeSet<&str>,
) -> (Vec<(&'a str, &'a str, &'a str)>, Vec<String>) {
    let shared: Vec<(&str, &str, &str)> = reference
        .iter()
        .filter_map(|(identifier, source)| {
            let wording = window.get(source.as_str())?;
            Some((identifier.as_str(), source.as_str(), *wording))
        })
        .collect();
    let mut problems = Vec::new();
    for &(identifier, source, window_wording) in &shared {
        let mut structural = false;
        if source.contains('{') {
            problems.push(format!(
                "the shared concept {identifier:?} carries a placeholder; the identity rule compares plain \
                 sentences"
            ));
            structural = true;
        }
        if plural_sources.contains(source) {
            problems.push(format!(
                "the shared concept {identifier:?} is a plural gettext source; compare its forms"
            ));
            structural = true;
        }
        if structural {
            continue;
        }
        let Some(library_wording) = russian.get(identifier) else {
            // The completeness test owns the messages the Russian catalog misses.
            continue;
        };
        if exceptions.contains(identifier) {
            if library_wording == window_wording {
                problems.push(format!(
                    "the wording exception {identifier:?} is stale: both catalogs read {library_wording:?}"
                ));
            }
            continue;
        }
        if library_wording == window_wording {
            continue;
        }
        problems.push(format!(
            "{identifier:?} reads {library_wording:?} in the library and {window_wording:?} in the window"
        ));
    }
    let shared_identifiers: BTreeSet<&str> = shared
        .iter()
        .map(|(identifier, _, _)| *identifier)
        .collect();
    let stale: Vec<&str> = exceptions
        .iter()
        .copied()
        .filter(|identifier| !shared_identifiers.contains(identifier))
        .collect();
    if !stale.is_empty() {
        problems.push(format!(
            "the wording exceptions name concepts the catalogs no longer share: {stale:?}"
        ));
    }
    (shared, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A select expression spans several lines and still is one message.
    #[test]
    fn a_select_expression_is_one_message() {
        let messages = fluent_messages(
            "minutes = { $count ->\n\
             \x20   [one] { $count } minute\n\
             \x20  *[other] { $count } minutes\n\
             }\n\
             next = Next\n",
        );
        assert_eq!(messages.len(), 2, "{messages:#?}");
        assert!(
            messages["minutes"].starts_with("{ $count ->"),
            "{messages:#?}"
        );
        assert_eq!(messages["next"], "Next");
    }

    /// A plural gettext entry is not one translation: it carries one form per plural category.
    #[test]
    fn a_plural_gettext_entry_is_not_one_translation() {
        let entries = gettext_entries(
            "msgid \"\"\nmsgstr \"\"\n\"Language: ru\\n\"\n\n\
             msgid \"One profile\"\nmsgid_plural \"{} profiles\"\n\
             msgstr[0] \"Один профиль\"\nmsgstr[1] \"{} профиля\"\n\n\
             msgid \"Volume\"\nmsgstr \"Громкость\"\n",
        );
        let messages: BTreeMap<&str, &str> = entries
            .iter()
            .filter(|entry| !entry.plural && !entry.id.is_empty())
            .map(|entry| (entry.id.as_str(), entry.translation.as_str()))
            .collect();
        assert_eq!(messages.get("Volume"), Some(&"Громкость"));
        assert!(
            !messages.contains_key("One profile"),
            "the forms of a plural entry are not one translation"
        );
        let plural: Vec<&str> = entries
            .iter()
            .filter(|entry| entry.plural)
            .map(|entry| entry.id.as_str())
            .collect();
        assert_eq!(plural, ["One profile"]);
    }

    /// A translation folded over several quoted lines is joined into one value.
    #[test]
    fn a_folded_translation_is_joined() {
        let entries = gettext_entries(
            "msgid \"A long sentence\"\nmsgstr \"\"\n\"Длинное \"\n\"предложение\"\n",
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].translation, "Длинное предложение");
        assert!(!entries[0].plural);
    }

    /// The recorded gap is exact: a larger gap and a smaller one are both reported, so the table cannot keep room
    /// for a future gap and never lies about a closed one.
    #[test]
    fn a_changed_gap_is_reported() {
        let reference: BTreeSet<&str> = ["bass-up", "volume"].into_iter().collect();
        let messages: BTreeSet<&str> = ["bass-up"].into_iter().collect();
        assert_eq!(
            catalog_problems("pl", &reference, &messages, 1),
            Vec::<String>::new(),
            "the recorded gap matches the missing message"
        );
        let problems = catalog_problems("pl", &reference, &messages, 0);
        assert!(
            problems.iter().any(|problem| problem.contains("volume")),
            "a new gap is reported: {problems:#?}"
        );
        let problems = catalog_problems("pl", &reference, &messages, 2);
        assert!(
            problems.iter().any(|problem| problem.contains("lower")),
            "a closed gap asks for the recorded number to be lowered: {problems:#?}"
        );
    }

    /// A message no reference catalog defines is reported instead of silently expanding the gap.
    #[test]
    fn an_extra_message_is_reported() {
        let reference: BTreeSet<&str> = ["bass-up"].into_iter().collect();
        let messages: BTreeSet<&str> = ["bass-up", "volum"].into_iter().collect();
        let problems = catalog_problems("de", &reference, &messages, 0);
        assert!(
            problems.iter().any(|problem| problem.contains("volum")),
            "a typo in an identifier is reported: {problems:#?}"
        );
    }

    /// A divergence between the catalogs is reported unless it is a recorded exception; an exception for a
    /// concept the catalogs no longer share, and an exception whose divergence has disappeared, are both stale.
    #[test]
    fn a_new_wording_divergence_is_reported() {
        let reference = BTreeMap::from([("bass-up".to_owned(), "Bass Up".to_owned())]);
        let russian = BTreeMap::from([("bass-up".to_owned(), "Бас вверх".to_owned())]);
        let document = "msgid \"Bass Up\"\nmsgstr \"Бас громче\"\n";
        let entries = gettext_entries(document);
        let window: BTreeMap<&str, &str> = entries
            .iter()
            .map(|entry| (entry.id.as_str(), entry.translation.as_str()))
            .collect();
        let plural_sources = BTreeSet::new();
        let no_exceptions = BTreeSet::new();
        let (shared, problems) = identity_problems(
            &reference,
            &russian,
            &window,
            &plural_sources,
            &no_exceptions,
        );
        assert_eq!(shared.len(), 1);
        assert!(
            problems.iter().any(|problem| problem.contains("Бас вверх")),
            "{problems:#?}"
        );

        let exceptions: BTreeSet<&str> = ["bass-up"].into_iter().collect();
        let (_, problems) =
            identity_problems(&reference, &russian, &window, &plural_sources, &exceptions);
        assert_eq!(
            problems,
            Vec::<String>::new(),
            "a recorded exception accepts the divergence"
        );

        let aligned = BTreeMap::from([("bass-up".to_owned(), "Бас громче".to_owned())]);
        let (_, problems) =
            identity_problems(&reference, &aligned, &window, &plural_sources, &exceptions);
        assert!(
            problems.iter().any(|problem| problem.contains("stale")),
            "an exception whose divergence disappeared is stale: {problems:#?}"
        );

        let stale: BTreeSet<&str> = ["retired"].into_iter().collect();
        let (_, problems) =
            identity_problems(&reference, &russian, &window, &plural_sources, &stale);
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("no longer share")),
            "{problems:#?}"
        );
    }

    /// A shared concept that needs a rule of its own is reported: a placeholder or a plural source is not a
    /// plain sentence the identity rule can compare.
    #[test]
    fn a_shared_concept_outside_the_plain_sentence_rule_is_reported() {
        let reference = BTreeMap::from([
            ("x-minutes".to_owned(), "{} minutes".to_owned()),
            ("percent".to_owned(), "{ $percent }%".to_owned()),
        ]);
        let russian = BTreeMap::new();
        let document =
            "msgid \"{} minutes\"\nmsgid_plural \"{} minute\"\nmsgstr[0] \"{} минута\"\n";
        let entries = gettext_entries(document);
        let window: BTreeMap<&str, &str> = entries
            .iter()
            .map(|entry| (entry.id.as_str(), entry.translation.as_str()))
            .collect();
        let plural_sources: BTreeSet<&str> = entries
            .iter()
            .filter(|entry| entry.plural)
            .map(|entry| entry.id.as_str())
            .collect();
        let (shared, problems) = identity_problems(
            &reference,
            &russian,
            &window,
            &plural_sources,
            &BTreeSet::new(),
        );
        assert_eq!(shared.len(), 1, "{shared:#?}");
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("placeholder")),
            "{problems:#?}"
        );
        assert!(
            problems.iter().any(|problem| problem.contains("plural")),
            "{problems:#?}"
        );
    }

    /// Every language covers the messages `en` defines, exactly up to the recorded gap.
    #[test]
    fn every_language_covers_the_messages_en_defines() {
        let catalogs = catalogs(manifest_dir());
        let reference = catalog_messages(&catalogs, REFERENCE_LANGUAGE);
        assert!(
            reference.len() >= 100,
            "the reference catalog defines only {} messages; the scan is broken",
            reference.len()
        );
        let reference_keys: BTreeSet<&str> = reference.keys().map(String::as_str).collect();

        let recorded: BTreeMap<&str, usize> = KNOWN_MISSING.iter().copied().collect();
        assert_eq!(
            recorded.len(),
            KNOWN_MISSING.len(),
            "the gap table names a language twice"
        );

        let mut problems = Vec::new();
        let mut languages = BTreeSet::new();
        for (language, path) in &catalogs {
            languages.insert(language.as_str());
            if language.as_str() == REFERENCE_LANGUAGE {
                continue;
            }
            let messages = fluent_messages(&read(path));
            let keys: BTreeSet<&str> = messages.keys().map(String::as_str).collect();
            let recorded_missing = recorded.get(language.as_str()).copied().unwrap_or(0);
            problems.extend(catalog_problems(
                language,
                &reference_keys,
                &keys,
                recorded_missing,
            ));
        }
        let stale: Vec<&str> = recorded
            .keys()
            .copied()
            .filter(|language| !languages.contains(language))
            .collect();
        if !stale.is_empty() {
            problems.push(format!(
                "the gap table names languages lib/i18n no longer has: {stale:?}"
            ));
        }
        assert!(
            problems.is_empty(),
            "{} catalog problem(s):\n{problems:#?}",
            problems.len()
        );
    }

    /// The two Russian catalogs translate the concepts they share the same way.
    #[test]
    fn the_russian_catalogs_agree_on_shared_concepts() {
        let catalogs = catalogs(manifest_dir());
        let reference = catalog_messages(&catalogs, REFERENCE_LANGUAGE);
        let russian = catalog_messages(&catalogs, RUSSIAN_LANGUAGE);
        let window_document = read(&workspace_root().join(WINDOW_CATALOG));
        let entries = gettext_entries(&window_document);
        let window: BTreeMap<&str, &str> = entries
            .iter()
            .filter(|entry| !entry.id.is_empty())
            .map(|entry| (entry.id.as_str(), entry.translation.as_str()))
            .collect();
        let plural_sources: BTreeSet<&str> = entries
            .iter()
            .filter(|entry| entry.plural)
            .map(|entry| entry.id.as_str())
            .collect();
        let exceptions: BTreeSet<&str> = KNOWN_DIFFERENT_WORDING.iter().copied().collect();
        assert_eq!(
            exceptions.len(),
            KNOWN_DIFFERENT_WORDING.len(),
            "the wording exceptions name a concept twice"
        );

        let (shared, problems) =
            identity_problems(&reference, &russian, &window, &plural_sources, &exceptions);
        assert_eq!(
            shared.len(),
            SHARED_CONCEPTS,
            "the two Russian catalogs share {} concepts while the recorded count is {SHARED_CONCEPTS}; update the \
             count in the same change",
            shared.len()
        );
        assert!(
            problems.is_empty(),
            "{} shared-concept problem(s):\n{problems:#?}",
            problems.len()
        );
    }
}
