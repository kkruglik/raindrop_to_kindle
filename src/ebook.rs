use dom_query::{Document, NodeRef};
use epub_builder::{EpubBuilder, EpubContent, EpubVersion, ReferenceType, ZipLibrary};

use crate::domain::Content;

const COVER_JPG: &[u8] = include_bytes!("../assets/cover.jpg");

// Kindle's own monospace font lacks glyphs that code blocks often contain (box drawing from
// `tree` output, arrows), and some Kindle renderers ignore `monospace` for `pre` entirely.
// The embedded font covers Latin, Cyrillic, box drawing and arrows. License: assets/fonts/DejaVu-LICENSE.
const CODE_FONT_TTF: &[u8] = include_bytes!("../assets/fonts/DejaVuSansMono.ttf");
const CODE_FONT_PATH: &str = "fonts/DejaVuSansMono.ttf";

// Without styles Kindle renders `<h1>` huge: a long article title takes the whole page.
// `pre` wraps long code lines instead of cutting them off at the screen edge.
// The font url is relative to stylesheet.css, which sits next to the `fonts/` folder.
const STYLESHEET: &str = r#"
@font-face { font-family: "DejaVu Sans Mono"; src: url("fonts/DejaVuSansMono.ttf"); }
h1 { font-size: 1.3em; line-height: 1.2; margin: 0 0 0.3em 0; }
h2 { font-size: 1.15em; }
h3 { font-size: 1.05em; }
p.meta { font-size: 0.8em; font-style: italic; color: #808080; margin: 0 0 0.8em 0; }
hr.header-end { border: 0; border-top: 1px solid #999999; margin: 0 0 1.5em 0; }
pre { white-space: pre-wrap; font-size: 0.8em; }
pre, code { font-family: "DejaVu Sans Mono", monospace; }
"#;

// Elements that are dropped together with their content:
// scripts and forms make no sense in a book, `svg`/`math` need XML namespaces,
// and remote images can't be loaded by an e-reader.
const SKIPPED_ELEMENTS: &[&str] = &[
    "script", "style", "noscript", "template", "iframe", "object", "embed", "form", "input",
    "button", "select", "textarea", "svg", "math", "img", "picture", "video", "audio", "canvas",
];

// HTML elements without a closing tag. In XHTML they must be self-closed: `<br/>`.
const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

#[derive(Debug)]
pub(crate) struct Ebook {
    pub(crate) filename: String,
    title: String,
    chapters: Vec<Chapter>,
}

#[derive(Debug)]
struct Chapter {
    title: String,
    url: String,
    text: String,
}

impl Ebook {
    pub fn new(title: &str, filename: &str, articles: &[Content]) -> Self {
        let chapters: Vec<Chapter> = articles
            .iter()
            .filter_map(|a| {
                a.text.clone().map(|text| Chapter {
                    title: a.title.clone(),
                    url: a.url.clone(),
                    text,
                })
            })
            .collect();
        Ebook {
            title: title.to_string(),
            filename: filename.to_string(),
            chapters,
        }
    }

    #[allow(dead_code)]
    pub fn to_html(&self) -> String {
        let title = escape_text(&self.title);

        let toc = self
            .chapters
            .iter()
            .enumerate()
            .map(|(i, c)| {
                format!(
                    "<li><a href=\"#chapter-{i}\">{}</a></li>",
                    escape_text(&c.title)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        let body = self
            .chapters
            .iter()
            .enumerate()
            .map(|(i, c)| {
                // `c.text` is already cleaned article HTML from the scraper, so it goes in as is.
                // Escaping or splitting it would break `<pre>` code blocks.
                format!(
                    "<h2 id=\"chapter-{i}\">{}</h2>\n{}",
                    escape_text(&c.title),
                    c.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n");

        format!(
            r#"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<title>{title}</title>
</head>
<body>
<h1>{title}</h1>
<ol>
{toc}
</ol>
{body}
</body>
</html>"#
        )
    }

    pub fn to_epub(&self) -> Result<Vec<u8>, epub_builder::Error> {
        let mut builder = EpubBuilder::new(ZipLibrary::new()?)?;
        builder.epub_version(EpubVersion::V30);
        builder.metadata("title", self.title.as_str())?;
        builder.metadata("author", "raindrop_to_kindle")?;
        builder.metadata("lang", "ru")?;
        builder.add_cover_image("cover.jpg", COVER_JPG, "image/jpeg")?;
        builder.add_resource(CODE_FONT_PATH, CODE_FONT_TTF, "font/ttf")?;
        builder.stylesheet(STYLESHEET.as_bytes())?;
        builder.inline_toc();

        for (i, chapter) in self.chapters.iter().enumerate() {
            builder.add_content(
                EpubContent::new(
                    format!("chapter_{}.xhtml", i + 1),
                    chapter_xhtml(chapter).as_bytes(),
                )
                .title(chapter.title.as_str())
                .reftype(ReferenceType::Text),
            )?;
        }

        let mut out = Vec::new();
        builder.generate(&mut out)?;
        Ok(out)
    }
}

// One chapter = one XHTML file inside the EPUB.
// `chapter.text` is article HTML from the scraper. It is not valid XML
// (`<br>`, `<img>`, `&nbsp;`), so it is parsed and written back as XHTML.
fn chapter_xhtml(chapter: &Chapter) -> String {
    let title = escape_text(&chapter.title);
    let url = escape_attr(&chapter.url);
    let source = escape_text(&source_name(&chapter.url));
    let minutes = reading_minutes(&Document::from(chapter.text.as_str()).root().text());
    let body = html_to_xhtml(&chapter.text);

    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml">
<head>
<title>{title}</title>
<link rel="stylesheet" type="text/css" href="stylesheet.css"/>
</head>
<body>
<h1>{title}</h1>
<p class="meta">Source: <a href="{url}">{source}</a> · {minutes} min read</p>
<hr class="header-end"/>
{body}
</body>
</html>"#
    )
}

// "https://www.habr.com/ru/articles/1/" -> "habr.com". Falls back to the full url.
fn source_name(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))
        .unwrap_or_else(|| url.to_string())
}

// Average reading speed for non-fiction is about 200 words per minute.
// Code blocks are counted as normal text: they read slower, so the estimate is on the low side.
const WORDS_PER_MINUTE: usize = 200;

fn reading_minutes(plain_text: &str) -> usize {
    let words = plain_text.split_whitespace().count();
    words.div_ceil(WORDS_PER_MINUTE).max(1)
}

fn html_to_xhtml(html: &str) -> String {
    let document = Document::from(html);
    let mut out = String::new();
    if let Some(body) = document.body() {
        for child in body.children() {
            write_node(&child, &mut out);
        }
    }
    out
}

fn write_node(node: &NodeRef, out: &mut String) {
    if node.is_text() {
        out.push_str(&escape_text(&node.text()));
        return;
    }
    // comments, doctype and other non-element nodes are dropped
    if !node.is_element() {
        return;
    }
    let Some(name) = node.node_name() else {
        return;
    };
    let name: &str = &name;

    if SKIPPED_ELEMENTS.contains(&name) {
        return;
    }
    // a tag name that is not valid in XML: drop the tag, keep its content
    if !is_xml_name(name) {
        for child in node.children() {
            write_node(&child, out);
        }
        return;
    }

    out.push('<');
    out.push_str(name);
    for attr in node.attrs() {
        let attr_name: &str = &attr.name.local;
        // `on*` are JS event handlers, names like `xml:lang` or `@click` are not valid XML
        if !is_xml_name(attr_name) || attr_name.starts_with("on") {
            continue;
        }
        out.push(' ');
        out.push_str(attr_name);
        out.push_str("=\"");
        out.push_str(&escape_attr(&attr.value));
        out.push('"');
    }

    if VOID_ELEMENTS.contains(&name) {
        out.push_str("/>");
        return;
    }

    out.push('>');
    for child in node.children() {
        write_node(&child, out);
    }
    out.push_str("</");
    out.push_str(name);
    out.push('>');
}

// Stricter than the XML spec on purpose: ASCII only, no `:`.
fn is_xml_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

// XML 1.0 forbids control characters except tab, newline and carriage return.
fn is_xml_char(c: char) -> bool {
    !c.is_control() || matches!(c, '\t' | '\n' | '\r')
}

fn escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().filter(|c| is_xml_char(*c)) {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

fn escape_attr(s: &str) -> String {
    escape_text(s).replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::{html_to_xhtml, reading_minutes};

    #[test]
    fn rounds_reading_time_up() {
        assert_eq!(reading_minutes(""), 1);
        assert_eq!(reading_minutes(&"word ".repeat(200)), 1);
        assert_eq!(reading_minutes(&"word ".repeat(201)), 2);
    }

    #[test]
    fn converts_html_to_xhtml() {
        let html = r#"<div id="readability-page-1"><p>a&nbsp;b<br>c</p><hr><img src="x.png"><pre><code>if a &lt; b {}</code></pre><script>alert(1)</script><!-- note --></div>"#;
        let xhtml = html_to_xhtml(html);
        assert_eq!(
            xhtml,
            "<div id=\"readability-page-1\"><p>a\u{a0}b<br/>c</p><hr/><pre><code>if a &lt; b {}</code></pre></div>"
        );
    }
}
