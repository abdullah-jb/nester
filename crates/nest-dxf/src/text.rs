//! Text decoding: code pages, `\U+XXXX` escapes, `%%` control codes, MTEXT formatting.

use encoding_rs::Encoding;

/// How strings of a file are decoded.
#[derive(Clone, Copy, Debug)]
pub struct Decoder {
    /// Encoding for non-UTF-8 strings.
    pub encoding: &'static Encoding,
    /// The file is R2007+ (always UTF-8).
    pub utf8_file: bool,
    /// The file declared no code page (the fallback encoding is a guess).
    pub fallback: bool,
}

/// Maps a `$DWGCODEPAGE` value (e.g. `ANSI_1256`) to an encoding.
pub fn encoding_for_codepage(cp: &str) -> Option<&'static Encoding> {
    let c = cp.trim().to_ascii_uppercase();
    let label = match c.as_str() {
        "ANSI_874" | "DOS874" => "windows-874",
        "ANSI_932" | "DOS932" => "shift_jis",
        "ANSI_936" | "GB2312" => "gbk",
        "ANSI_949" | "KSC5601" => "euc-kr",
        "ANSI_950" | "BIG5" => "big5",
        "ANSI_1250" => "windows-1250",
        "ANSI_1251" => "windows-1251",
        "ANSI_1252" | "ISO8859-1" => "windows-1252",
        "ANSI_1253" => "windows-1253",
        "ANSI_1254" => "windows-1254",
        "ANSI_1255" => "windows-1255",
        "ANSI_1256" => "windows-1256",
        "ANSI_1257" => "windows-1257",
        "ANSI_1258" => "windows-1258",
        "UTF8" | "UTF-8" => "utf-8",
        "DOS866" => "ibm866",
        "ISO8859-2" => "iso-8859-2",
        "ISO8859-5" => "iso-8859-5",
        "ISO8859-6" => "iso-8859-6",
        "ISO8859-7" => "iso-8859-7",
        "ISO8859-8" => "iso-8859-8",
        "ISO8859-9" => "windows-1254",
        _ => return None,
    };
    Encoding::for_label(label.as_bytes())
}

impl Decoder {
    /// Decoder for a file version (`$ACADVER`) and code page (`$DWGCODEPAGE`).
    pub fn new(acadver: &str, codepage: Option<&str>) -> Self {
        let utf8_file = acadver.trim() >= "AC1021";
        match codepage.and_then(encoding_for_codepage) {
            Some(e) => Decoder {
                encoding: e,
                utf8_file,
                fallback: false,
            },
            None => Decoder {
                encoding: encoding_rs::WINDOWS_1252,
                utf8_file,
                fallback: true,
            },
        }
    }

    /// Decodes raw string bytes. Returns the text and whether the fallback code page was used for
    /// non-ASCII bytes.
    pub fn decode(&self, raw: &[u8]) -> (String, bool) {
        if raw.is_ascii() {
            return (String::from_utf8_lossy(raw).into_owned(), false);
        }
        // UTF-8 when the file is R2007+, or when the bytes are valid UTF-8 (many exporters write UTF-8
        // into older versions; accidental validity of single-byte text is very unlikely).
        if let Ok(s) = std::str::from_utf8(raw) {
            return (s.to_string(), false);
        }
        if self.utf8_file {
            return (String::from_utf8_lossy(raw).into_owned(), false);
        }
        let (s, _, _) = self.encoding.decode(raw);
        (s.into_owned(), self.fallback)
    }
}

/// Replaces `\U+XXXX` escapes (and drops `\M+nXXXX` multibyte escapes we cannot map).
pub fn unescape_unicode(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' && matches!(c.get(i + 1), Some('U' | 'u')) && c.get(i + 2) == Some(&'+') {
            let hex: String = c.iter().skip(i + 3).take(4).collect();
            if hex.len() == 4
                && let Ok(v) = u32::from_str_radix(&hex, 16)
                && let Some(ch) = char::from_u32(v)
            {
                out.push(ch);
                i += 7;
                continue;
            }
        }
        if c[i] == '\\' && matches!(c.get(i + 1), Some('M' | 'm')) && c.get(i + 2) == Some(&'+') {
            // \M+nXXXX: multibyte character in a DBCS code page; not supported → replacement char.
            let tail: String = c.iter().skip(i + 3).take(5).collect();
            if tail.len() == 5 && tail.chars().all(|ch| ch.is_ascii_hexdigit()) {
                out.push('\u{FFFD}');
                i += 8;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// Replaces TEXT control codes: `%%d` °, `%%c` ⌀, `%%p` ±, `%%%` %, `%%nnn` character code;
/// `%%u`/`%%o` (underline/overline toggles) are removed.
pub fn text_control_codes(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        if c[i] == '%' && c.get(i + 1) == Some(&'%') {
            match c.get(i + 2).map(|ch| ch.to_ascii_lowercase()) {
                Some('d') => {
                    out.push('°');
                    i += 3;
                    continue;
                }
                Some('c') => {
                    out.push('⌀');
                    i += 3;
                    continue;
                }
                Some('p') => {
                    out.push('±');
                    i += 3;
                    continue;
                }
                Some('%') => {
                    out.push('%');
                    i += 3;
                    continue;
                }
                Some('u' | 'o') => {
                    i += 3;
                    continue;
                }
                Some(d) if d.is_ascii_digit() => {
                    let digits: String = c
                        .iter()
                        .skip(i + 2)
                        .take(3)
                        .take_while(|ch| ch.is_ascii_digit())
                        .collect();
                    if digits.len() == 3
                        && let Ok(v) = digits.parse::<u32>()
                        && let Some(ch) = char::from_u32(v)
                    {
                        out.push(ch);
                        i += 5;
                        continue;
                    }
                }
                _ => {}
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// Strips MTEXT formatting: `\P` → new line, `\~` → space, `\\ \{ \}` → literal, `{ }` grouping removed,
/// `\f…; \F…; \H…; \W…; \Q…; \T…; \A…; \C…; \c…; \p…;` removed, `\L \l \O \o \K \k` removed,
/// `\S a^b;` (stacking) → `a/b`.
pub fn strip_mtext(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '{' | '}' => i += 1,
            '\\' => {
                let Some(&k) = c.get(i + 1) else {
                    i += 1;
                    continue;
                };
                match k {
                    'P' | 'X' => {
                        out.push('\n');
                        i += 2;
                    }
                    'N' => {
                        out.push('\n');
                        i += 2;
                    }
                    '~' => {
                        out.push(' ');
                        i += 2;
                    }
                    '\\' | '{' | '}' => {
                        out.push(k);
                        i += 2;
                    }
                    'L' | 'l' | 'O' | 'o' | 'K' | 'k' => i += 2,
                    'f' | 'F' | 'H' | 'h' | 'W' | 'w' | 'Q' | 'q' | 'T' | 't' | 'A' | 'a' | 'C'
                    | 'c' | 'p' => {
                        // skip to ';'
                        let mut j = i + 2;
                        while j < c.len() && c[j] != ';' {
                            j += 1;
                        }
                        i = j + 1;
                    }
                    'S' => {
                        let mut j = i + 2;
                        while j < c.len() && c[j] != ';' {
                            let ch = c[j];
                            out.push(if ch == '^' || ch == '#' { '/' } else { ch });
                            j += 1;
                        }
                        i = j + 1;
                    }
                    _ => {
                        out.push(k);
                        i += 2;
                    }
                }
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codepages() {
        let d = Decoder::new("AC1015", Some("ANSI_1256"));
        assert_eq!(
            d.decode(&[0xDE, 0xD8, 0xDA, 0xC9]),
            ("قطعة".to_string(), false)
        );
        let d = Decoder::new("AC1015", None);
        assert_eq!(
            d.decode(&[b'G', b'r', 0xF6, 0xDF, b'e']),
            ("Größe".to_string(), true)
        );
        // valid UTF-8 wins over the declared code page
        let d = Decoder::new("AC1015", Some("ANSI_1252"));
        assert_eq!(d.decode("Größe".as_bytes()).0, "Größe");
        let d = Decoder::new("AC1032", None);
        assert!(!d.decode(&[0xFF]).1);
    }

    #[test]
    fn escapes_and_codes() {
        assert_eq!(unescape_unicode("A\\U+0642B"), "AقB");
        assert_eq!(unescape_unicode("\\U+12"), "\\U+12");
        assert_eq!(
            text_control_codes("45%%d %%c10 %%p0.1 100%%% %%uX%%u %%065"),
            "45° ⌀10 ±0.1 100% X A"
        );
        assert_eq!(strip_mtext("{\\fArial;Bend}\\Pup 90"), "Bend\nup 90");
        assert_eq!(
            strip_mtext("\\S1^2; \\{x\\} a\\~b \\H2.5x;big"),
            "1/2 {x} a b big"
        );
        assert_eq!(strip_mtext("trailing\\"), "trailing");
    }
}
