//! Language names for the codes found in video files and subtitle lists.

/// Two-letter code, name, and the other codes used for the same language.
const LANGUAGES: &[(&str, &str, &[&str])] = &[
    ("ar", "Arabic", &["ara"]),
    ("bn", "Bengali", &["ben"]),
    ("bg", "Bulgarian", &["bul"]),
    ("zh", "Chinese", &["chi", "zho"]),
    ("hr", "Croatian", &["hrv"]),
    ("cs", "Czech", &["cze", "ces"]),
    ("da", "Danish", &["dan"]),
    ("nl", "Dutch", &["dut", "nld"]),
    ("en", "English", &["eng"]),
    ("et", "Estonian", &["est"]),
    ("tl", "Filipino", &["fil", "tgl"]),
    ("fi", "Finnish", &["fin"]),
    ("fr", "French", &["fre", "fra"]),
    ("de", "German", &["ger", "deu"]),
    ("el", "Greek", &["gre", "ell"]),
    ("gu", "Gujarati", &["guj"]),
    ("he", "Hebrew", &["heb", "iw"]),
    ("hi", "Hindi", &["hin"]),
    ("hu", "Hungarian", &["hun"]),
    ("id", "Indonesian", &["ind"]),
    ("it", "Italian", &["ita"]),
    ("ja", "Japanese", &["jpn"]),
    ("kn", "Kannada", &["kan"]),
    ("ko", "Korean", &["kor"]),
    ("lv", "Latvian", &["lav"]),
    ("lt", "Lithuanian", &["lit"]),
    ("mk", "Macedonian", &["mac", "mkd"]),
    ("ms", "Malay", &["may", "msa"]),
    ("ml", "Malayalam", &["mal"]),
    ("mr", "Marathi", &["mar"]),
    ("ne", "Nepali", &["nep"]),
    ("no", "Norwegian", &["nor", "nob", "nb"]),
    ("fa", "Persian", &["per", "fas"]),
    ("pl", "Polish", &["pol"]),
    ("pt", "Portuguese", &["por", "pob"]),
    ("pa", "Punjabi", &["pan"]),
    ("ro", "Romanian", &["ron", "rum"]),
    ("ru", "Russian", &["rus"]),
    ("sr", "Serbian", &["srp", "scc"]),
    ("si", "Sinhala", &["sin"]),
    ("sk", "Slovak", &["slo", "slk"]),
    ("sl", "Slovenian", &["slv"]),
    ("es", "Spanish", &["spa"]),
    ("sv", "Swedish", &["swe"]),
    ("ta", "Tamil", &["tam"]),
    ("te", "Telugu", &["tel"]),
    ("th", "Thai", &["tha"]),
    ("tr", "Turkish", &["tur"]),
    ("uk", "Ukrainian", &["ukr"]),
    ("ur", "Urdu", &["urd"]),
    ("vi", "Vietnamese", &["vie"]),
];

fn find(code: &str) -> Option<&'static (&'static str, &'static str, &'static [&'static str])> {
    let base = code.trim().split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    LANGUAGES.iter().find(|(short, _, others)| *short == base || others.contains(&base.as_str()))
}

/// The two-letter code, or the given code in lower case when it is unknown.
pub(crate) fn short(code: &str) -> String {
    find(code).map_or_else(
        || code.trim().split(['-', '_']).next().unwrap_or("").to_ascii_lowercase(),
        |(short, ..)| (*short).into(),
    )
}

/// What to call a language on screen. Empty when the file doesn't say.
pub(crate) fn name(code: &str) -> String {
    let code = code.trim();
    if matches!(code.to_ascii_lowercase().as_str(), "" | "und" | "unk" | "mis" | "mul" | "zxx") {
        return String::new();
    }
    if code.eq_ignore_ascii_case("pob") || code.eq_ignore_ascii_case("pt-br") {
        return "Portuguese (Brazil)".into();
    }
    find(code).map_or_else(|| code.to_uppercase(), |(_, name, _)| (*name).into())
}

/// Every language as (code, name), in alphabetical order.
pub(crate) fn all() -> impl Iterator<Item = (&'static str, &'static str)> {
    LANGUAGES.iter().map(|(code, name, _)| (*code, *name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_become_names() {
        for (code, expected) in [
            ("eng", "English"),
            ("en-US", "English"),
            ("MAL", "Malayalam"),
            ("pob", "Portuguese (Brazil)"),
            ("xyz", "XYZ"),
            ("und", ""),
        ] {
            assert_eq!(name(code), expected);
        }
        assert_eq!((short("ger"), short("pt-BR"), short("xyz")), ("de".into(), "pt".into(), "xyz".into()));
        assert!(LANGUAGES.is_sorted_by_key(|l| l.1));
    }
}
