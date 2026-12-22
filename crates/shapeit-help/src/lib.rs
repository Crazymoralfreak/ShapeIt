//! The built-in help (plan §2.x): Markdown articles in Russian and English,
//! embedded in the program so they work offline. F1 opens the article for
//! what the user is doing; the help window lists and searches all of them.

/// An article, by language.
#[derive(Clone, Copy, Debug)]
pub struct Article {
    /// Stable id, used by F1 and by links between articles.
    pub id: &'static str,
    pub en: &'static str,
    pub ru: &'static str,
}

/// Which text of an article to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Ru,
}

macro_rules! article {
    ($id:literal) => {
        Article {
            id: $id,
            en: include_str!(concat!("../articles/en/", $id, ".md")),
            ru: include_str!(concat!("../articles/ru/", $id, ".md")),
        }
    };
}

/// All articles, in the order of the list.
pub const ARTICLES: &[Article] = &[
    article!("start"),
    article!("settings"),
    article!("themes"),
    article!("updates"),
    article!("viewport"),
    article!("sketch"),
    article!("history"),
    article!("parts"),
    article!("files"),
    article!("sheet"),
    article!("materials"),
    article!("printing"),
    article!("drawing"),
    article!("assembly"),
    article!("building"),
    article!("machining"),
    article!("smooth"),
    article!("strength"),
    article!("ai"),
];

/// The article opened when nothing more specific fits.
pub const DEFAULT: &str = "start";

impl Article {
    pub fn text(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::En => self.en,
            Lang::Ru => self.ru,
        }
    }

    /// The first heading.
    pub fn title(&self, lang: Lang) -> &'static str {
        self.text(lang)
            .lines()
            .find_map(|l| l.strip_prefix("# "))
            .unwrap_or(self.id)
            .trim()
    }
}

pub fn find(id: &str) -> Option<&'static Article> {
    ARTICLES.iter().find(|a| a.id == id)
}

/// Articles whose text has every word of `query`, ignoring case; titles
/// that match come first. An empty query gives all articles.
pub fn search(query: &str, lang: Lang) -> Vec<&'static Article> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<(bool, &'static Article)> = ARTICLES
        .iter()
        .filter_map(|a| {
            let text = a.text(lang).to_lowercase();
            let title = a.title(lang).to_lowercase();
            words
                .iter()
                .all(|w| text.contains(w.as_str()))
                .then(|| (words.iter().all(|w| title.contains(w.as_str())), a))
        })
        .collect();
    hits.sort_by_key(|(in_title, _)| !*in_title);
    hits.into_iter().map(|(_, a)| a).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_article_has_both_languages_and_a_title() {
        for a in ARTICLES {
            for lang in [Lang::En, Lang::Ru] {
                assert!(a.text(lang).starts_with("# "), "{} {lang:?}", a.id);
                assert_ne!(a.title(lang), a.id);
            }
        }
        assert!(find(DEFAULT).is_some());
    }

    #[test]
    fn ids_are_unique() {
        let mut ids: Vec<_> = ARTICLES.iter().map(|a| a.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), ARTICLES.len());
    }

    #[test]
    fn search_finds_words_in_any_case() {
        let hits = search("ТЕМЫ", Lang::Ru);
        assert!(hits.iter().any(|a| a.id == "themes"));
        assert_eq!(hits.first().map(|a| a.id), Some("themes"));
        assert_eq!(search("", Lang::En).len(), ARTICLES.len());
        assert!(search("nonexistentword", Lang::En).is_empty());
    }
}
