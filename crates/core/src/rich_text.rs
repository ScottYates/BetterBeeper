//! Message text as styled runs.
//!
//! A message body is plain text with a little Markdown, or HTML from a
//! bridge. Either way it becomes the same small model here: paragraphs,
//! quotes, code blocks and lists, made of runs of text that are bold,
//! italic, struck through, underlined, code, or a link. The thread draws
//! that model. Nothing a message contains is ever executed or re-emitted as
//! markup, so a chat cannot inject anything: an element this module does not
//! know is unwrapped to its text, an attribute it does not know is never
//! read, and a link is kept only when it is http, https or mailto.
//!
//! The HTML reader is deliberately small and tolerant. It reads the subset
//! bridges send and makes the best of anything else; it is not a browser's
//! parser and does not need to be, because its output is never HTML.

use crate::entities::{clip_text, decode_entities};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub code: bool,
    /// Where the run goes when clicked: http, https or mailto only.
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// Runs of text. A newline in a run is a line break the sender typed.
    /// With no runs it is a blank line between two blocks.
    Paragraph(Vec<Span>),
    Quote(Vec<Block>),
    /// Preformatted text, shown as it is.
    Code(String),
    List {
        ordered: bool,
        items: Vec<Vec<Block>>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RichText {
    pub blocks: Vec<Block>,
}

/// The styles in force at a point in the text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
    underline: bool,
    code: bool,
    link: Option<String>,
}

impl Style {
    fn span(&self, text: &str) -> Span {
        Span {
            text: text.to_owned(),
            bold: self.bold,
            italic: self.italic,
            strike: self.strike,
            underline: self.underline,
            code: self.code,
            link: self.link.clone(),
        }
    }
}

fn same_style(a: &Span, b: &Span) -> bool {
    (a.bold, a.italic, a.strike, a.underline, a.code, &a.link)
        == (b.bold, b.italic, b.strike, b.underline, b.code, &b.link)
}

/// Collects runs into paragraphs and paragraphs into blocks.
#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    spans: Vec<Span>,
    /// How many blocks there were right after a `<p>` wrote its text.
    /// A `<p>` that starts there stands apart from it by a blank line.
    after_paragraph: Option<usize>,
}

impl Builder {
    fn push(&mut self, span: Span) {
        if span.text.is_empty() {
            return;
        }
        match self.spans.last_mut() {
            Some(last) if same_style(last, &span) => last.text.push_str(&span.text),
            _ => self.spans.push(span),
        }
    }

    /// Ends the paragraph being collected, if there is anything in it.
    fn flush(&mut self) {
        let spans = std::mem::take(&mut self.spans);
        if spans.iter().any(|span| !span.text.trim().is_empty()) {
            self.blocks.push(Block::Paragraph(spans));
        }
    }

    /// Ends a `<p>`, `<div>` or `<li>` that started when there were `at`
    /// blocks.
    fn end_block(&mut self, tag: &str, at: usize) {
        let apart = tag == "p" && self.after_paragraph == Some(at);
        // Only line breaks in it: the sender left a line blank.
        let only_breaks = self.blocks.len() == at
            && self.spans.iter().any(|span| span.text.contains('\n'))
            && self.spans.iter().all(|span| span.text.trim().is_empty());
        if only_breaks {
            self.spans.clear();
            self.blocks.push(Block::Paragraph(Vec::new()));
            self.after_paragraph = None;
            return;
        }
        self.flush();
        if self.blocks.len() == at {
            return;
        }
        if apart {
            self.blocks.insert(at, Block::Paragraph(Vec::new()));
        }
        self.after_paragraph = (tag == "p").then_some(self.blocks.len());
    }

    fn finish(mut self) -> Vec<Block> {
        self.flush();
        // No blank lines before the first words or after the last.
        let blank = |block: &Block| matches!(block, Block::Paragraph(spans) if spans.is_empty());
        while self.blocks.last().is_some_and(blank) {
            self.blocks.pop();
        }
        let lead = self.blocks.iter().take_while(|b| blank(b)).count();
        self.blocks.drain(..lead);
        self.blocks
    }
}

// ---------------------------------------------------------------------------
// Inline Markdown
// ---------------------------------------------------------------------------

fn safe_url(href: &str) -> Option<String> {
    let href = href.trim();
    let lower = href.get(..8).unwrap_or(href).to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:"))
        .then(|| href.to_owned())
}

fn starts_http(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}

/// The content between a marker at the start of `rest` and the next same
/// marker, when the content is non-empty, on one line, and free of the
/// marker's own character.
fn delimited<'a>(rest: &'a str, marker: &str) -> Option<&'a str> {
    let body = rest.strip_prefix(marker)?;
    let end = body.find(marker)?;
    let content = &body[..end];
    let own = marker.chars().next()?;
    (!content.is_empty() && !content.contains('\n') && !content.contains(own)).then_some(content)
}

/// Emphasis opens at the start, after white space or after `(`.
fn opens_emphasis(before: Option<char>) -> bool {
    before.is_none_or(|c| c.is_whitespace() || c == '(')
}

/// What to add to the output for a piece of Markdown that matched.
type Emit = Box<dyn FnOnce(&mut Builder)>;

/// Turns the app's small Markdown into runs: `code`, **bold**, *italic*,
/// _italic_, ~~struck~~, [text](https://link) and bare http(s) addresses.
fn inline(text: &str, style: &Style, out: &mut Builder) {
    let mut literal = String::new();
    let mut at = 0;
    let mut before: Option<char> = None;
    while at < text.len() {
        let rest = &text[at..];
        let ch = rest.chars().next().expect("at is inside the text");
        let mut matched: Option<(usize, Emit)> = None;

        if ch == '`' {
            if let Some(code) = delimited(rest, "`") {
                let style = Style {
                    code: true,
                    ..style.clone()
                };
                let code = code.to_owned();
                matched = Some((
                    code.len() + 2,
                    Box::new(move |out| out.push(style.span(&code))),
                ));
            }
        } else if rest.starts_with("**") {
            if let Some(body) = delimited(rest, "**") {
                let style = Style {
                    bold: true,
                    ..style.clone()
                };
                let body = body.to_owned();
                matched = Some((
                    body.len() + 4,
                    Box::new(move |out| inline(&body, &style, out)),
                ));
            }
        } else if (ch == '*' || ch == '_') && opens_emphasis(before) {
            let marker = if ch == '*' { "*" } else { "_" };
            if let Some(body) = delimited(rest, marker) {
                let style = Style {
                    italic: true,
                    ..style.clone()
                };
                let body = body.to_owned();
                matched = Some((
                    body.len() + 2,
                    Box::new(move |out| inline(&body, &style, out)),
                ));
            }
        } else if rest.starts_with("~~") {
            if let Some(body) = delimited(rest, "~~") {
                let style = Style {
                    strike: true,
                    ..style.clone()
                };
                let body = body.to_owned();
                matched = Some((
                    body.len() + 4,
                    Box::new(move |out| inline(&body, &style, out)),
                ));
            }
        } else if ch == '[' {
            // [text](https://address)
            let link = rest[1..].find("](").and_then(|close| {
                let label = &rest[1..1 + close];
                let target = &rest[close + 3..];
                let end = target.find(')')?;
                let url = &target[..end];
                let ok = !label.is_empty()
                    && !label.contains(['\n', ']'])
                    && starts_http(url)
                    && !url.contains(char::is_whitespace);
                ok.then(|| (label.to_owned(), url.to_owned(), close + 3 + end + 1))
            });
            if let Some((label, url, used)) = link {
                let style = Style {
                    link: Some(url),
                    ..style.clone()
                };
                matched = Some((used, Box::new(move |out| out.push(style.span(&label)))));
            }
        } else if ch == 'h'
            && starts_http(rest)
            && before.is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
        {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '<')
                .unwrap_or(rest.len());
            let url = rest[..end].to_owned();
            let address = url
                .strip_prefix("https://")
                .or_else(|| url.strip_prefix("http://"));
            if address.is_some_and(|address| !address.is_empty()) {
                let style = Style {
                    link: Some(url.clone()),
                    ..style.clone()
                };
                matched = Some((end, Box::new(move |out| out.push(style.span(&url)))));
            }
        }

        match matched {
            Some((used, emit)) => {
                out.push(style.span(&literal));
                literal.clear();
                emit(out);
                before = text[at..at + used].chars().next_back();
                at += used;
            }
            None => {
                literal.push(ch);
                before = Some(ch);
                at += ch.len_utf8();
            }
        }
    }
    out.push(style.span(&literal));
}

/// A message that is plain text: Markdown, with fenced code blocks.
pub fn from_plain(text: &str) -> RichText {
    let mut out = Builder::default();
    for (index, segment) in text.split("```").enumerate() {
        if index % 2 == 1 {
            // The first line of a fence names a language; it is not code.
            let body = segment.split_once('\n').map_or(segment, |(_, body)| body);
            out.flush();
            out.blocks
                .push(Block::Code(body.trim_matches('\n').to_owned()));
        } else {
            inline(segment, &Style::default(), &mut out);
            out.flush();
        }
    }
    RichText {
        blocks: out.finish(),
    }
}

// ---------------------------------------------------------------------------
// HTML
// ---------------------------------------------------------------------------

#[derive(Debug)]
enum Node {
    Text(String),
    Element {
        tag: String,
        href: Option<String>,
        children: Vec<Node>,
    },
}

/// How deep elements may nest. Anything deeper is unwrapped, which keeps a
/// hostile message from being deep enough to exhaust the stack.
const MAX_DEPTH: usize = 128;

const VOID: [&str; 12] = [
    "br", "img", "hr", "input", "meta", "link", "area", "base", "col", "embed", "source", "wbr",
];
const BLOCK_LEVEL: [&str; 13] = [
    "p",
    "ul",
    "ol",
    "li",
    "blockquote",
    "pre",
    "div",
    "section",
    "article",
    "hr",
    "table",
    "tr",
    "td",
];

fn is_block_level(tag: &str) -> bool {
    BLOCK_LEVEL.contains(&tag) || tag == "th"
}

/// Character references as a browser resolves them in text: the handful this
/// app resolves everywhere, and the common typographic ones bridges send.
fn decode_html_text(text: &str) -> String {
    const MORE: [(&str, &str); 14] = [
        ("&nbsp;", "\u{a0}"),
        ("&hellip;", "\u{2026}"),
        ("&mdash;", "\u{2014}"),
        ("&ndash;", "\u{2013}"),
        ("&lsquo;", "\u{2018}"),
        ("&rsquo;", "\u{2019}"),
        ("&ldquo;", "\u{201c}"),
        ("&rdquo;", "\u{201d}"),
        ("&copy;", "\u{a9}"),
        ("&reg;", "\u{ae}"),
        ("&trade;", "\u{2122}"),
        ("&euro;", "\u{20ac}"),
        ("&bull;", "\u{2022}"),
        ("&middot;", "\u{b7}"),
    ];
    if !text.contains('&') {
        return text.to_owned();
    }
    // The typographic names are resolved first, with their ampersand hidden
    // from the second pass, so "&amp;nbsp;" stays the text "&nbsp;".
    let mut staged = text.replace('\u{0}', "");
    for (name, _) in MORE {
        staged = staged.replace(name, &format!("\u{0}{}", &name[1..]));
    }
    let mut out = decode_entities(&staged);
    for (name, value) in MORE {
        out = out.replace(&format!("\u{0}{}", &name[1..]), value);
    }
    out.replace('\u{0}', "")
}

/// Reads the name of a tag: letters, then letters or digits.
fn tag_name(text: &str) -> Option<&str> {
    let first = text.chars().next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == ':'))
        .unwrap_or(text.len());
    Some(&text[..end])
}

/// The value of the `href` attribute among a start tag's attributes.
fn href_of(attributes: &str) -> Option<String> {
    let mut rest = attributes;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return None;
        }
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '=' || c == '/')
            .unwrap_or(rest.len());
        let name = &rest[..name_end];
        rest = rest[name_end..].trim_start();
        let mut value = None;
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let (taken, used) = match after.chars().next() {
                Some(quote @ ('"' | '\'')) => match after[1..].find(quote) {
                    Some(end) => (&after[1..1 + end], end + 2),
                    None => (&after[1..], after.len()),
                },
                _ => {
                    let end = after.find(char::is_whitespace).unwrap_or(after.len());
                    (&after[..end], end)
                }
            };
            value = Some(taken);
            rest = &after[used..];
        }
        if name.eq_ignore_ascii_case("href") {
            return value.map(decode_html_text);
        }
        if name.is_empty() && value.is_none() {
            // Something that is not an attribute. Step over one character.
            let mut chars = rest.chars();
            chars.next();
            rest = chars.as_str();
        }
    }
}

/// The end of a tag that starts at `<`: the index just past its `>`, with a
/// `>` inside a quoted attribute value not counted.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (at, ch) in text.char_indices() {
        match (quote, ch) {
            (Some(open), c) if c == open => quote = None,
            (None, '"' | '\'') => quote = Some(ch),
            (None, '>') => return Some(at + 1),
            _ => {}
        }
    }
    None
}

struct Open {
    tag: String,
    href: Option<String>,
    children: Vec<Node>,
}

/// Reads HTML into a tree of the elements and text it contains.
fn parse_html(source: &str) -> Vec<Node> {
    let mut stack: Vec<Open> = vec![Open {
        tag: String::new(),
        href: None,
        children: Vec::new(),
    }];
    fn close(stack: &mut Vec<Open>) {
        if stack.len() > 1
            && let Some(done) = stack.pop()
        {
            let parent = stack.last_mut().expect("the root is never popped");
            parent.children.push(Node::Element {
                tag: done.tag,
                href: done.href,
                children: done.children,
            });
        }
    }
    fn text(stack: &mut [Open], raw: &str) {
        if !raw.is_empty() {
            let top = stack.last_mut().expect("the root is never popped");
            top.children.push(Node::Text(decode_html_text(raw)));
        }
    }

    let mut rest = source;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            text(&mut stack, rest);
            break;
        };
        text(&mut stack, &rest[..lt]);
        rest = &rest[lt..];

        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |end| &rest[end + 3..]);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            rest = rest.find('>').map_or("", |end| &rest[end + 1..]);
            continue;
        }
        if let Some(name) = rest.strip_prefix("</").and_then(tag_name) {
            let name = name.to_ascii_lowercase();
            // An end tag closes the nearest element of its name. One that
            // matches nothing open is ignored.
            if let Some(depth) = stack
                .iter()
                .rposition(|open| open.tag == name)
                .filter(|d| *d > 0)
            {
                while stack.len() > depth {
                    close(&mut stack);
                }
            }
            rest = rest.find('>').map_or("", |end| &rest[end + 1..]);
            continue;
        }
        let Some(name) = tag_name(&rest[1..]) else {
            // A "<" that starts no tag is text.
            text(&mut stack, "<");
            rest = &rest[1..];
            continue;
        };
        let Some(end) = tag_end(rest) else {
            // A tag that never closes: the rest of the message is that tag,
            // and none of it is shown.
            break;
        };
        let tag = name.to_ascii_lowercase();
        let attributes = &rest[1 + name.len()..end - 1];
        let self_closing = attributes.trim_end().ends_with('/');
        rest = &rest[end..];

        if tag == "script" || tag == "style" {
            // The body is code, not something anyone wrote to be read.
            let closing = format!("</{tag}");
            let lower = rest.to_ascii_lowercase();
            rest = match lower.find(&closing) {
                Some(at) => rest[at..].find('>').map_or("", |gt| &rest[at + gt + 1..]),
                None => "",
            };
            continue;
        }
        // A new paragraph or list item ends the one before it.
        let scope: &[&str] = match tag.as_str() {
            "p" => &["blockquote", "li", "div", "ul", "ol"],
            "li" => &["ul", "ol"],
            _ => &[],
        };
        if !scope.is_empty() {
            let nearest = stack
                .iter()
                .rposition(|open| open.tag == tag || scope.contains(&open.tag.as_str()));
            if let Some(depth) = nearest.filter(|d| stack[*d].tag == tag) {
                while stack.len() > depth {
                    close(&mut stack);
                }
            }
        }
        let href = (tag == "a").then(|| href_of(attributes)).flatten();
        if VOID.contains(&tag.as_str()) || self_closing {
            let top = stack.last_mut().expect("the root is never popped");
            top.children.push(Node::Element {
                tag,
                href,
                children: Vec::new(),
            });
        } else if stack.len() <= MAX_DEPTH {
            stack.push(Open {
                tag,
                href,
                children: Vec::new(),
            });
        }
    }
    while stack.len() > 1 {
        close(&mut stack);
    }
    stack.pop().map(|root| root.children).unwrap_or_default()
}

/// All the text under some nodes, for a code block.
fn text_content(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(text) => out.push_str(text),
            Node::Element { tag, children, .. } => {
                if tag == "br" {
                    out.push('\n');
                }
                text_content(children, out);
            }
        }
    }
}

/// Whether a run of white space is only the source's layout: inside a list
/// but outside its items, or beside an element that starts its own line.
fn is_formatting_whitespace(siblings: &[Node], at: usize, parent: &str) -> bool {
    let Node::Text(text) = &siblings[at] else {
        return false;
    };
    if !text.trim().is_empty() {
        return false;
    }
    if parent == "ul" || parent == "ol" {
        return true;
    }
    let block = |node: &Node| matches!(node, Node::Element { tag, .. } if is_block_level(tag));
    let element = |node: &&Node| matches!(node, Node::Element { .. });
    let before = siblings[..at].iter().rev().find(element);
    let after = siblings[at + 1..].iter().find(element);
    if before.is_some_and(block) || after.is_some_and(block) {
        return true;
    }
    // A line end in the source right beside a line break is how the
    // source was laid out. It is not a second break.
    let line_break = |node: &Node| matches!(node, Node::Element { tag, .. } if tag == "br");
    let beside = at.checked_sub(1).is_some_and(|i| line_break(&siblings[i]))
        || siblings.get(at + 1).is_some_and(line_break);
    text.contains('\n') && beside
}

fn walk(nodes: &[Node], parent: &str, style: &Style, out: &mut Builder) {
    for (at, node) in nodes.iter().enumerate() {
        match node {
            Node::Text(text) => {
                if is_formatting_whitespace(nodes, at, parent) {
                    continue;
                }
                // Markdown is not applied inside a link or code.
                if style.link.is_some() || style.code || parent == "a" || text.trim().is_empty() {
                    out.push(style.span(text));
                } else {
                    inline(text, style, out);
                }
            }
            Node::Element {
                tag,
                href,
                children,
            } => match tag.as_str() {
                "br" => out.push(style.span("\n")),
                "b" | "strong" => walk(
                    children,
                    tag,
                    &Style {
                        bold: true,
                        ..style.clone()
                    },
                    out,
                ),
                "i" | "em" => walk(
                    children,
                    tag,
                    &Style {
                        italic: true,
                        ..style.clone()
                    },
                    out,
                ),
                "s" | "del" => walk(
                    children,
                    tag,
                    &Style {
                        strike: true,
                        ..style.clone()
                    },
                    out,
                ),
                "u" => walk(
                    children,
                    tag,
                    &Style {
                        underline: true,
                        ..style.clone()
                    },
                    out,
                ),
                "code" => walk(
                    children,
                    tag,
                    &Style {
                        code: true,
                        ..style.clone()
                    },
                    out,
                ),
                "a" => {
                    let link = href.as_deref().and_then(safe_url);
                    walk(
                        children,
                        tag,
                        &Style {
                            link,
                            ..style.clone()
                        },
                        out,
                    );
                }
                "p" | "div" | "li" => {
                    out.flush();
                    let at = out.blocks.len();
                    walk(children, tag, style, out);
                    out.end_block(tag, at);
                }
                "blockquote" => {
                    out.flush();
                    let mut inner = Builder::default();
                    walk(children, tag, style, &mut inner);
                    out.blocks.push(Block::Quote(inner.finish()));
                }
                "pre" => {
                    out.flush();
                    let mut code = String::new();
                    text_content(children, &mut code);
                    out.blocks
                        .push(Block::Code(code.trim_matches('\n').to_owned()));
                }
                "ul" | "ol" => {
                    out.flush();
                    let mut items = Vec::new();
                    for (index, child) in children.iter().enumerate() {
                        if is_formatting_whitespace(children, index, tag) {
                            continue;
                        }
                        let mut inner = Builder::default();
                        match child {
                            Node::Element {
                                tag: item,
                                children,
                                ..
                            } if item == "li" => walk(children, "li", style, &mut inner),
                            other => walk(std::slice::from_ref(other), "li", style, &mut inner),
                        }
                        items.push(inner.finish());
                    }
                    out.blocks.push(Block::List {
                        ordered: tag == "ol",
                        items,
                    });
                }
                // Everything else is unwrapped: its text stays, the element
                // and its attributes do not.
                _ => walk(children, parent, style, out),
            },
        }
    }
}

/// A message that is HTML.
pub fn from_html(html: &str) -> RichText {
    let mut out = Builder::default();
    walk(&parse_html(html), "", &Style::default(), &mut out);
    RichText {
        blocks: out.finish(),
    }
}

/// Whether a message body is HTML: it has something that looks like a tag.
pub fn looks_like_html(text: &str) -> bool {
    text.match_indices('<').any(|(at, _)| {
        let after = &text[at + 1..];
        after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '!' || c == '/')
            && after.contains('>')
    })
}

/// A message body as styled runs. `limit` cuts the text to that many UTF-16
/// code units first, for a preview, without cutting a reference in half.
pub fn render(text: &str, limit: Option<usize>) -> RichText {
    let limit = limit.unwrap_or(0);
    if text.is_empty() {
        return RichText::default();
    }
    if looks_like_html(text) {
        // The HTML reader resolves references as it reads, so they are not
        // resolved here first.
        from_html(&clip_text(text, limit))
    } else {
        from_plain(&clip_text(&decode_entities(text), limit))
    }
}

fn plain_of(blocks: &[Block], out: &mut Vec<String>) {
    for block in blocks {
        match block {
            Block::Paragraph(spans) => out.push(spans.iter().map(|s| s.text.as_str()).collect()),
            Block::Code(code) => out.push(code.clone()),
            Block::Quote(inner) => plain_of(inner, out),
            Block::List { items, .. } => {
                for item in items {
                    plain_of(item, out);
                }
            }
        }
    }
}

/// The text alone, a block to a line. This is what copy and search use.
pub fn plain_text(rich: &RichText) -> String {
    let mut lines = Vec::new();
    plain_of(&rich.blocks, &mut lines);
    lines.join("\n")
}

/// A message body as a person reads it, without its styling: a body
/// written as HTML gives its words, a block to a line, and any other
/// body has its character references resolved.
pub fn readable(text: &str) -> String {
    if looks_like_html(text) {
        plain_text(&from_html(text))
    } else {
        decode_entities(text)
    }
}

/// `readable`, on one line: for the chat list, a quote, a notification.
pub fn readable_line(text: &str) -> String {
    // Plain text can have several lines too. Drawn in a place made for
    // one, the others spill over what is above and below.
    readable(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
#[path = "rich_text_tests.rs"]
mod tests;
