use crate::domain::Content;

#[derive(Debug)]
pub(crate) struct Ebook {
    pub(crate) filename: String,
    title: String,
    chapters: Vec<Chapter>,
}

#[derive(Debug)]
struct Chapter {
    title: String,
    text: String,
}

impl Ebook {
    pub fn new(title: &str, filename: &str, articles: &[Content]) -> Self {
        let chapters: Vec<Chapter> = articles
            .iter()
            .filter_map(|a| {
                a.text.clone().map(|text| Chapter {
                    title: a.title.clone(),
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

    pub fn to_html(&self) -> String {
        let title = escape(&self.title);

        let toc = self
            .chapters
            .iter()
            .enumerate()
            .map(|(i, c)| format!("<li><a href=\"#chapter-{i}\">{}</a></li>", escape(&c.title)))
            .collect::<Vec<_>>()
            .join("\n");

        let body = self
            .chapters
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let paragraphs = c
                    .text
                    .split("\n\n")
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(|p| format!("<p>{}</p>", escape(p)))
                    .collect::<Vec<_>>()
                    .join("\n");
                format!(
                    "<h2 id=\"chapter-{i}\">{}</h2>\n{paragraphs}",
                    escape(&c.title)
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
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(crate) fn build_digest_id() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%d %H:%M:%S %Z")
        .to_string()
}

pub(crate) fn build_digest(content: &[Content], digest_id: &str) -> Ebook {
    let digest_title = format!("{}-digest", digest_id);
    Ebook::new(
        digest_title.as_str(),
        format!("{}.html", digest_title).as_str(),
        content,
    )
}
