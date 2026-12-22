use anyhow::Context;
use lettre::{
    Message,
    message::{Attachment, Mailbox, MultiPart, header::ContentType},
};

use crate::{domain::KindleEmail, ebook::Ebook};

pub(crate) fn build_email(
    sender: Mailbox,
    recipient: &KindleEmail,
    ebook: &Ebook,
) -> anyhow::Result<Message> {
    let epub = ebook.to_epub().context("failed to build epub")?;
    let content_type = ContentType::parse("application/epub+zip")
        .context("failed to parse epub content type")?;
    let attachment = Attachment::new(ebook.filename.clone()).body(epub, content_type);
    let email = Message::builder()
        .from(sender)
        .to(recipient.to_mailbox())
        .subject("Your raindrop digest")
        .multipart(MultiPart::mixed().singlepart(attachment))
        .context("failed to build email message")?;

    //TODO: remove after testing
    // std::fs::write("debug.eml", email.formatted())?;
    Ok(email)
}
