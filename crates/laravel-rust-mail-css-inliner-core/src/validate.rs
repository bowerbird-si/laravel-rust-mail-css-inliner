//! HTML/CSS pre-validation, tree-aligned `<link>` extraction, CSS property-name sanitization,
//! streaming output bounding, and post-inlining HTML attribute verification.

use std::borrow::Cow;
use std::cell::{Ref, RefCell};
use std::collections::BTreeSet;
use std::io::{self, Write};

use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, ParseError, ParseErrorKind, Parser, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, StyleSheetParser,
};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, QualName, expanded_name, local_name, ns};

use crate::error::Error;
use crate::inliner::InlinerOptions;

/// Maximum nesting depth of nested CSS `@`-rule blocks (`@media`, `@supports`, `@layer`, etc.).
const MAX_CSS_AT_RULE_DEPTH: usize = 32;

/// A `<link rel="stylesheet">` tag discovered in the HTML tree in exact document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StylesheetLink {
    /// Value of the `href` attribute, or `None` if absent.
    pub(crate) href: Option<String>,
}

/// Summary extracted from the input HTML document using the same `html5ever::parse_document`
/// parser that `css-inline` uses.
#[derive(Debug)]
pub(crate) struct HtmlInspection {
    /// Total element count in the parsed DOM.
    pub(crate) element_count: usize,
    /// Active HTML `<link rel="stylesheet">` tags in document order.
    pub(crate) stylesheet_links: Vec<StylesheetLink>,
    /// All HTML and SVG `<style>` block contents in document order (validated unconditionally).
    pub(crate) style_blocks: Vec<String>,
    /// All existing `style="..."` attribute values on elements (validated unconditionally).
    pub(crate) inline_styles: Vec<String>,
    /// Per-element `(tag_name, attribute_names)` for post-inlining attribute-injection verification,
    /// including retained `<style>` and `<link>` elements.
    pub(crate) element_signatures: Vec<(String, BTreeSet<String>)>,
}

/// Linear `O(n)` byte-level pre-scan before handing input to `html5ever`.
///
/// Prevents quadratic duplicate-attribute scanning inside `html5ever`'s tokenizer and caps total
/// start tags before any parser allocation happens.
pub(crate) fn prescan_html_syntax(
    html: &str,
    max_elements: usize,
    max_attributes_per_tag: usize,
) -> Result<(), Error> {
    let bytes = html.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut element_count = 0usize;

    while i < len {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // HTML5 comment: closes on `<!-->`, `<!--->`, `-->`, or `--!>`.
        if bytes[i..].starts_with(b"<!--") {
            let body = &bytes[i + 4..];
            if body.starts_with(b">") {
                i += 5;
            } else if body.starts_with(b"->") {
                i += 6;
            } else if let Some(end_offset) = find_html5_comment_end(body) {
                i = i + 4 + end_offset;
            } else {
                break;
            }
            continue;
        }
        // Closing tag or declaration/PI (`</`, `<!`, `<?`)
        if i + 1 >= len || !bytes[i + 1].is_ascii_alphabetic() {
            i += 1;
            continue;
        }

        // Start tag: read tag name.
        let name_start = i + 1;
        let mut j = name_start;
        while j < len && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'-' | b':' | b'_')) {
            j += 1;
        }
        let tag_name = &bytes[name_start..j];

        element_count = element_count.saturating_add(1);
        if element_count > max_elements {
            return Err(Error::TooManyHtmlElements {
                count: element_count,
                limit: max_elements,
            });
        }

        // Scan attributes until unquoted `>`.
        let mut attr_count = 0usize;
        while j < len {
            while j < len && (bytes[j].is_ascii_whitespace() || bytes[j] == b'/') {
                j += 1;
            }
            if j >= len {
                break;
            }
            if bytes[j] == b'>' {
                j += 1;
                break;
            }
            attr_count = attr_count.saturating_add(1);
            if attr_count > max_attributes_per_tag {
                return Err(Error::TooManyTagAttributes {
                    count: attr_count,
                    limit: max_attributes_per_tag,
                });
            }
            while j < len && !bytes[j].is_ascii_whitespace() && !matches!(bytes[j], b'=' | b'>' | b'/') {
                j += 1;
            }
            while j < len && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < len && bytes[j] == b'=' {
                j += 1;
                while j < len && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < len && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    j += 1;
                    while j < len && bytes[j] != quote {
                        j += 1;
                    }
                    if j < len {
                        j += 1;
                    }
                } else {
                    while j < len && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>' {
                        j += 1;
                    }
                }
            }
        }

        // Skip rawtext/script/rcdata body until matching closing tag.
        if is_rawtext_tag(tag_name) {
            if let Some(close_end) = find_closing_tag(bytes, j, tag_name) {
                i = close_end;
            } else {
                break;
            }
        } else {
            i = j;
        }
    }

    Ok(())
}

/// Finds the byte offset right after the earliest HTML5 comment closing sequence (`-->` or `--!>`).
fn find_html5_comment_end(body: &[u8]) -> Option<usize> {
    let mut k = 0;
    while k + 2 < body.len() {
        if body[k] == b'-' && body[k + 1] == b'-' {
            if body[k + 2] == b'>' {
                return Some(k + 3);
            }
            if k + 3 < body.len() && body[k + 2] == b'!' && body[k + 3] == b'>' {
                return Some(k + 4);
            }
        }
        k += 1;
    }
    None
}

fn is_rawtext_tag(tag: &[u8]) -> bool {
    tag.eq_ignore_ascii_case(b"script")
        || tag.eq_ignore_ascii_case(b"style")
        || tag.eq_ignore_ascii_case(b"textarea")
        || tag.eq_ignore_ascii_case(b"title")
        || tag.eq_ignore_ascii_case(b"xmp")
        || tag.eq_ignore_ascii_case(b"iframe")
        || tag.eq_ignore_ascii_case(b"noembed")
        || tag.eq_ignore_ascii_case(b"noframes")
        || tag.eq_ignore_ascii_case(b"plaintext")
}

fn find_closing_tag(bytes: &[u8], start: usize, tag_name: &[u8]) -> Option<usize> {
    if tag_name.eq_ignore_ascii_case(b"plaintext") {
        return None;
    }
    let mut i = start;
    while i + 2 + tag_name.len() <= bytes.len() {
        if bytes[i] == b'<' && bytes[i + 1] == b'/' {
            let candidate = &bytes[i + 2..i + 2 + tag_name.len()];
            if candidate.eq_ignore_ascii_case(tag_name) {
                let after = i + 2 + tag_name.len();
                if after < bytes.len()
                    && (bytes[after].is_ascii_whitespace() || bytes[after] == b'>' || bytes[after] == b'/')
                {
                    let mut end = after;
                    while end < bytes.len() && bytes[end] != b'>' {
                        end += 1;
                    }
                    return Some(if end < bytes.len() { end + 1 } else { end });
                }
            }
        }
        i += 1;
    }
    None
}

// ---------------------------------------------------------------------------
// Minimal html5ever TreeSink matching css-inline's exact document parse
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct ArenaNode {
    /// Stored on every node so `TreeSink::elem_name` never panics or calls `expect`.
    name: QualName,
    parent: Option<usize>,
    children: Vec<usize>,
    kind: NodeKind,
}

#[derive(Debug)]
enum NodeKind {
    Document,
    Element {
        attrs: Vec<(String, String)>,
        ignored_by_css_inline: bool,
    },
    Text(String),
    Other,
}

struct ArenaSink {
    nodes: RefCell<Vec<ArenaNode>>,
    quirks: RefCell<QuirksMode>,
}

impl ArenaSink {
    fn dummy_name() -> QualName {
        QualName::new(None, ns!(), local_name!(""))
    }

    fn new() -> Self {
        Self {
            nodes: RefCell::new(vec![ArenaNode {
                name: Self::dummy_name(),
                parent: None,
                children: Vec::new(),
                kind: NodeKind::Document,
            }]),
            quirks: RefCell::new(QuirksMode::NoQuirks),
        }
    }

    fn push_node(&self, name: QualName, kind: NodeKind) -> usize {
        let mut nodes = self.nodes.borrow_mut();
        let id = nodes.len();
        nodes.push(ArenaNode {
            name,
            parent: None,
            children: Vec::new(),
            kind,
        });
        id
    }

    fn detach_locked(nodes: &mut [ArenaNode], child: usize) {
        if let Some(old_parent) = nodes[child].parent.take() {
            nodes[old_parent].children.retain(|&id| id != child);
        }
    }

    fn append_child(&self, parent: usize, child: NodeOrText<usize>) {
        let mut nodes = self.nodes.borrow_mut();
        match child {
            NodeOrText::AppendNode(id) => {
                if id == parent {
                    return;
                }
                Self::detach_locked(&mut nodes, id);
                nodes[id].parent = Some(parent);
                nodes[parent].children.push(id);
            }
            NodeOrText::AppendText(text) => {
                if let Some(&last_id) = nodes[parent].children.last()
                    && let NodeKind::Text(existing) = &mut nodes[last_id].kind
                {
                    existing.push_str(&text);
                    return;
                }
                let id = nodes.len();
                nodes.push(ArenaNode {
                    name: Self::dummy_name(),
                    parent: Some(parent),
                    children: Vec::new(),
                    kind: NodeKind::Text(text.to_string()),
                });
                nodes[parent].children.push(id);
            }
        }
    }

    fn insert_before(&self, sibling: usize, child: NodeOrText<usize>) {
        let mut nodes = self.nodes.borrow_mut();
        let Some(parent) = nodes[sibling].parent else {
            return;
        };
        let Some(pos) = nodes[parent].children.iter().position(|&id| id == sibling) else {
            return;
        };
        match child {
            NodeOrText::AppendNode(id) => {
                if id == parent || id == sibling {
                    return;
                }
                Self::detach_locked(&mut nodes, id);
                let insert_pos = nodes[parent]
                    .children
                    .iter()
                    .position(|&c| c == sibling)
                    .unwrap_or(pos);
                nodes[id].parent = Some(parent);
                nodes[parent].children.insert(insert_pos, id);
            }
            NodeOrText::AppendText(text) => {
                if pos > 0 {
                    let prev_id = nodes[parent].children[pos - 1];
                    if let NodeKind::Text(existing) = &mut nodes[prev_id].kind {
                        existing.push_str(&text);
                        return;
                    }
                }
                let id = nodes.len();
                nodes.push(ArenaNode {
                    name: Self::dummy_name(),
                    parent: Some(parent),
                    children: Vec::new(),
                    kind: NodeKind::Text(text.to_string()),
                });
                nodes[parent].children.insert(pos, id);
            }
        }
    }
}

impl TreeSink for ArenaSink {
    type Handle = usize;
    type Output = Vec<ArenaNode>;
    type ElemName<'a>
        = Ref<'a, QualName>
    where
        Self: 'a;

    fn finish(self) -> Self::Output {
        self.nodes.into_inner()
    }

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> Self::Handle {
        0
    }

    fn elem_name<'a>(&'a self, target: &'a Self::Handle) -> Self::ElemName<'a> {
        Ref::map(self.nodes.borrow(), |nodes| &nodes[*target].name)
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, _flags: ElementFlags) -> Self::Handle {
        let mut ignored = false;
        let mut collected = Vec::with_capacity(attrs.len());
        for attr in attrs {
            let local = attr.name.local.to_string();
            let value = attr.value.to_string();
            if local == "data-css-inline" && value == "ignore" {
                ignored = true;
            }
            collected.push((local, value));
        }
        self.push_node(
            name,
            NodeKind::Element {
                attrs: collected,
                ignored_by_css_inline: ignored,
            },
        )
    }

    fn create_comment(&self, _text: StrTendril) -> Self::Handle {
        self.push_node(Self::dummy_name(), NodeKind::Other)
    }

    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> Self::Handle {
        self.push_node(Self::dummy_name(), NodeKind::Other)
    }

    fn append(&self, parent: &Self::Handle, child: NodeOrText<Self::Handle>) {
        self.append_child(*parent, child);
    }

    fn append_based_on_parent_node(
        &self,
        element: &Self::Handle,
        prev_element: &Self::Handle,
        child: NodeOrText<Self::Handle>,
    ) {
        let has_parent = self.nodes.borrow()[*element].parent.is_some();
        if has_parent {
            self.insert_before(*element, child);
        } else {
            self.append_child(*prev_element, child);
        }
    }

    fn append_doctype_to_document(&self, _name: StrTendril, _public_id: StrTendril, _system_id: StrTendril) {}

    fn get_template_contents(&self, target: &Self::Handle) -> Self::Handle {
        *target
    }

    fn same_node(&self, x: &Self::Handle, y: &Self::Handle) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, mode: QuirksMode) {
        *self.quirks.borrow_mut() = mode;
    }

    fn append_before_sibling(&self, sibling: &Self::Handle, new_node: NodeOrText<Self::Handle>) {
        self.insert_before(*sibling, new_node);
    }

    fn add_attrs_if_missing(&self, target: &Self::Handle, attrs: Vec<Attribute>) {
        let mut nodes = self.nodes.borrow_mut();
        if let NodeKind::Element {
            attrs: existing,
            ignored_by_css_inline,
        } = &mut nodes[*target].kind
        {
            for attr in attrs {
                let local = attr.name.local.to_string();
                if !existing.iter().any(|(k, _)| k == &local) {
                    let value = attr.value.to_string();
                    if local == "data-css-inline" && value == "ignore" {
                        *ignored_by_css_inline = true;
                    }
                    existing.push((local, value));
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &Self::Handle) {
        let mut nodes = self.nodes.borrow_mut();
        Self::detach_locked(&mut nodes, *target);
    }

    fn reparent_children(&self, node: &Self::Handle, new_parent: &Self::Handle) {
        let mut nodes = self.nodes.borrow_mut();
        let children = std::mem::take(&mut nodes[*node].children);
        for child in children {
            nodes[child].parent = Some(*new_parent);
            nodes[*new_parent].children.push(child);
        }
    }
}

fn parse_arena(html: &str) -> Vec<ArenaNode> {
    html5ever::parse_document(ArenaSink::new(), html5ever::ParseOpts::default())
        .one(StrTendril::from_slice(html))
}

/// Inspects input HTML using `html5ever::parse_document` with an iterative DFS (zero recursion)
/// to enforce nesting depth, element counts, and attribute counts, and to collect active `<link>`,
/// `<style>`, and inline `style` values in exact document order.
pub(crate) fn inspect_html(html: &str, options: &InlinerOptions) -> Result<HtmlInspection, Error> {
    prescan_html_syntax(html, options.max_elements, options.max_attributes_per_tag)?;
    let nodes = parse_arena(html);

    let mut stylesheet_links = Vec::new();
    let mut style_blocks = Vec::new();
    let mut inline_styles = Vec::new();
    let mut element_signatures = Vec::new();
    let mut element_count = 0usize;

    // Iterative pre-order traversal: `(node_id, depth)`.
    // `css-inline` checks `data-css-inline="ignore"` element-locally (not inherited), and we
    // validate every `<style>` block and inline `style="..."` attribute unconditionally.
    let mut stack: Vec<(usize, usize)> = vec![(0, 0)];
    while let Some((node_id, depth)) = stack.pop() {
        let node = &nodes[node_id];

        if let NodeKind::Element {
            attrs,
            ignored_by_css_inline,
        } = &node.kind
        {
            if depth > options.max_nesting_depth {
                return Err(Error::HtmlNestingTooDeep {
                    depth,
                    limit: options.max_nesting_depth,
                });
            }
            element_count = element_count.saturating_add(1);
            if element_count > options.max_elements {
                return Err(Error::TooManyHtmlElements {
                    count: element_count,
                    limit: options.max_elements,
                });
            }
            if attrs.len() > options.max_attributes_per_tag {
                return Err(Error::TooManyTagAttributes {
                    count: attrs.len(),
                    limit: options.max_attributes_per_tag,
                });
            }

            let expanded = node.name.expanded();
            let is_style_el =
                expanded == expanded_name!(html "style") || expanded == expanded_name!(svg "style");
            let is_html_link = expanded == expanded_name!(html "link");

            if is_html_link {
                let mut rel_stylesheet = false;
                let mut href: Option<String> = None;
                for (k, v) in attrs {
                    if k == "rel" && v == "stylesheet" {
                        rel_stylesheet = true;
                    } else if k == "href" && href.is_none() {
                        href = Some(v.clone());
                    }
                }
                if rel_stylesheet && !*ignored_by_css_inline {
                    stylesheet_links.push(StylesheetLink { href });
                }
            }

            if is_style_el {
                let mut css_text = String::new();
                for &child_id in &node.children {
                    if let NodeKind::Text(text) = &nodes[child_id].kind {
                        css_text.push_str(text);
                    }
                }
                if !css_text.is_empty() {
                    style_blocks.push(css_text);
                }
            }

            for (k, v) in attrs {
                if k == "style" && !v.trim().is_empty() {
                    inline_styles.push(v.clone());
                }
            }

            let mut attr_names = BTreeSet::new();
            for (k, _) in attrs {
                attr_names.insert(k.clone());
            }
            element_signatures.push((node.name.local.to_string(), attr_names));
        }

        // Push children in reverse order so pop() visits them in exact document order.
        for &child_id in node.children.iter().rev() {
            stack.push((child_id, depth.saturating_add(1)));
        }
    }

    Ok(HtmlInspection {
        element_count,
        stylesheet_links,
        style_blocks,
        inline_styles,
        element_signatures,
    })
}

/// Post-inlining verification: reparses the serialized HTML and verifies that EVERY retained
/// element (including retained `<style>` and `<link>` elements) corresponds to an input element
/// in document order and gained no HTML attribute other than `style`.
pub(crate) fn verify_inlined_output(
    output_html: &str,
    input_signatures: &[(String, BTreeSet<String>)],
) -> Result<(), Error> {
    let nodes = parse_arena(output_html);
    let mut output_signatures = Vec::with_capacity(input_signatures.len());

    let mut stack: Vec<usize> = vec![0];
    while let Some(node_id) = stack.pop() {
        let node = &nodes[node_id];
        if let NodeKind::Element { attrs, .. } = &node.kind {
            let mut attr_names = BTreeSet::new();
            for (k, _) in attrs {
                attr_names.insert(k.clone());
            }
            output_signatures.push((node.name.local.to_string(), attr_names));
        }
        for &child_id in node.children.iter().rev() {
            stack.push(child_id);
        }
    }

    // Match each output element to the next corresponding input element (allowing stripped
    // `<style>` and `<link>` elements to be skipped in `input_signatures`).
    let mut in_idx = 0usize;
    for (out_tag, out_attrs) in &output_signatures {
        while in_idx < input_signatures.len()
            && input_signatures[in_idx].0 != *out_tag
            && matches!(input_signatures[in_idx].0.as_str(), "style" | "link")
        {
            in_idx += 1;
        }
        let Some((in_tag, in_attrs)) = input_signatures.get(in_idx) else {
            return Err(Error::Inline {
                message: "CSS inlining altered HTML element structure unexpectedly".to_owned(),
            });
        };
        if out_tag != in_tag {
            return Err(Error::Inline {
                message: "CSS inlining altered HTML element tag unexpectedly".to_owned(),
            });
        }
        for attr in out_attrs {
            if attr != "style" && !in_attrs.contains(attr) {
                return Err(Error::Inline {
                    message: "CSS inlining introduced an unexpected HTML attribute".to_owned(),
                });
            }
        }
        in_idx += 1;
    }

    // Any remaining unconsumed input elements may only be stripped `<style>` or `<link>` elements.
    for (leftover_tag, _) in &input_signatures[in_idx..] {
        if !matches!(leftover_tag.as_str(), "style" | "link") {
            return Err(Error::Inline {
                message: "CSS inlining altered HTML element structure unexpectedly".to_owned(),
            });
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// CSS property-name validation and rule/declaration budgets (via cssparser)
// ---------------------------------------------------------------------------

/// Shared counters across all CSS sources for one `inline` invocation.
#[derive(Debug)]
pub(crate) struct CssBudget {
    pub(crate) rules: usize,
    pub(crate) max_rules: usize,
    pub(crate) declarations: usize,
    pub(crate) max_declarations: usize,
}

impl CssBudget {
    pub(crate) fn new(max_rules: usize, max_declarations: usize) -> Self {
        Self {
            rules: 0,
            max_rules,
            declarations: 0,
            max_declarations,
        }
    }

    fn charge_rules(&mut self, count: usize) -> Result<(), Error> {
        self.rules = self.rules.saturating_add(count);
        if self.rules > self.max_rules {
            return Err(Error::TooManyCssRules {
                count: self.rules,
                limit: self.max_rules,
            });
        }
        Ok(())
    }

    fn charge_declaration(&mut self) -> Result<(), Error> {
        self.declarations = self.declarations.saturating_add(1);
        if self.declarations > self.max_declarations {
            return Err(Error::TooManyCssDeclarations {
                count: self.declarations,
                limit: self.max_declarations,
            });
        }
        Ok(())
    }
}

/// Checks whether a decoded CSS property name is safe to write inside a double-quoted HTML
/// `style="..."` attribute.
///
/// Rejects empty names and any character that could break HTML attribute framing or CSS
/// declaration syntax (`"`, `'`, `<`, `>`, `&`, `=`, `;`, `:`, `\`, `/`, whitespace, or control
/// characters).
pub(crate) fn is_safe_css_property_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|ch| {
            !ch.is_control()
                && !ch.is_whitespace()
                && !matches!(
                    ch,
                    '"' | '\'' | '<' | '>' | '&' | '=' | ';' | ':' | '\\' | '/' | '`'
                )
        })
}

/// Validates a full CSS stylesheet (rules, nested `@`-rules, and all declarations) against
/// `budget` and safe CSS property-name rules.
pub(crate) fn validate_css_stylesheet(css: &str, budget: &mut CssBudget) -> Result<(), Error> {
    if css.is_empty() {
        return Ok(());
    }
    let mut parser = Parser::new(css);
    validate_stylesheet_inner(&mut parser, budget, 0)
}

fn validate_stylesheet_inner(
    parser: &mut Parser<'_>,
    budget: &mut CssBudget,
    depth: usize,
) -> Result<(), Error> {
    if depth > MAX_CSS_AT_RULE_DEPTH {
        return Err(Error::Inline {
            message: "CSS at-rule nesting depth exceeded limit".to_owned(),
        });
    }
    let mut rule_parser = ValidationRuleParser {
        budget,
        depth,
        fatal: None,
    };
    let iter = StyleSheetParser::new(parser, &mut rule_parser);
    for item in iter {
        if let Err((err, _, _)) = item
            && matches!(err.kind, ParseErrorKind::Custom(FatalCss))
        {
            break;
        }
    }
    if let Some(err) = rule_parser.fatal {
        return Err(err);
    }
    Ok(())
}

/// Validates declarations inside an existing inline `style="..."` attribute against `budget` and
/// safe CSS property-name rules.
pub(crate) fn validate_inline_style(style: &str, budget: &mut CssBudget) -> Result<(), Error> {
    if style.trim().is_empty() {
        return Ok(());
    }
    let mut parser = Parser::new(style);
    validate_declarations_in_parser(&mut parser, budget)
}

fn validate_declarations_in_parser(parser: &mut Parser<'_>, budget: &mut CssBudget) -> Result<(), Error> {
    let mut decl_parser = ValidationDeclParser { budget, fatal: None };
    let iter = RuleBodyParser::new(parser, &mut decl_parser);
    for item in iter {
        if let Err((err, _, _)) = item
            && matches!(err.kind, ParseErrorKind::Custom(FatalCss))
        {
            break;
        }
    }
    if let Some(err) = decl_parser.fatal {
        return Err(err);
    }
    Ok(())
}

#[derive(Debug)]
struct FatalCss;

fn fatal_parse_error(_input: &Parser<'_>) -> ParseError<FatalCss> {
    ParseError {
        kind: ParseErrorKind::Custom(FatalCss),
    }
}

struct ValidationRuleParser<'a> {
    budget: &'a mut CssBudget,
    depth: usize,
    fatal: Option<Error>,
}

impl<'i> QualifiedRuleParser<'i> for ValidationRuleParser<'_> {
    type Prelude = usize;
    type QualifiedRule = ();
    type Error = FatalCss;

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<Self::Prelude, ParseError<Self::Error>> {
        let start = input.position();
        while input.next_including_whitespace_and_comments().is_ok() {}
        let prelude = input.slice_from(start);
        // Count comma-separated selector items as individual rules for selector-matching budget.
        let selector_count = prelude.split(',').filter(|s| !s.trim().is_empty()).count().max(1);
        Ok(selector_count)
    }

    fn parse_block(
        &mut self,
        selector_count: Self::Prelude,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::QualifiedRule, ParseError<Self::Error>> {
        if let Err(err) = self.budget.charge_rules(selector_count) {
            self.fatal = Some(err);
            return Err(fatal_parse_error(input));
        }
        if let Err(err) = validate_declarations_in_parser(input, self.budget) {
            self.fatal = Some(err);
            return Err(fatal_parse_error(input));
        }
        Ok(())
    }
}

impl<'i> AtRuleParser<'i> for ValidationRuleParser<'_> {
    type Prelude = ();
    type AtRule = ();
    type Error = FatalCss;

    fn parse_prelude(
        &mut self,
        _name: CowRcStr<'i>,
        input: &mut Parser<'i>,
    ) -> Result<Self::Prelude, ParseError<Self::Error>> {
        while input.next_including_whitespace_and_comments().is_ok() {}
        Ok(())
    }

    fn rule_without_block(
        &mut self,
        _prelude: Self::Prelude,
        _start: &ParserState,
    ) -> Result<Self::AtRule, ()> {
        Ok(())
    }

    fn parse_block(
        &mut self,
        _prelude: Self::Prelude,
        _start: &ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::AtRule, ParseError<Self::Error>> {
        if let Err(err) = validate_stylesheet_inner(input, self.budget, self.depth + 1) {
            self.fatal = Some(err);
            return Err(fatal_parse_error(input));
        }
        Ok(())
    }
}

struct ValidationDeclParser<'a> {
    budget: &'a mut CssBudget,
    fatal: Option<Error>,
}

impl<'i> DeclarationParser<'i> for ValidationDeclParser<'_> {
    type Declaration = ();
    type Error = FatalCss;

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _declaration_start: &ParserState,
    ) -> Result<Self::Declaration, ParseError<Self::Error>> {
        if !is_safe_css_property_name(&name) {
            self.fatal = Some(Error::UnsafeCssPropertyName);
            return Err(fatal_parse_error(input));
        }
        if let Err(err) = self.budget.charge_declaration() {
            self.fatal = Some(err);
            return Err(fatal_parse_error(input));
        }
        while input.next_including_whitespace_and_comments().is_ok() {}
        Ok(())
    }
}

impl<'i> AtRuleParser<'i> for ValidationDeclParser<'_> {
    type Prelude = ();
    type AtRule = ();
    type Error = FatalCss;
}

impl<'i> QualifiedRuleParser<'i> for ValidationDeclParser<'_> {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = FatalCss;
}

impl<'i> RuleBodyItemParser<'i, (), FatalCss> for ValidationDeclParser<'_> {
    fn parse_declarations(&self) -> bool {
        true
    }

    fn parse_qualified(&self) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// Streaming output size limiter passed to `css_inline::CSSInliner::inline_to`
// ---------------------------------------------------------------------------

/// `std::io::Write` sink that aborts immediately when written bytes exceed `limit`.
pub(crate) struct BoundedWriter {
    buf: Vec<u8>,
    limit: usize,
    exceeded: bool,
}

impl BoundedWriter {
    pub(crate) fn new(initial_hint: usize, limit: usize) -> Self {
        Self {
            buf: Vec::with_capacity(initial_hint.min(limit)),
            limit,
            exceeded: false,
        }
    }

    pub(crate) fn exceeded(&self) -> bool {
        self.exceeded
    }

    pub(crate) fn into_string(self) -> String {
        String::from_utf8(self.buf).unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned())
    }
}

impl Write for BoundedWriter {
    fn write(&mut self, chunk: &[u8]) -> io::Result<usize> {
        if self.buf.len().saturating_add(chunk.len()) > self.limit {
            self.exceeded = true;
            return Err(io::Error::other("inlined HTML output exceeded limit"));
        }
        self.buf.extend_from_slice(chunk);
        Ok(chunk.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_links_in_document_order_and_respects_ignore() {
        let html = r#"
            <html><head>
                <!-- <link rel="stylesheet" href="comment.css"> -->
                <link rel="stylesheet" href="css/z.css">
                <link itemprop="target" href="https://example.test/watch">
                <link rel="stylesheet" data-css-inline="ignore" href="css/ignored.css">
                <link rel="stylesheet" type="text/css" href="css/a.css">
                <link rel="STYLESHEET" href="css/upper.css">
                <link rel="alternate stylesheet" href="css/alt.css">
            </head><body>
                <style><link rel="stylesheet" href="in-style.css"></style>
                <textarea><link rel="stylesheet" href="in-textarea.css"></textarea>
            </body></html>
        "#;
        let inspected = inspect_html(html, &InlinerOptions::default()).expect("inspect");
        assert_eq!(
            inspected.stylesheet_links,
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
    fn rejects_escaped_quote_in_css_property_name() {
        let mut budget = CssBudget::new(100, 100);
        let err = validate_css_stylesheet(
            r#"p { \22\20 onclick\3d alert\28 1\29\20 x\22 : 1; }"#,
            &mut budget,
        )
        .expect_err("escaped quote property name must be rejected");
        assert!(matches!(err, Error::UnsafeCssPropertyName));
    }

    #[test]
    fn rejects_escaped_quote_in_inline_style_property_name() {
        let mut budget = CssBudget::new(100, 100);
        let err = validate_inline_style(r#"\22\20 onclick\3d alert\28 1\29\20 x\22 : 1"#, &mut budget)
            .expect_err("escaped quote in inline style must be rejected");
        assert!(matches!(err, Error::UnsafeCssPropertyName));
    }

    #[test]
    fn prescan_rejects_excessive_attributes_in_linear_time() {
        let mut html = String::from("<div");
        for i in 0..200 {
            html.push_str(&format!(" a{i}=\"1\""));
        }
        html.push_str("></div>");
        let err = prescan_html_syntax(&html, 1000, 128).expect_err("must reject");
        assert!(matches!(
            err,
            Error::TooManyTagAttributes {
                count: 129,
                limit: 128
            }
        ));
    }
}
