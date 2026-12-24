//! Interface language. English is the source text; a translation is looked
//! up by the English string, and anything without one is shown in English.
//!
//! The language is kept per thread: the interface runs on one thread, and
//! tests running in parallel each keep their own.
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    En,
    Ro,
}

impl Lang {
    pub const ALL: [Self; 2] = [Self::En, Self::Ro];

    pub fn key(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ro => "ro",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.key() == k)
    }

    /// The language's own name.
    pub fn name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Ro => "Română",
        }
    }
}

thread_local! {
    static LANG: Cell<Lang> = const { Cell::new(Lang::En) };
}

pub fn set(l: Lang) {
    LANG.with(|c| c.set(l));
}

pub fn get() -> Lang {
    LANG.with(Cell::get)
}

/// Start background work that words its messages in the language on screen.
/// The language belongs to a thread, and a new one begins in English.
pub fn spawn<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> std::thread::JoinHandle<T> {
    let lang = get();
    std::thread::spawn(move || {
        set(lang);
        work()
    })
}

fn romanian() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| crate::i18n_ro::PAIRS.iter().copied().collect())
}

/// The text in the current language.
pub fn t(en: &'static str) -> &'static str {
    match get() {
        Lang::En => en,
        Lang::Ro => romanian().get(en).copied().unwrap_or(en),
    }
}

/// Translate text built at run time, such as a reason from the library.
/// Unknown text is returned unchanged.
pub fn td(en: &str) -> String {
    match get() {
        Lang::En => en.to_owned(),
        Lang::Ro => romanian()
            .get(en)
            .map_or_else(|| en.to_owned(), |s| (*s).to_owned()),
    }
}

/// Fill `{}` placeholders of a translated template in order.
pub fn fill(template: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut parts = t(template).split("{}");
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for (k, part) in parts.enumerate() {
        if let Some(a) = args.get(k) {
            out.push_str(&a.to_string());
        }
        out.push_str(part);
    }
    out
}

/// `tf!("{} missed", n)`: format with a translated template.
#[macro_export]
macro_rules! tf {
    ($tpl:literal $(, $arg:expr)* $(,)?) => {
        $crate::i18n::fill($tpl, &[$(&$arg as &dyn std::fmt::Display),*])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_fallback_and_templates() {
        set(Lang::En);
        assert_eq!(t("Settings"), "Settings");
        set(Lang::Ro);
        assert_eq!(t("Settings"), "Setări");
        assert_eq!(
            t("a string nobody translated"),
            "a string nobody translated"
        );
        assert_eq!(crate::tf!("{} missed", 4), "4 lipsă");
        set(Lang::En);
        assert_eq!(crate::tf!("{} missed", 4), "4 missed");
    }

    #[test]
    fn every_template_keeps_its_placeholders() {
        for (en, ro) in crate::i18n_ro::PAIRS {
            assert_eq!(
                en.matches("{}").count(),
                ro.matches("{}").count(),
                "placeholders differ in {en:?}"
            );
            assert!(!ro.is_empty(), "empty translation for {en:?}");
        }
        let mut keys: Vec<_> = crate::i18n_ro::PAIRS.iter().map(|p| p.0).collect();
        let n = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), n, "a source string is listed twice");
    }
}
