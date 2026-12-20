use folia_core::Language;

#[test]
fn every_locale_has_exactly_the_english_keyset() {
    let english = folia_i18n::load(Language::En).expect("English locale loads");
    for language in Language::ALL {
        let locale = folia_i18n::load(language).expect("locale loads");
        let missing: Vec<_> = english.keys().filter(|key| !locale.contains_key(*key)).collect();
        let orphaned: Vec<_> = locale.keys().filter(|key| !english.contains_key(*key)).collect();
        assert!(
            missing.is_empty() && orphaned.is_empty(),
            "{} diverges from en: {} missing (first {:?}), {} orphaned (first {:?})",
            language.code(),
            missing.len(),
            missing.iter().take(8).collect::<Vec<_>>(),
            orphaned.len(),
            orphaned.iter().take(8).collect::<Vec<_>>(),
        );
    }
}
