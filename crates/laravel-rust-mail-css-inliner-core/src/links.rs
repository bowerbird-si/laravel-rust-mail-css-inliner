//! HTML5-accurate extraction of `<link rel="stylesheet" href="...">` tags in document order.

use std::cell::RefCell;

use html5ever::local_name;
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};

/// A `<link rel="stylesheet">` tag discovered in an HTML document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StylesheetLink {
    /// Value of the `href` attribute, or `None` if absent.
    pub(crate) href: Option<String>,
}

/// Extracts every `<link rel="stylesheet">` tag in exact document order using the HTML5 tokenizer.
///
/// Matches PHP `fedeisas/laravel-mail-css-inliner`'s strict `rel === "stylesheet"` check while
/// ignoring `<link>` tags inside HTML comments, `<script>`, `<style>`, `<textarea>`, `<title>`,
/// `<iframe>`, `<noembed>`, `<noframes>`, and `<xmp>`.
///
/// Stops early once `limit + 1` links are seen so adversarial inputs cannot allocate unbounded lists.
pub(crate) fn extract_stylesheet_links(html: &str, limit: usize) -> Vec<StylesheetLink> {
    let sink = LinkSink {
        links: RefCell::new(Vec::new()),
        max_collect: limit.saturating_add(1),
    };
    let tokenizer = Tokenizer::new(sink, TokenizerOpts::default());
    let buffer = BufferQueue::default();
    buffer.push_back(StrTendril::from_slice(html));
    let _ = tokenizer.feed(&buffer);
    tokenizer.end();
    tokenizer.sink.links.into_inner()
}

struct LinkSink {
    links: RefCell<Vec<StylesheetLink>>,
    max_collect: usize,
}

impl TokenSink for LinkSink {
    type Handle = ();

    fn process_token(&self, token: Token, _line_number: u64) -> TokenSinkResult<Self::Handle> {
        let Token::TagToken(Tag {
            kind: TagKind::StartTag,
            name,
            attrs,
            ..
        }) = token
        else {
            return TokenSinkResult::Continue;
        };

        // Switch tokenizer into rawtext/rcdata/script states so fake `<link>` markup inside
        // these elements is never treated as a real `<link>` tag.
        if name == local_name!("script") {
            return TokenSinkResult::RawData(RawKind::ScriptData);
        }
        if name == local_name!("style")
            || name == local_name!("xmp")
            || name == local_name!("iframe")
            || name == local_name!("noembed")
            || name == local_name!("noframes")
        {
            return TokenSinkResult::RawData(RawKind::Rawtext);
        }
        if name == local_name!("textarea") || name == local_name!("title") {
            return TokenSinkResult::RawData(RawKind::Rcdata);
        }

        if name != local_name!("link") {
            return TokenSinkResult::Continue;
        }

        let mut is_stylesheet = false;
        let mut href: Option<String> = None;

        for attr in attrs {
            if attr.name.local == local_name!("rel") && &*attr.value == "stylesheet" {
                is_stylesheet = true;
            } else if attr.name.local == local_name!("href") && href.is_none() {
                // HTML5 keeps the first occurrence of duplicate attributes.
                href = Some(attr.value.to_string());
            }
        }

        if is_stylesheet {
            let mut links = self.links.borrow_mut();
            if links.len() < self.max_collect {
                links.push(StylesheetLink { href });
            }
        }

        TokenSinkResult::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_links_in_document_order() {
        let html = r#"
            <html><head>
                <link rel="stylesheet" href="css/z.css">
                <link itemprop="target" href="https://example.test/watch">
                <link rel="stylesheet" type="text/css" href="css/a.css">
                <link rel="STYLESHEET" href="css/upper.css">
                <link rel="alternate stylesheet" href="css/alt.css">
            </head><body></body></html>
        "#;
        let links = extract_stylesheet_links(html, 32);
        assert_eq!(
            links,
            vec![
                StylesheetLink {
                    href: Some("css/z.css".to_owned())
                },
                StylesheetLink {
                    href: Some("css/a.css".to_owned())
                },
            ]
        );
    }

    #[test]
    fn ignores_links_inside_comments_and_raw_elements() {
        let html = r#"
            <!-- <link rel="stylesheet" href="comment.css"> -->
            <style><link rel="stylesheet" href="style.css"></style>
            <script>const x = '<link rel="stylesheet" href="script.css">';</script>
            <textarea><link rel="stylesheet" href="textarea.css"></textarea>
            <title><link rel="stylesheet" href="title.css"></title>
            <link rel="stylesheet" href="real.css">
        "#;
        let links = extract_stylesheet_links(html, 32);
        assert_eq!(
            links,
            vec![StylesheetLink {
                href: Some("real.css".to_owned())
            }]
        );
    }
}
