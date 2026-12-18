use lettre::{
    Message,
    message::{Attachment, Mailbox, MultiPart, header::ContentType},
};

use crate::{digest::Ebook, domain::KindleEmail};

pub(crate) fn build_email(
    sender: Mailbox,
    recipient: &KindleEmail,
    ebook: &Ebook,
) -> Result<Message, lettre::error::Error> {
    let attachment =
        Attachment::new(ebook.filename.clone()).body(ebook.to_html(), ContentType::TEXT_HTML);
    let email = Message::builder()
        .from(sender)
        .to(recipient.to_mailbox())
        .subject("Your raindrop digest")
        .multipart(MultiPart::mixed().singlepart(attachment))?;

    //TODO: remove after testing
    // std::fs::write("debug.eml", email.formatted())?;
    Ok(email)
}
