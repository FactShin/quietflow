//! Pasting lists as real lists: alongside plain text, QuietFlow puts an "HTML Format" copy on the
//! clipboard, in the layout Windows expects for it.

/// The header Windows defines for this format. Each placeholder becomes a byte offset written
/// with a fixed number of digits, so the header's length is known before the offsets are.
const HEADER: &str =
    "Version:0.9\r\nStartHTML:<<<<<1>>>>>\r\nEndHTML:<<<<<2>>>>>\r\nStartFragment:<<<<<3>>>>>\r\nEndFragment:<<<<<4>>>>>\r\n";
const PLACEHOLDER_LEN: usize = 11;
const DIGITS: usize = 10;
/// Length of the filled-in header.
pub const HEADER_LEN: usize = HEADER.len() - 4 * PLACEHOLDER_LEN + 4 * DIGITS;
/// Wrapper around the fragment.
const PRE: &str = "<html><body><!--StartFragment-->";
const POST: &str = "<!--EndFragment--></body></html>";

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// "3. Buy milk" → Some("Buy milk").
fn numbered(line: &str) -> Option<&str> {
    let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    line[digits..].strip_prefix(". ").or_else(|| line[digits..].strip_prefix(") "))
}

fn bulleted(line: &str) -> Option<&str> {
    line.strip_prefix("- ").or_else(|| line.strip_prefix("• ")).or_else(|| line.strip_prefix("* "))
}

/// An HTML fragment for text that has more than one line (lists, paragraphs); None for a single
/// line, which pastes as plain text only.
pub fn to_html(text: &str) -> Option<String> {
    let text = text.replace("\r\n", "\n");
    if !text.trim().contains('\n') {
        return None;
    }
    let mut out = String::new();
    let mut open: Option<&str> = None;
    let close = |out: &mut String, open: &mut Option<&str>| {
        if let Some(tag) = open.take() {
            out.push_str(&format!("</{tag}>"));
        }
    };
    for (bi, block) in text.split("\n\n").enumerate() {
        if bi > 0 {
            close(&mut out, &mut open);
            out.push_str("<div><br></div>");
        }
        for line in block.lines() {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            let (tag, item) = if let Some(i) = numbered(t) {
                ("ol", Some(i))
            } else if let Some(i) = bulleted(t) {
                ("ul", Some(i))
            } else {
                ("", None)
            };
            match item {
                Some(i) => {
                    if open != Some(tag) {
                        close(&mut out, &mut open);
                        out.push_str(&format!("<{tag}>"));
                        open = Some(tag);
                    }
                    out.push_str(&format!("<li>{}</li>", esc(i)));
                }
                None => {
                    close(&mut out, &mut open);
                    out.push_str(&format!("<div>{}</div>", esc(t)));
                }
            }
        }
    }
    close(&mut out, &mut open);
    Some(out)
}

/// The clipboard "HTML Format" bytes (UTF-8) for a fragment. The offsets count bytes from the
/// start: StartHTML is where the header ends, the fragment sits between StartFragment and
/// EndFragment, and EndHTML is the total length.
pub fn cf_html(fragment: &str) -> Vec<u8> {
    let start_fragment = HEADER_LEN + PRE.len();
    let end_fragment = start_fragment + fragment.len();
    let end_html = end_fragment + POST.len();
    let n = |offset: usize| format!("{offset:0width$}", width = DIGITS);
    let header = HEADER
        .replace("<<<<<1>>>>>", &n(HEADER_LEN))
        .replace("<<<<<2>>>>>", &n(end_html))
        .replace("<<<<<3>>>>>", &n(start_fragment))
        .replace("<<<<<4>>>>>", &n(end_fragment));
    format!("{header}{PRE}{fragment}{POST}").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_point_at_the_fragment() {
        let frag = to_html("Pack:\n1. Passport\n2. Charger\n\nThanks, café").unwrap();
        let bytes = cf_html(&frag);
        let s = String::from_utf8(bytes.clone()).unwrap();
        let num = |key: &str| -> usize {
            let i = s.find(key).unwrap() + key.len();
            s[i..i + DIGITS].parse().unwrap()
        };
        assert_eq!(num("StartHTML:"), HEADER_LEN);
        assert!(s[HEADER_LEN..].starts_with("<html>"));
        assert_eq!(&bytes[num("StartFragment:")..num("EndFragment:")], frag.as_bytes());
        assert_eq!(num("EndHTML:"), bytes.len());
        assert!(frag.contains("<ol><li>Passport</li><li>Charger</li></ol>"));
        assert!(frag.contains("caf"));
    }

    #[test]
    fn one_line_stays_plain() {
        assert!(to_html("Just one line.").is_none());
    }
}
