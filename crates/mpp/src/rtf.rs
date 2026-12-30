//! Notes: Microsoft Project keeps them as rich text (RTF), of which the plan takes the words.

use encoding_rs::Encoding;

/// Parts of rich text that hold no words of the note.
const ASIDE: [&str; 9] = ["fonttbl", "colortbl", "stylesheet", "info", "pict", "object", "header", "footer", "listtable"];

/// How deep groups may lie in each other before the rest is taken as it comes.
const DEEPEST: usize = 200;

/// The alphabet of a font by its number in rich text (Windows' "character set").
fn alphabet(charset: u32) -> Option<&'static Encoding> {
    use encoding_rs::*;
    Some(match charset {
        0 => WINDOWS_1252,
        77 => MACINTOSH,
        128 => SHIFT_JIS,
        129 | 130 => EUC_KR,
        134 => GBK,
        136 => BIG5,
        161 => WINDOWS_1253,
        162 => WINDOWS_1254,
        163 => WINDOWS_1258,
        177 => WINDOWS_1255,
        178 => WINDOWS_1256,
        186 => WINDOWS_1257,
        204 => WINDOWS_1251,
        222 => WINDOWS_874,
        238 => WINDOWS_1250,
        _ => return None,
    })
}

/// The alphabet of a Windows code page, as `\ansicpg` names it.
fn code_page(number: u32) -> Option<&'static Encoding> {
    use encoding_rs::*;
    Some(match number {
        874 => WINDOWS_874,
        932 => SHIFT_JIS,
        936 => GBK,
        949 => EUC_KR,
        950 => BIG5,
        1250 => WINDOWS_1250,
        1251 => WINDOWS_1251,
        1252 => WINDOWS_1252,
        1253 => WINDOWS_1253,
        1254 => WINDOWS_1254,
        1255 => WINDOWS_1255,
        1256 => WINDOWS_1256,
        1257 => WINDOWS_1257,
        1258 => WINDOWS_1258,
        65001 => UTF_8,
        _ => return None,
    })
}

#[derive(Clone)]
struct Group {
    /// Nothing in it is part of the note.
    aside: bool,
    fonts: bool,
    font: u32,
    /// How many signs stand in for a letter written by its number, for programs that do not know it.
    stand_in: u32,
}

struct Words {
    out: String,
    /// Letters written as bytes, until it is clear where they end: one may take two.
    bytes: Vec<u8>,
    alphabet: &'static Encoding,
    /// The first half of a letter that takes two numbers.
    half: Option<u16>,
}

impl Words {
    fn settle(&mut self) {
        if !self.bytes.is_empty() {
            let (text, _) = self.alphabet.decode_without_bom_handling(&self.bytes);
            self.out.push_str(&text);
            self.bytes.clear();
        }
        if self.half.take().is_some() {
            self.out.push(char::REPLACEMENT_CHARACTER);
        }
    }
    fn push(&mut self, c: char) {
        self.settle();
        self.out.push(c);
    }
    fn byte(&mut self, b: u8, alphabet: &'static Encoding) {
        if self.half.is_some() || !std::ptr::eq(alphabet, self.alphabet) {
            self.settle();
        }
        self.alphabet = alphabet;
        self.bytes.push(b);
    }
    fn unit(&mut self, unit: u16) {
        if let (Some(high), 0xdc00..=0xdfff) = (self.half, unit) {
            self.half = None;
            self.out.extend(char::decode_utf16([high, unit]).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
            return;
        }
        self.settle();
        match unit {
            0xd800..=0xdbff => self.half = Some(unit),
            _ => self.out.push(char::from_u32(unit.into()).unwrap_or(char::REPLACEMENT_CHARACTER)),
        }
    }
}

/// The words of a note. Text that is not rich text is taken as it stands.
pub fn plain(raw: &[u8]) -> String {
    let raw = &raw[..raw.iter().position(|b| *b == 0).unwrap_or(raw.len())];
    if !raw.starts_with(b"{\\rtf") {
        return String::from_utf8_lossy(raw).trim_end().to_string();
    }
    let mut w = Words { out: String::new(), bytes: vec![], alphabet: encoding_rs::WINDOWS_1252, half: None };
    let mut page = encoding_rs::WINDOWS_1252;
    let mut fonts: std::collections::HashMap<u32, &'static Encoding> = Default::default();
    let mut now = Group { aside: false, fonts: false, font: 0, stand_in: 1 };
    let mut above: Vec<Group> = vec![];
    // Signs still to pass over after a letter written by its number.
    let mut pass = 0u32;
    let mut i = 0;
    while let Some(&b) = raw.get(i) {
        i += 1;
        match b {
            b'{' => {
                pass = 0;
                if above.len() < DEEPEST {
                    above.push(now.clone());
                }
            }
            b'}' => {
                pass = 0;
                match above.pop() {
                    Some(g) => now = g,
                    None => break,
                }
            }
            b'\r' | b'\n' => {}
            b'\\' => {
                let Some(&c) = raw.get(i) else { break };
                if !c.is_ascii_alphabetic() {
                    i += 1;
                    if c == b'*' {
                        now.aside = true;
                        continue;
                    }
                    let byte = (c == b'\'').then(|| {
                        let hex = raw.get(i..i + 2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
                        i = (i + 2).min(raw.len());
                        hex
                    });
                    if pass > 0 {
                        pass -= 1;
                        continue;
                    }
                    if now.aside {
                        continue;
                    }
                    match (c, byte.flatten()) {
                        (_, Some(b)) => w.byte(b, fonts.get(&now.font).copied().unwrap_or(page)),
                        (b'~', _) => w.push('\u{a0}'),
                        (b'_', _) => w.push('\u{2011}'),
                        (b'\\' | b'{' | b'}', _) => w.push(c.into()),
                        (b'\r' | b'\n', _) => w.push('\n'),
                        _ => {}
                    }
                    continue;
                }
                let from = i;
                while raw.get(i).is_some_and(u8::is_ascii_alphabetic) {
                    i += 1;
                }
                let word = std::str::from_utf8(&raw[from..i]).unwrap_or_default();
                let digits = i;
                if raw.get(i) == Some(&b'-') && raw.get(i + 1).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                while raw.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                let number: Option<i64> = std::str::from_utf8(&raw[digits..i]).ok().and_then(|n| n.parse().ok());
                let positive = number.and_then(|n| u32::try_from(n).ok());
                if raw.get(i) == Some(&b' ') {
                    i += 1;
                }
                if pass > 0 && word != "u" {
                    pass -= 1;
                    continue;
                }
                match word {
                    _ if ASIDE.contains(&word) => {
                        now.aside = true;
                        now.fonts = word == "fonttbl";
                    }
                    "ansicpg" => page = positive.and_then(code_page).unwrap_or(page),
                    "f" => now.font = positive.unwrap_or(0),
                    "fcharset" if now.fonts => {
                        if let Some(a) = positive.and_then(alphabet) {
                            fonts.insert(now.font, a);
                        }
                    }
                    "uc" => now.stand_in = positive.unwrap_or(1).min(16),
                    "bin" => i = i.saturating_add(positive.unwrap_or(0) as usize).min(raw.len()),
                    _ if now.aside => {}
                    "u" => {
                        // Below zero for the upper half: 16 bits with a sign.
                        w.unit(number.unwrap_or(0xfffd) as u16);
                        pass = now.stand_in;
                    }
                    "par" | "line" | "sect" | "page" | "row" => w.push('\n'),
                    "tab" | "cell" => w.push('\t'),
                    "endash" => w.push('\u{2013}'),
                    "emdash" => w.push('\u{2014}'),
                    "lquote" => w.push('\u{2018}'),
                    "rquote" => w.push('\u{2019}'),
                    "ldblquote" => w.push('\u{201c}'),
                    "rdblquote" => w.push('\u{201d}'),
                    "bullet" => w.push('\u{2022}'),
                    "emspace" => w.push('\u{2003}'),
                    "enspace" => w.push('\u{2002}'),
                    _ => {}
                }
            }
            _ if pass > 0 => pass -= 1,
            _ if now.aside => {}
            _ if b < 0x80 => w.push(b.into()),
            _ => w.byte(b, fonts.get(&now.font).copied().unwrap_or(page)),
        }
    }
    w.settle();
    // The end of the last paragraph is no empty line after it.
    w.out.strip_suffix('\n').unwrap_or(&w.out).to_string()
}

/// Words as rich text, the way Microsoft Project writes notes without any formatting.
pub fn rich(words: &str) -> Vec<u8> {
    let mut out = String::from(
        "{\\rtf1\\ansi\\ansicpg1252\\deff0\\nouicompat\\deflang1033{\\fonttbl{\\f0\\fnil\\fcharset0 Segoe UI;}}\r\n\\viewkind4\\uc1 \r\n\\pard\\f0\\fs20 ",
    );
    for c in words.replace("\r\n", "\n").chars() {
        match c {
            '\n' | '\r' => out.push_str("\\par\r\n"),
            '\t' => out.push_str("\\tab "),
            '\\' | '{' | '}' => out.extend(['\\', c]),
            ' '..='~' => out.push(c),
            _ => c.encode_utf16(&mut [0; 2]).iter().for_each(|u| out.push_str(&format!("\\u{}?", *u as i16))),
        }
    }
    out.push_str("\\par\r\n}\r\n\0");
    out.into_bytes()
}

/// Whether rich text has more to it than words: a picture, bold letters, colours, a list.
pub fn formatted(raw: &[u8]) -> bool {
    // Two backslashes stand for one in the words.
    let text = String::from_utf8_lossy(raw).replace("\\\\", "");
    let more = ["\\pict", "\\object", "\\b ", "\\i ", "\\ul", "\\strike", "\\cf", "\\highlight", "\\pntext", "\\field"];
    more.iter().any(|m| text.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_written_as_rich_text_come_back() {
        for words in ["Call the supplier", "First line\nSecond\n\nFourth", "Tab\there {braces} back\\slash", "café – 计划 😀 שלום", "\\par is no end", "1 \\u233? 2"] {
            assert_eq!(plain(&rich(words)), words);
            assert!(!formatted(&rich(words)), "{words}");
        }
    }

    #[test]
    fn the_words_of_rich_text() {
        let note = |body: &str| {
            plain(format!(r"{{\rtf1\ansi\ansicpg1252\deff0{{\fonttbl{{\f0\fcharset0 Segoe UI;}}{{\f1\fcharset134 YaHei;}}}}{{\*\generator Riched20;}}\uc1\pard\f0 {body}\par}}").as_bytes())
        };
        assert_eq!(note("One"), "One");
        assert_eq!(note(r"One\par\par Two\tab x\line y"), "One\n\nTwo\tx\ny");
        assert_eq!(note(r"caf\u233? \endash  \'e9 \f1\'bc\'c6\'bb\'ae\f0  \u-10179?\u-8703?"), "caf\u{e9} \u{2013} \u{e9} \u{8ba1}\u{5212} \u{1f601}");
        assert_eq!(note(r"{\b bold} \{a\\b\} {\uc2\u8364\'80\'81}!"), "bold {a\\b} \u{20ac}!");
        assert_eq!(note(r"a{\pict 0102}b{\*\unknown c}d"), "abd");
    }

    #[test]
    fn plain_text_and_broken_rich_text() {
        assert_eq!(plain(b"just words\0\0"), "just words");
        assert_eq!(plain(b""), "");
        for broken in [&b"{\\rtf1"[..], b"{\\rtf1\\", b"{\\rtf1\\'", b"{\\rtf1\\'z", b"{\\rtf1 a}}}}b", b"{\\rtf1\\bin99999999999 a", b"{\\rtf1\\u-", b"{\\rtf1\\u55357 x"] {
            plain(broken);
        }
        plain(&[b"{\\rtf1".as_slice(), &[b'{'; 100_000]].concat());
    }
}
