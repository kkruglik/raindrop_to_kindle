use crate::{domain::Content, ebook::Ebook};

pub(crate) fn build_digest_ts() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%d %H:%M:%S %Z")
        .to_string()
}

pub(crate) fn build_digest(content: &[Content], digest_ts: &str) -> Ebook {
    let digest_title = format!("{digest_ts}-digest");
    Ebook::new(&digest_title, &format!("{digest_title}.epub"), content)
}
