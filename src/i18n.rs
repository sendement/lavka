//! Interface text in English and Russian, side by side where it is used.

use std::sync::atomic::{AtomicBool, Ordering};

static RU: AtomicBool = AtomicBool::new(false);

/// By the system's language.
pub fn detect() {
    let lang = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty());
    set_ru(lang.is_some_and(|v| v.starts_with("ru")));
}

pub fn set_ru(ru: bool) {
    RU.store(ru, Ordering::Relaxed);
}

pub fn ru() -> bool {
    RU.load(Ordering::Relaxed)
}

pub fn t(en: &'static str, ru_text: &'static str) -> &'static str {
    if ru() { ru_text } else { en }
}

/// "1 программа, 2 программы, 5 программ".
pub fn count(n: usize, en: (&str, &str), ru_forms: (&str, &str, &str)) -> String {
    if !ru() {
        return format!("{n} {}", if n == 1 { en.0 } else { en.1 });
    }
    let form = match (n % 10, n % 100) {
        (_, 11..=14) => ru_forms.2,
        (1, _) => ru_forms.0,
        (2..=4, _) => ru_forms.1,
        _ => ru_forms.2,
    };
    format!("{n} {form}")
}

pub fn programs(n: usize) -> String {
    count(n, ("program", "programs"), ("программа", "программы", "программ"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn russian_counts() {
        super::set_ru(true);
        for (n, want) in [(1, "1 программа"), (3, "3 программы"), (5, "5 программ"), (11, "11 программ"), (22, "22 программы"), (112, "112 программ")] {
            assert_eq!(super::programs(n), want);
        }
    }
}
