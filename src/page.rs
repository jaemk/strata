//! Builds the interactive page: one HTML file with everything in it.

use std::fmt::Write;

use crate::section::Section;

const HTML: &str = include_str!("../web/index.html");
const STYLE: &str = include_str!("../web/style.css");
const MODEL: &str = include_str!("../web/section.js");
const APP: &str = include_str!("../web/app.js");
const FONT: &[u8] = include_bytes!("../web/archivo.woff2");

const DATA_SLOT: &str = "<!--strata-data-->";
const STYLE_LINK: &str = r#"<link rel="stylesheet" href="style.css" />"#;
const SCRIPT_TAG: &str = r#"<script type="module" src="app.js"></script>"#;
const FONT_URL: &str = r#"url("archivo.woff2")"#;
const IMPORT: &str =
    r#"import { Section, spacedAges, spacedReleases, weights } from "./section.js";"#;

pub fn json(section: &Section) -> String {
    serde_json::to_string(section).expect("a section is plain data")
}

/// The page with its style, scripts, font, and the section inside, so that it
/// opens without a server.
pub fn standalone(section: &Section) -> String {
    let font = format!("url(\"data:font/woff2;base64,{}\")", base64(FONT));
    let style = STYLE.replacen(FONT_URL, &font, 1);
    // One module instead of two: the model's exports become plain names.
    let model = MODEL.replace("\nexport ", "\n");
    let app = APP.replacen(IMPORT, "", 1);
    // A `<` could end the script element early. JSON lets it be escaped.
    let data = json(section).replace('<', "\\u003c");

    let mut data_tag = String::new();
    let _ = write!(
        data_tag,
        "<script type=\"application/json\" id=\"data\">{data}</script>"
    );
    // The data goes in last: it may hold any text, including a slot's.
    HTML.replacen(STYLE_LINK, &format!("<style>\n{style}</style>"), 1)
        .replacen(
            SCRIPT_TAG,
            &format!("<script type=\"module\">\n{model}{app}</script>"),
            1,
        )
        .replacen(DATA_SLOT, &data_tag, 1)
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .chain(&[0, 0])
            .take(3)
            .fold(0u32, |n, b| n << 8 | u32::from(*b));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(DIGITS[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::section::Bed;

    fn section(subject: &str) -> Section {
        Section {
            name: "x".to_string(),
            url: None,
            head: "a".to_string(),
            parts: vec!["src".to_string()],
            beds: vec![Bed {
                id: "a".to_string(),
                time: 0,
                subject: subject.to_string(),
            }],
            ages: Vec::new(),
            changes: vec![vec![0, 0, 1]],
            releases: Vec::new(),
            finds: Vec::new(),
        }
    }

    #[test]
    fn everything_is_inside_the_page() {
        assert_eq!(HTML.matches(DATA_SLOT).count(), 1);
        assert_eq!(HTML.matches(STYLE_LINK).count(), 1);
        assert_eq!(HTML.matches(SCRIPT_TAG).count(), 1);
        assert_eq!(STYLE.matches(FONT_URL).count(), 1);
        assert_eq!(APP.matches(IMPORT).count(), 1);
        let page = standalone(&section("first"));
        for outside in [
            "href=\"style.css\"",
            "src=\"app.js\"",
            "section.js",
            "archivo.woff2",
            "strata.wasm",
        ] {
            assert!(!page.contains(outside), "{outside}");
        }
        assert!(!page.contains("\nexport "));
        assert!(page.contains("class Section"));
    }

    #[test]
    fn repo_text_cannot_close_the_script_element() {
        let page = standalone(&section("</script><script>alert(1)</script>"));
        assert!(!page.contains("<script>alert"));
        assert!(page.contains(r"\u003c/script>\u003cscript>alert(1)"));
    }

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
    }
}
