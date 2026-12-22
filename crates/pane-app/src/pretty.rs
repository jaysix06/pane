//! JSON laid out to be read: a value a line, indented by two spaces. Only the
//! space between tokens changes, so keys keep their order and numbers and
//! strings are exactly the file's.

use serde::de::IgnoredAny;

/// Deeper than this, or longer than this once indented, it stays as written.
const MAX_DEPTH: usize = 64;
const MAX_BYTES: usize = 64 << 20;

/// `text` laid out, or `None` to show it as written: it isn't JSON (or has
/// comments), or nests too deep. `truncated`: `text` is only the start of the
/// file, so it may stop anywhere.
pub fn json(text: &str, truncated: bool) -> Option<String> {
    // A number cut short ("1.") reads as a wrong one, not an unfinished one:
    // it's left out of the check.
    let cut_number = |c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E');
    let checked = if truncated { text.trim_end_matches(cut_number) } else { text };
    match serde_json::from_str::<IgnoredAny>(checked) {
        Ok(_) => {}
        Err(e) if truncated && e.is_eof() => {}
        Err(_) => return None,
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len() * 2);
    let mut depth = 0;
    let mut i = 0;
    while i < bytes.len() {
        if out.len() > MAX_BYTES {
            return None;
        }
        match bytes[i] {
            b' ' | b'\t' | b'\n' | b'\r' => i += 1,
            open @ (b'{' | b'[') => {
                out.push(open as char);
                i += 1;
                while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
                    i += 1;
                }
                // An empty one stays on its line.
                if let Some(&close @ (b'}' | b']')) = bytes.get(i) {
                    out.push(close as char);
                    i += 1;
                } else {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return None;
                    }
                    new_line(&mut out, depth);
                }
            }
            close @ (b'}' | b']') => {
                depth -= 1;
                new_line(&mut out, depth);
                out.push(close as char);
                i += 1;
            }
            b',' => {
                out.push(',');
                new_line(&mut out, depth);
                i += 1;
            }
            b':' => {
                out.push_str(": ");
                i += 1;
            }
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(bytes.len());
                out.push_str(&text[start..i]);
            }
            // A number, true, false or null.
            _ => {
                let start = i;
                while i < bytes.len() && !b" \t\r\n,:{}[]\"".contains(&bytes[i]) {
                    i += 1;
                }
                out.push_str(&text[start..i]);
            }
        }
    }
    Some(out)
}

fn new_line(out: &mut String, depth: usize) {
    out.push('\n');
    out.extend(std::iter::repeat_n("  ", depth));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lays_out_json_and_keeps_what_it_says() {
        let text = r#"{"z":1.10,"a":[1,{"b":"x, \"y\": {é}\\"}],"big":12345678901234567890123,"e":{ },"n":[],"z":null}"#;
        let expected = r#"{
  "z": 1.10,
  "a": [
    1,
    {
      "b": "x, \"y\": {é}\\"
    }
  ],
  "big": 12345678901234567890123,
  "e": {},
  "n": [],
  "z": null
}"#;
        assert_eq!(json(text, false).as_deref(), Some(expected));
        assert_eq!(json(expected, false).as_deref(), Some(expected), "laid out already");
        assert_eq!(json("\"alone\"\n", false).as_deref(), Some("\"alone\""));
    }

    #[test]
    fn a_file_cut_anywhere_is_still_laid_out() {
        let text = r#"{"a":[1.5e3,true,"é\u00e9\\"],"b":{"c":null}}"#;
        for (cut, _) in text.char_indices().skip(1) {
            let out = json(&text[..cut], true).unwrap_or_else(|| panic!("cut at {cut}"));
            let bare = |s: &str| s.split_whitespace().collect::<String>();
            assert_eq!(bare(&out), bare(&text[..cut]));
        }
        assert_eq!(json(r#"{"a":[1"#, false), None, "broken, not cut");
    }

    #[test]
    fn leaves_what_it_cannot_lay_out() {
        assert_eq!(json("", false), None);
        assert_eq!(json("not json", true), None);
        assert_eq!(json("{\"a\": 1, // why\n \"b\": 2}", false), None, "comments");
        assert_eq!(json(&"[".repeat(100_000), true), None, "too deep");
    }
}
