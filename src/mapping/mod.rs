pub mod academic;
pub mod assessment;
pub mod classroom;
pub mod time;

use lmspec::common::v1::{
    Content, ContentBlock, LinkContent, ResourceKind, ResourceMetadata, TextContent, TextFormat,
    content_block::Block,
};
use url::Url;

use crate::{google::models::Attachment, identity::Identity, mapping::time::timestamp};

/// Metadata with the link and times that most Google records carry.
fn metadata(
    identity: &Identity,
    kind: ResourceKind,
    id: String,
    link: Option<&str>,
    created: Option<&str>,
    updated: Option<&str>,
) -> ResourceMetadata {
    ResourceMetadata {
        web_url: safe_url(link),
        created_at: timestamp(created),
        updated_at: timestamp(updated),
        ..identity.metadata(kind, id)
    }
}

fn safe_url(url: Option<&str>) -> Option<String> {
    let url = Url::parse(url?).ok()?;
    (url.scheme() == "https" && url.username().is_empty() && url.password().is_none())
        .then(|| url.into())
}

/// Plain text followed by the attachments that have a safe link.
fn content(text: Option<&str>, attachments: &[Attachment]) -> Option<Content> {
    let text = text.filter(|text| !text.trim().is_empty()).map(|text| {
        Block::Text(TextContent {
            format: TextFormat::Plain as i32,
            body: text.to_owned(),
        })
    });
    let blocks: Vec<_> = text
        .into_iter()
        .chain(attachments.iter().filter_map(link).map(Block::Link))
        .map(|block| ContentBlock { block: Some(block) })
        .collect();
    (!blocks.is_empty()).then_some(Content { blocks })
}

fn link(attachment: &Attachment) -> Option<LinkContent> {
    let (url, title) = if let Some(file) = &attachment.drive_file {
        let file = file.drive_file.as_ref()?;
        (&file.alternate_link, &file.title)
    } else if let Some(video) = &attachment.youtube_video {
        (&video.alternate_link, &video.title)
    } else if let Some(link) = attachment
        .link
        .as_ref()
        .or(attachment.gem.as_ref())
        .or(attachment.notebook.as_ref())
    {
        (&link.url, &link.title)
    } else {
        let form = attachment.form.as_ref()?;
        (&form.form_url, &form.title)
    };
    Some(LinkContent {
        url: safe_url(url.as_deref())?,
        title: title.clone(),
        description: None,
    })
}
