use crate::model::Language;

#[inline]
pub fn t<'a>(lang: Language, zh: &'a str, en: &'a str) -> &'a str {
    match lang {
        Language::Zh => zh,
        Language::En => en,
    }
}

#[inline]
pub fn t_string(lang: Language, zh: &str, en: &str) -> String {
    match lang {
        Language::Zh => zh.to_string(),
        Language::En => en.to_string(),
    }
}
