//! Language codes, names and greetings.

/// The code every spelling of a language is compared by. Model cards,
/// benchmarks and the language detector use different ones for some.
pub fn identity(code: &str) -> String {
    let base = code.trim().to_lowercase();
    let base = base.split(['-', '_', '.']).next().unwrap_or_default();
    match base {
        "tl" => "fil",
        "no" => "nb",
        "iw" => "he",
        "jw" => "jv",
        other => other,
    }
    .to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
    pub native: &'static str,
    /// Only where a cheerful hello is certain.
    pub hello: &'static str,
}

/// Offered as tiles in the setup, in this order.
pub const COMMON: [&str; 11] = [
    "en", "de", "fr", "es", "it", "pt", "pl", "nl", "tr", "ja", "ar",
];

macro_rules! languages {
    ($($code:literal $name:literal $native:literal $hello:literal)*) => {
        &[$(Language { code: $code, name: $name, native: $native, hello: $hello }),*]
    };
}

/// Everything some model understands, by English name.
pub static ALL: &[Language] = languages! {
    "af" "Afrikaans" "Afrikaans" "Hallo"
    "sq" "Albanian" "Shqip" "Përshëndetje"
    "am" "Amharic" "አማርኛ" "ሰላም"
    "ar" "Arabic" "العربية" "مرحبا"
    "hy" "Armenian" "Հայերեն" "Բարև"
    "as" "Assamese" "অসমীয়া" "নমস্কাৰ"
    "az" "Azerbaijani" "Azərbaycan" "Salam"
    "ba" "Bashkir" "Башҡорт" "Сәләм"
    "eu" "Basque" "Euskara" "Kaixo"
    "be" "Belarusian" "Беларуская" "Прывітанне"
    "bn" "Bengali" "বাংলা" "নমস্কার"
    "bs" "Bosnian" "Bosanski" "Zdravo"
    "br" "Breton" "Brezhoneg" "Demat"
    "bg" "Bulgarian" "Български" "Здравей"
    "my" "Burmese" "မြန်မာ" "မင်္ဂလာပါ"
    "yue" "Cantonese" "粵語" "你好"
    "ca" "Catalan" "Català" "Hola"
    "zh" "Chinese" "中文" "你好"
    "hr" "Croatian" "Hrvatski" "Bok"
    "cs" "Czech" "Čeština" "Ahoj"
    "da" "Danish" "Dansk" "Hej"
    "nl" "Dutch" "Nederlands" "Hoi"
    "en" "English" "English" "Hello"
    "et" "Estonian" "Eesti" "Tere"
    "fo" "Faroese" "Føroyskt" "Hey"
    "fil" "Filipino" "Filipino" "Kumusta"
    "fi" "Finnish" "Suomi" "Moi"
    "fr" "French" "Français" "Bonjour"
    "gl" "Galician" "Galego" "Ola"
    "ka" "Georgian" "ქართული" "გამარჯობა"
    "de" "German" "Deutsch" "Hallo"
    "el" "Greek" "Ελληνικά" "Γεια"
    "gu" "Gujarati" "ગુજરાતી" "નમસ્તે"
    "ht" "Haitian Creole" "Kreyòl ayisyen" "Bonjou"
    "ha" "Hausa" "Hausa" "Sannu"
    "haw" "Hawaiian" "ʻŌlelo Hawaiʻi" "Aloha"
    "he" "Hebrew" "עברית" "שלום"
    "hi" "Hindi" "हिन्दी" "नमस्ते"
    "hu" "Hungarian" "Magyar" "Szia"
    "is" "Icelandic" "Íslenska" "Halló"
    "id" "Indonesian" "Bahasa Indonesia" "Halo"
    "ga" "Irish" "Gaeilge" "Dia duit"
    "it" "Italian" "Italiano" "Ciao"
    "ja" "Japanese" "日本語" "こんにちは"
    "jv" "Javanese" "Basa Jawa" "Halo"
    "kn" "Kannada" "ಕನ್ನಡ" "ನಮಸ್ಕಾರ"
    "kk" "Kazakh" "Қазақша" "Сәлем"
    "km" "Khmer" "ខ្មែរ" "សួស្តី"
    "ko" "Korean" "한국어" "안녕하세요"
    "ky" "Kyrgyz" "Кыргызча" "Салам"
    "lo" "Lao" "ລາວ" "ສະບາຍດີ"
    "la" "Latin" "Latina" "Salve"
    "lv" "Latvian" "Latviešu" "Sveiki"
    "ln" "Lingala" "Lingála" "Mbote"
    "lt" "Lithuanian" "Lietuvių" "Labas"
    "lb" "Luxembourgish" "Lëtzebuergesch" "Moien"
    "mk" "Macedonian" "Македонски" "Здраво"
    "mg" "Malagasy" "Malagasy" "Salama"
    "ms" "Malay" "Bahasa Melayu" "Helo"
    "ml" "Malayalam" "മലയാളം" "നമസ്കാരം"
    "mt" "Maltese" "Malti" "Bonġu"
    "mi" "Māori" "Te reo Māori" "Kia ora"
    "mr" "Marathi" "मराठी" "नमस्कार"
    "mn" "Mongolian" "Монгол" "Сайн уу"
    "ne" "Nepali" "नेपाली" "नमस्ते"
    "nb" "Norwegian" "Norsk" "Hei"
    "nn" "Norwegian Nynorsk" "Norsk nynorsk" "Hei"
    "oc" "Occitan" "Occitan" "Bonjorn"
    "ps" "Pashto" "پښتو" "سلام"
    "fa" "Persian" "فارسی" "سلام"
    "pl" "Polish" "Polski" "Siema"
    "pt" "Portuguese" "Português" "Olá"
    "pa" "Punjabi" "ਪੰਜਾਬੀ" "ਸਤ ਸ੍ਰੀ ਅਕਾਲ"
    "ro" "Romanian" "Română" "Salut"
    "ru" "Russian" "Русский" "Привет"
    "sa" "Sanskrit" "संस्कृतम्" "नमस्ते"
    "sr" "Serbian" "Српски" "Здраво"
    "sn" "Shona" "chiShona" "Mhoro"
    "sd" "Sindhi" "سنڌي" "سلام"
    "si" "Sinhala" "සිංහල" "ආයුබෝවන්"
    "sk" "Slovak" "Slovenčina" "Ahoj"
    "sl" "Slovenian" "Slovenščina" "Živjo"
    "so" "Somali" "Soomaali" "Salaan"
    "es" "Spanish" "Español" "Hola"
    "su" "Sundanese" "Basa Sunda" "Halo"
    "sw" "Swahili" "Kiswahili" "Habari"
    "sv" "Swedish" "Svenska" "Hej"
    "tg" "Tajik" "Тоҷикӣ" "Салом"
    "ta" "Tamil" "தமிழ்" "வணக்கம்"
    "tt" "Tatar" "Татар" "Сәлам"
    "te" "Telugu" "తెలుగు" "నమస్కారం"
    "th" "Thai" "ไทย" "สวัสดี"
    "bo" "Tibetan" "བོད་སྐད་" ""
    "tr" "Turkish" "Türkçe" "Merhaba"
    "tk" "Turkmen" "Türkmençe" "Salam"
    "uk" "Ukrainian" "Українська" "Привіт"
    "ur" "Urdu" "اردو" "سلام"
    "uz" "Uzbek" "Oʻzbekcha" "Salom"
    "vi" "Vietnamese" "Tiếng Việt" "Xin chào"
    "cy" "Welsh" "Cymraeg" "Helo"
    "yi" "Yiddish" "ייִדיש" "שלום"
    "yo" "Yoruba" "Yorùbá" "Bawo"
};

pub fn all() -> &'static [Language] {
    ALL
}

pub fn find(code: &str) -> Option<&'static Language> {
    let code = identity(code);
    ALL.iter().find(|l| l.code == code)
}

/// The English name, or the code itself for one we don't know.
pub fn name(code: &str) -> String {
    find(code).map_or_else(|| code.to_owned(), |l| l.name.to_owned())
}

/// "English", "English and German", "English, German and Polish".
pub fn list(codes: &[String]) -> String {
    let names: Vec<String> = codes.iter().map(|c| name(c)).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Languages the desktop is set to, best first, English if it doesn't say.
pub fn from_locale(variables: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut add = |value: &str| {
        if let Some(language) = find(value)
            && !found.iter().any(|c| c == language.code)
        {
            found.push(language.code.to_owned());
        }
    };
    if let Some(list) = variables("LANGUAGE") {
        list.split(':').for_each(&mut add);
    }
    if let Some(locale) = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|v| variables(v).filter(|v| !v.is_empty()))
    {
        add(&locale);
    }
    if found.is_empty() {
        found.push("en".into());
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn different_spellings_are_the_same_language() {
        for (a, b) in [
            ("pt-BR", "pt"),
            ("no", "nb-NO"),
            ("iw", "he"),
            ("tl", "fil"),
            ("DE_de.UTF-8", "de"),
        ] {
            assert_eq!(identity(a), identity(b), "{a} {b}");
        }
        assert_ne!(identity("yue"), identity("zh"));
    }

    #[test]
    fn the_table_is_sound() {
        let mut names: Vec<_> = ALL.iter().map(|l| l.name).collect();
        let sorted = names.clone();
        names.sort_by_key(|n| n.replace('ā', "a").to_lowercase());
        assert_eq!(names, sorted);
        for language in ALL {
            assert_eq!(identity(language.code), language.code);
            assert_eq!(ALL.iter().filter(|l| l.code == language.code).count(), 1);
        }
        assert!(COMMON.iter().all(|c| !find(c).unwrap().hello.is_empty()));
    }

    #[test]
    fn names_are_listed_like_a_person_would() {
        let list =
            |codes: &[&str]| super::list(&codes.iter().map(|c| c.to_string()).collect::<Vec<_>>());
        assert_eq!(list(&["en"]), "English");
        assert_eq!(list(&["en", "de"]), "English and German");
        assert_eq!(list(&["en", "de", "pl"]), "English, German and Polish");
    }

    #[test]
    fn the_locale_preselects_languages() {
        let with = |pairs: &[(&str, &str)]| {
            from_locale(|v| pairs.iter().find(|p| p.0 == v).map(|p| p.1.to_owned()))
        };
        assert_eq!(with(&[("LANG", "de_DE.UTF-8")]), ["de"]);
        assert_eq!(
            with(&[("LANGUAGE", "de:en_GB:en"), ("LANG", "en_US.UTF-8")]),
            ["de", "en"]
        );
        assert_eq!(with(&[("LANG", "C.UTF-8")]), ["en"]);
        assert_eq!(with(&[]), ["en"]);
    }
}
