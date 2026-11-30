//! Languages Whisper understands: (code, English name). Used for "Languages I speak", the language
//! shortcut, the first-start guide and "write the result in…".

pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"), ("es", "Spanish"), ("fr", "French"), ("de", "German"), ("it", "Italian"), ("pt", "Portuguese"),
    ("nl", "Dutch"), ("sv", "Swedish"), ("da", "Danish"), ("no", "Norwegian"), ("fi", "Finnish"), ("pl", "Polish"),
    ("cs", "Czech"), ("sk", "Slovak"), ("hu", "Hungarian"), ("ro", "Romanian"), ("bg", "Bulgarian"), ("el", "Greek"),
    ("tr", "Turkish"), ("ru", "Russian"), ("uk", "Ukrainian"), ("ar", "Arabic"), ("he", "Hebrew"), ("fa", "Persian"),
    ("hi", "Hindi"), ("bn", "Bengali"), ("ur", "Urdu"), ("ta", "Tamil"), ("te", "Telugu"), ("mr", "Marathi"),
    ("zh", "Chinese"), ("ja", "Japanese"), ("ko", "Korean"), ("vi", "Vietnamese"), ("th", "Thai"), ("id", "Indonesian"),
    ("ms", "Malay"), ("tl", "Tagalog"), ("sw", "Swahili"), ("ca", "Catalan"), ("hr", "Croatian"), ("sr", "Serbian"),
    ("sl", "Slovenian"), ("lt", "Lithuanian"), ("lv", "Latvian"), ("et", "Estonian"), ("af", "Afrikaans"), ("cy", "Welsh"),
];

pub fn name(code: &str) -> &str {
    LANGUAGES.iter().find(|l| l.0 == code).map(|l| l.1).unwrap_or(code)
}

/// The speech model the first-start guide picks for a language: English gets the fast English
/// model, every other language the multilingual Base (Small when the computer has room).
pub fn model_for(code: &str) -> &'static str {
    if code == "en" || code.is_empty() {
        "ggml-base.en.bin"
    } else {
        "ggml-base.bin"
    }
}
