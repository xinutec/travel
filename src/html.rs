//! An email's HTML as text, for this app's own readers (`eurostar.rs`,
//! `trainline.rs`).

/// The email's HTML as one value per line: every tag a break, entities decoded.
pub fn lines(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut in_tag = false;
    let mut skip_depth: Option<String> = None;
    let mut tag = String::new();
    for ch in html.chars() {
        match (in_tag, ch) {
            (false, '<') => {
                in_tag = true;
                tag.clear();
                if skip_depth.is_none() {
                    out.push(std::mem::take(&mut text));
                } else {
                    text.clear();
                }
            }
            (true, '>') => {
                in_tag = false;
                let name = tag
                    .trim_start_matches('/')
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                // Style and script hold no text worth reading.
                if (name == "style" || name == "script" || name == "head") && !tag.starts_with('/')
                {
                    skip_depth = Some(name);
                } else if tag.starts_with('/') && skip_depth.as_deref() == Some(name.as_str()) {
                    skip_depth = None;
                }
            }
            (true, c) => tag.push(c),
            (false, c) => text.push(c),
        }
    }
    out.push(text);
    out.into_iter()
        .map(|l| {
            html_escape::decode_html_entities(&l)
                .replace('\u{a0}', " ")
                // Invisible characters mailers pad with (zero-width joiners,
                // the combining grapheme joiner): nothing a reader should see.
                .replace(
                    [
                        '\u{200b}', '\u{200c}', '\u{200d}', '\u{2060}', '\u{feff}', '\u{34f}',
                    ],
                    "",
                )
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|l| !l.is_empty())
        .collect()
}
