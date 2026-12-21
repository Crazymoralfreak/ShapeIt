//! Interface text of ShapeIt in Russian and English, from Fluent files
//! embedded in the executable.
//!
//! Every user-visible string goes through [`Localizer::tr`] or
//! [`Localizer::tr_args`]. A missing key is shown as the key itself, so a
//! mistake is visible instead of crashing; the tests make sure both
//! languages have the same keys.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

const EN: &str = include_str!("../locales/en.ftl");
const RU: &str = include_str!("../locales/ru.ftl");

/// A language of the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    English,
    Russian,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::Russian, Language::English];

    /// The language of the system, Russian for any `ru*` locale, English
    /// otherwise.
    pub fn from_system() -> Self {
        match sys_locale::get_locale() {
            Some(tag) if tag.to_ascii_lowercase().starts_with("ru") => Language::Russian,
            _ => Language::English,
        }
    }

    /// The name of the language in that language, for the language menu.
    pub fn native_name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Russian => "Русский",
        }
    }

    fn source(self) -> &'static str {
        match self {
            Language::English => EN,
            Language::Russian => RU,
        }
    }

    fn tag(self) -> LanguageIdentifier {
        match self {
            Language::English => unic_langid::langid!("en"),
            Language::Russian => unic_langid::langid!("ru"),
        }
    }
}

/// Formats interface text in one language.
pub struct Localizer {
    language: Language,
    bundle: FluentBundle<FluentResource>,
}

impl Localizer {
    pub fn new(language: Language) -> Self {
        let mut bundle = FluentBundle::new(vec![language.tag()]);
        // No Unicode isolation marks: the text is shown in egui and printed
        // to terminals, where the marks show up as garbage.
        bundle.set_use_isolating(false);
        // A parse error keeps the messages that did parse; the tests fail on
        // any error, so a broken file never reaches a release.
        let resource = match FluentResource::try_new(language.source().to_owned()) {
            Ok(resource) => resource,
            Err((resource, _errors)) => resource,
        };
        // Duplicate ids are the only error here; the tests catch them too.
        let _ = bundle.add_resource(resource);
        Self { language, bundle }
    }

    pub fn language(&self) -> Language {
        self.language
    }

    /// The text of `key`.
    pub fn tr(&self, key: &str) -> String {
        self.format(key, None)
    }

    /// The text of `key` with named arguments.
    pub fn tr_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut fluent_args = FluentArgs::new();
        for (name, value) in args {
            fluent_args.set(*name, FluentValue::from(*value));
        }
        self.format(key, Some(&fluent_args))
    }

    /// The text of `key` with a number `name`, which chooses the plural
    /// form (`1 степень`, `4 степени`, `5 степеней`).
    pub fn tr_count(&self, key: &str, name: &str, count: f64) -> String {
        let mut fluent_args = FluentArgs::new();
        fluent_args.set(name, FluentValue::from(count));
        self.format(key, Some(&fluent_args))
    }

    fn format(&self, key: &str, args: Option<&FluentArgs<'_>>) -> String {
        let Some(pattern) = self.bundle.get_message(key).and_then(|m| m.value()) else {
            return key.to_owned();
        };
        let mut errors = Vec::new();
        self.bundle
            .format_pattern(pattern, args, &mut errors)
            .into_owned()
    }
}

/// The message ids of a Fluent source, for the consistency tests and
/// `xtask i18n-check`.
pub fn message_ids(language: Language) -> Vec<String> {
    let resource = match FluentResource::try_new(language.source().to_owned()) {
        Ok(resource) => resource,
        Err((resource, _)) => resource,
    };
    let mut ids: Vec<String> = resource
        .entries()
        .filter_map(|entry| match entry {
            fluent_syntax::ast::Entry::Message(message) => Some(message.id.name.to_owned()),
            _ => None,
        })
        .collect();
    ids.sort();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_parse_without_errors() {
        for language in Language::ALL {
            let parsed = FluentResource::try_new(language.source().to_owned());
            assert!(parsed.is_ok(), "{language:?} has syntax errors");
            let mut bundle = FluentBundle::new(vec![language.tag()]);
            assert!(
                parsed.is_ok_and(|r| bundle.add_resource(r).is_ok()),
                "{language:?} has duplicate ids"
            );
        }
    }

    #[test]
    fn languages_have_the_same_keys() {
        assert_eq!(
            message_ids(Language::English),
            message_ids(Language::Russian)
        );
    }

    #[test]
    fn arguments_are_substituted() {
        let ru = Localizer::new(Language::Russian);
        assert_eq!(
            ru.tr_args("cli-not-yet", &[("command", "mcp")]),
            "Команда «mcp» в этой версии пока недоступна."
        );
    }

    #[test]
    fn counts_choose_the_plural_form() {
        let ru = Localizer::new(Language::Russian);
        let f = |n: f64| ru.tr_count("sketch-freedom", "count", n);
        assert!(f(1.0).contains("1 степень"), "{}", f(1.0));
        assert!(f(4.0).contains("4 степени"), "{}", f(4.0));
        assert!(f(5.0).contains("5 степеней"), "{}", f(5.0));
        assert!(f(21.0).contains("21 степень"), "{}", f(21.0));
        let en = Localizer::new(Language::English);
        assert!(
            en.tr_count("sketch-freedom", "count", 1.0)
                .contains("1 degree ")
        );
    }

    #[test]
    fn a_missing_key_shows_itself() {
        assert_eq!(
            Localizer::new(Language::English).tr("no-such-key"),
            "no-such-key"
        );
    }
}
