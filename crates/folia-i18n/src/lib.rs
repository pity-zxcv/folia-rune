// Interface text lookup; locales are compiled in and missing keys fall back to zh-CN like the original app.

use std::collections::HashMap;

use folia_core::Language;

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

#[derive(Debug, thiserror::Error)]
#[error("locale {code} is malformed")]
pub struct I18nError {
    code: &'static str,
}

/// Static locale tables: construction and cloning are pointer copies, with no startup TOML parse.
#[derive(Debug, Clone, Copy)]
pub struct I18n {
    language: Language,
    strings: &'static phf::Map<&'static str, &'static str>,
    fallback: &'static phf::Map<&'static str, &'static str>,
}

impl I18n {
    pub fn new(language: Language) -> Result<Self, I18nError> {
        Ok(Self { language, strings: table(language), fallback: table(Language::ZhCn) })
    }

    pub fn language(&self) -> Language {
        self.language
    }

    pub fn set_language(&mut self, language: Language) -> Result<(), I18nError> {
        self.strings = table(language);
        self.language = language;
        Ok(())
    }

    /// Returns the text for a dotted key such as `options.appLanguage`, or the key itself when no locale has it.
    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        self.lookup(key).unwrap_or(key)
    }

    /// Looks up a runtime-built key without borrowing that key in the fallback result.
    pub fn lookup<'a>(&'a self, key: &str) -> Option<&'a str> {
        self.strings.get(key).or_else(|| self.fallback.get(key)).copied()
    }

    /// Like [`I18n::t`], with every `{{name}}` replaced by its value, as i18next interpolates.
    pub fn format(&self, key: &str, args: &[(&str, &str)]) -> String {
        args.iter().fold(self.t(key).to_owned(), |text, (name, value)| text.replace(&format!("{{{{{name}}}}}"), value))
    }
}

fn table(language: Language) -> &'static phf::Map<&'static str, &'static str> {
    match language {
        Language::En => &EN,
        Language::ZhCn => &ZH_CN,
        Language::ZhTw => &ZH_TW,
        Language::In => &IN,
        Language::Vi => &VI,
        Language::Ja => &JA,
    }
}

/// Materializes one locale as owned dotted keys. Kept for diagnostics and tests; normal lookup
/// uses the static maps directly and never allocates.
pub fn load(language: Language) -> Result<HashMap<String, String>, I18nError> {
    Ok(table(language).entries().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect())
}
