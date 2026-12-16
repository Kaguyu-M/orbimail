//! Text of the RTF bodies kept by Outlook, and old Windows encodings.

/// Text in a Windows code page.
pub fn decode(b: &[u8], page: i64) -> String {
    use encoding_rs as e;
    if matches!(page, 0 | 20127 | 65001)
        && let Ok(s) = std::str::from_utf8(b)
    {
        return s.to_string();
    }
    let enc = match page {
        874 => e::WINDOWS_874,
        932 => e::SHIFT_JIS,
        936 => e::GBK,
        949 => e::EUC_KR,
        950 => e::BIG5,
        1250 => e::WINDOWS_1250,
        1251 => e::WINDOWS_1251,
        1253 => e::WINDOWS_1253,
        1254 => e::WINDOWS_1254,
        1255 => e::WINDOWS_1255,
        1256 => e::WINDOWS_1256,
        1257 => e::WINDOWS_1257,
        1258 => e::WINDOWS_1258,
        20866 => e::KOI8_R,
        28592 => e::ISO_8859_2,
        28595 => e::ISO_8859_5,
        28605 => e::ISO_8859_15,
        50220..=50222 => e::ISO_2022_JP,
        51932 => e::EUC_JP,
        54936 => e::GB18030,
        65001 => e::UTF_8,
        _ => e::WINDOWS_1252,
    };
    enc.decode_without_bom_handling(b).0.into_owned()
}

#[derive(Clone, Copy)]
struct Group {
    /// destination that is not text: fonts, colours, pictures…
    skip: bool,
    /// \htmlrtf … \htmlrtf0: only meant for RTF readers
    hidden: bool,
    /// number of characters that follow \u and repeat it
    uc: usize,
}

struct Out {
    text: String,
    /// bytes of "\'hh", decoded together: one character may take two
    bytes: Vec<u8>,
    page: i64,
}

impl Out {
    fn add(&mut self, g: Group, s: &str) {
        if !self.bytes.is_empty() {
            self.text += &decode(&std::mem::take(&mut self.bytes), self.page);
        }
        if !g.skip && !g.hidden {
            self.text += s;
        }
    }
}

/// Text of an RTF document; (true, HTML) when it wraps the HTML of the message ("\fromhtml1").
pub fn from_rtf(rtf: &str) -> (bool, String) {
    let is_html = rtf.contains("\\fromhtml");
    let b = rtf.as_bytes();
    let mut out = Out { text: String::new(), bytes: vec![], page: 1252 };
    let mut g = Group { skip: false, hidden: false, uc: 1 };
    let mut stack = vec![];
    // "\*": the next word names a destination to ignore when it is unknown
    let mut star = false;
    // characters left to ignore after a \u
    let mut eat = 0usize;
    // first half of a character outside the basic plane
    let mut high = None;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'{' => {
                out.add(g, "");
                stack.push(g);
                (star, eat) = (false, 0);
                i += 1;
            }
            b'}' => {
                out.add(g, "");
                g = stack.pop().unwrap_or(g);
                eat = 0;
                i += 1;
            }
            b'\r' | b'\n' => i += 1,
            b'\\' if b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) => {
                let s = i + 1;
                i = s + b[s..].iter().take_while(|c| c.is_ascii_alphabetic()).count();
                let word = &rtf[s..i];
                let s = i;
                i += usize::from(b.get(i) == Some(&b'-'));
                i += b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
                let n: Option<i64> = rtf[s..i].parse().ok();
                i += usize::from(b.get(i) == Some(&b' '));
                match word {
                    "htmltag" => (g.skip, g.hidden) = (false, false),
                    "htmlrtf" => {
                        out.add(g, "");
                        g.hidden = n != Some(0);
                    }
                    "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "object" | "header" | "footer" | "mhtmltag" => g.skip = true,
                    "ansicpg" => out.page = n.filter(|p| *p > 0).unwrap_or(out.page),
                    "uc" => g.uc = n.unwrap_or(1).clamp(0, 8) as usize,
                    "u" => {
                        let u = n.unwrap_or(63) as u16;
                        if (0xD800..0xDC00).contains(&u) {
                            high = Some(u);
                        } else {
                            let l: Vec<u16> = high.take().into_iter().chain([u]).collect();
                            out.add(g, &String::from_utf16_lossy(&l));
                        }
                        eat = g.uc;
                    }
                    "par" | "line" => out.add(g, "\r\n"),
                    "tab" => out.add(g, "\t"),
                    "lquote" => out.add(g, "‘"),
                    "rquote" => out.add(g, "’"),
                    "ldblquote" => out.add(g, "“"),
                    "rdblquote" => out.add(g, "”"),
                    "bullet" => out.add(g, "•"),
                    "endash" => out.add(g, "–"),
                    "emdash" => out.add(g, "—"),
                    _ if star => g.skip = true,
                    _ => {}
                }
                star = false;
            }
            b'\\' => {
                let c = b.get(i + 1).copied().unwrap_or(0);
                i += 2;
                match c {
                    b'\'' => {
                        let h = rtf.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
                        i += 2;
                        match h {
                            _ if eat > 0 => eat -= 1,
                            Some(h) if !g.skip && !g.hidden => out.bytes.push(h),
                            _ => {}
                        }
                    }
                    b'*' => star = true,
                    b'~' => out.add(g, if is_html { "&nbsp;" } else { "\u{a0}" }),
                    b'_' => out.add(g, "-"),
                    b'\\' => out.add(g, "\\"),
                    b'{' => out.add(g, "{"),
                    b'}' => out.add(g, "}"),
                    _ => {}
                }
            }
            _ => {
                // up to the next special character: always the start of a character
                let s = i;
                i += b[i..].iter().take_while(|c| !matches!(c, b'\\' | b'{' | b'}' | b'\r' | b'\n')).count();
                let t = &rtf[s..i];
                let skip = t.chars().take(eat).map(char::len_utf8).sum::<usize>();
                eat = eat.saturating_sub(t.chars().count());
                out.add(g, &t[skip..]);
            }
        }
    }
    out.add(g, "");
    (is_html, out.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_inside() {
        let (h, t) = from_rtf(
            r"{\rtf1\ansi\ansicpg1252\fromhtml1 \deff0{\fonttbl{\f0\fswiss Arial;}}{\colortbl\red0;}{\*\generator X;}
{\*\htmltag64 <p>}\htmlrtf {\htmlrtf0 Bonjour {\*\htmltag84 <b>}\htmlrtf {\b \htmlrtf0 \'e9t\'e9\htmlrtf }\htmlrtf0 {\*\htmltag92 </b>} \u8364? \{x\}{\*\htmltag72 </p>}\htmlrtf\par}\htmlrtf0}",
        );
        assert!(h);
        assert_eq!(t, "<p>Bonjour <b>été</b> € {x}</p>");
    }

    #[test]
    fn plain_text() {
        assert_eq!(from_rtf(r"{\rtf1\ansi{\fonttbl{\f0 A;}}\f0 Un\par Deux \u-10179?\u-8704? \u233\'e9e}"), (false, "Un\r\nDeux 😀 ée".into()));
        assert_eq!(from_rtf(r"{\rtf1\ansi\ansicpg932 \'82\'a0}").1, "あ");
        // damaged documents
        for x in ["{\\rtf1\\u", "}}}\\'", "\\'é", "\\", "{\\*\\", "\\u8364"] {
            from_rtf(x);
        }
    }
}
