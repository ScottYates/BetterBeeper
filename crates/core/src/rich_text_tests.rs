use super::*;

fn t(text: &str) -> Span {
    Span {
        text: text.into(),
        ..Span::default()
    }
}
fn bold(text: &str) -> Span {
    Span {
        bold: true,
        ..t(text)
    }
}
fn italic(text: &str) -> Span {
    Span {
        italic: true,
        ..t(text)
    }
}
fn code(text: &str) -> Span {
    Span {
        code: true,
        ..t(text)
    }
}
fn link(text: &str, to: &str) -> Span {
    Span {
        link: Some(to.into()),
        ..t(text)
    }
}
fn para(spans: &[Span]) -> Block {
    Block::Paragraph(spans.to_vec())
}
fn blocks(text: &str) -> Vec<Block> {
    render(text, None).blocks
}
fn shown(text: &str) -> String {
    plain_text(&render(text, None))
}

// ---- HTML

#[test]
fn a_paragraph_keeps_its_text() {
    assert_eq!(blocks("<p>hello world</p>"), [para(&[t("hello world")])]);
}

#[test]
fn list_items_stay_inside_their_list() {
    let expected = Block::List {
        ordered: false,
        items: vec![vec![para(&[t("one")])], vec![para(&[t("two")])]],
    };
    assert_eq!(
        blocks("<ul><li>one</li><li>two</li></ul>"),
        std::slice::from_ref(&expected)
    );
    // Pretty-printed, with nothing between the items but layout.
    assert_eq!(
        blocks("<ul>\n<li>one</li>\n<li>two</li>\n</ul>"),
        std::slice::from_ref(&expected)
    );
    // Items that are never closed.
    assert_eq!(blocks("<ul><li>one<li>two</ul>"), [expected]);
}

#[test]
fn an_ordered_list_keeps_its_numbering() {
    let found = blocks("<ol><li>first</li><li>second</li></ol>");
    assert!(
        matches!(&found[0], Block::List { ordered: true, items } if items.len() == 2),
        "{found:?}"
    );
}

#[test]
fn a_link_stays_a_link_with_its_text() {
    assert_eq!(
        blocks("<p>see <a href=\"https://example.com/x\">the docs</a></p>"),
        [para(&[
            t("see "),
            link("the docs", "https://example.com/x")
        ])]
    );
    assert_eq!(
        blocks("<a href='mailto:a@b.c'>mail</a>"),
        [para(&[link("mail", "mailto:a@b.c")])]
    );
    assert_eq!(
        blocks("<a href=https://x.test/?a=1&amp;b=2>x</a>"),
        [para(&[link("x", "https://x.test/?a=1&b=2")])]
    );
}

#[test]
fn emphasis_strong_and_code_keep_their_text() {
    assert_eq!(
        blocks("<p>a little more <em>you</em></p>"),
        [para(&[t("a little more "), italic("you")])]
    );
    assert_eq!(
        blocks("<p><strong>bold</strong> and <code>x = 1</code></p>"),
        [para(&[bold("bold"), t(" and "), code("x = 1")])]
    );
    assert_eq!(
        blocks("<b>b</b><i>i</i><u>u</u><s>s</s><del>d</del>"),
        [para(&[
            bold("b"),
            italic("i"),
            Span {
                underline: true,
                ..t("u")
            },
            Span {
                strike: true,
                ..t("sd")
            },
        ])]
    );
    assert_eq!(
        blocks("<b>bold <i>both</i></b>"),
        [para(&[
            bold("bold "),
            Span {
                italic: true,
                ..bold("both")
            }
        ])]
    );
}

#[test]
fn code_blocks_keep_their_body() {
    assert_eq!(
        blocks("<pre><code>const a = 1;</code></pre>"),
        [Block::Code("const a = 1;".into())]
    );
    assert_eq!(
        blocks("<pre>\nline 1\n  line 2\n</pre>"),
        [Block::Code("line 1\n  line 2".into())]
    );
    assert_eq!(
        blocks("<pre><code>a &lt; b &amp;&amp; **not bold**</code></pre>"),
        [Block::Code("a < b && **not bold**".into())]
    );
}

#[test]
fn layout_between_blocks_is_dropped_and_spacing_the_sender_typed_is_kept() {
    assert_eq!(
        blocks("<p>intro</p>\n<p>outro</p>"),
        [para(&[t("intro")]), para(&[]), para(&[t("outro")])]
    );
    assert_eq!(
        blocks("<p><strong>a</strong> <em>b</em> and <code>c</code></p>"),
        [para(&[
            bold("a"),
            t(" "),
            italic("b"),
            t(" and "),
            code("c")
        ])]
    );
    assert_eq!(
        blocks("<p>first line\nsecond line</p>"),
        [para(&[t("first line\nsecond line")])]
    );
    assert_eq!(
        blocks("first<br>second<br/>third"),
        [para(&[t("first\nsecond\nthird")])]
    );
    let item = blocks("<ul>\n<li>one <em>two</em> words</li>\n</ul>");
    assert_eq!(
        item,
        [Block::List {
            ordered: false,
            items: vec![vec![para(&[t("one "), italic("two"), t(" words")])]]
        }]
    );
}

#[test]
fn a_blockquote_keeps_its_text_and_its_shape() {
    assert_eq!(
        blocks("<blockquote>quoted line</blockquote>"),
        [Block::Quote(vec![para(&[t("quoted line")])])]
    );
    assert_eq!(
        blocks("<blockquote><p>quote with <strong>bold</strong></p></blockquote><p>reply</p>"),
        [
            Block::Quote(vec![para(&[t("quote with "), bold("bold")])]),
            para(&[t("reply")])
        ]
    );
}

#[test]
fn text_beside_a_block_becomes_its_own_paragraph() {
    assert_eq!(
        blocks("before<p>inside</p>after"),
        [
            para(&[t("before")]),
            para(&[t("inside")]),
            para(&[t("after")])
        ]
    );
    assert_eq!(
        blocks("<p>one<p>two"),
        [para(&[t("one")]), para(&[]), para(&[t("two")])]
    );
    assert_eq!(
        blocks("<div>a</div><div>b</div>"),
        [para(&[t("a")]), para(&[t("b")])]
    );
}

#[test]
fn disallowed_tags_are_unwrapped_and_their_text_kept() {
    assert_eq!(
        shown("<p>keep <script>alert(1)</script><marquee>this</marquee></p>"),
        "keep this"
    );
    assert_eq!(shown("<table><tr><td>cell</td></tr></table>"), "cell");
    assert_eq!(shown("<h1>Title</h1>"), "Title");
    assert_eq!(shown("a<style>p { color: red }</style>b"), "ab");
    assert_eq!(shown("<span data-mx-color=\"#f00\">red</span>"), "red");
}

#[test]
fn nothing_a_message_carries_can_run_or_load() {
    // An image and its handler are gone; an event handler on a kept element
    // is never read.
    assert_eq!(
        blocks("<p onclick=\"steal()\">text</p><img src=x onerror=steal()>"),
        [para(&[t("text")])]
    );
    assert_eq!(
        blocks("<p><a href=\"javascript:alert(1)\">click</a></p>"),
        [para(&[t("click")])]
    );
    for href in [
        "JaVaScRiPt:alert(1)",
        " javascript:alert(1)",
        "data:text/html,x",
        "file:///C:/x",
        "vbscript:x",
        "//evil.test",
        "java\tscript:x",
    ] {
        let found = blocks(&format!("<a href=\"{href}\">x</a>"));
        assert_eq!(found, [para(&[t("x")])], "{href}");
    }
    assert_eq!(
        blocks("<iframe src=\"https://evil.test\"></iframe><object data=x></object>ok"),
        [para(&[t("ok")])]
    );
    assert_eq!(
        shown("<a href=\"https://ok.test\" onclick=\"x()\" href=\"javascript:1\">x</a>"),
        "x"
    );
    assert_eq!(
        blocks("<a title=\"a > b\" href=\"https://ok.test\">x</a>"),
        [para(&[link("x", "https://ok.test")])]
    );
}

#[test]
fn comments_and_doctypes_are_dropped() {
    assert_eq!(
        shown("<!DOCTYPE html><!-- hidden --><p>seen</p><!-- unterminated"),
        "seen"
    );
}

#[test]
fn broken_markup_does_its_best_and_never_panics() {
    assert_eq!(shown("<p>unclosed <b>bold"), "unclosed bold");
    assert_eq!(shown("stray </b> end </p> tags"), "stray  end  tags");
    assert_eq!(shown("a < b and c > d"), "a < b and c > d");
    assert_eq!(shown("<p>5 < 6</p>"), "5 < 6");
    // With no ">" anywhere this is not HTML at all, and is shown as typed.
    assert_eq!(shown("text <b"), "text <b");
    assert_eq!(shown("<p>ok</p> then <b"), "ok\n then ");
    assert_eq!(shown("<>"), "<>");
    assert_eq!(shown("<p></p><ul></ul>"), "");
    assert_eq!(shown("<\u{1F600}>"), "<\u{1F600}>");
}

#[test]
fn ten_thousand_nested_tags_do_not_exhaust_the_stack() {
    let deep = format!("{}deep{}", "<b>".repeat(10_000), "</b>".repeat(10_000));
    assert_eq!(blocks(&deep), [para(&[bold("deep")])]);
    let quotes = format!("{}q", "<blockquote>".repeat(10_000));
    assert_eq!(shown(&quotes), "q");
}

#[test]
fn markdown_is_applied_to_html_text_but_not_inside_links_or_code() {
    assert_eq!(
        blocks("<p>this is **bold** here</p>"),
        [para(&[t("this is "), bold("bold"), t(" here")])]
    );
    assert_eq!(
        blocks("<code>**not bold**</code>"),
        [para(&[code("**not bold**")])]
    );
    assert_eq!(
        blocks("<a href=\"https://a.test\">https://b.test **x**</a>"),
        [para(&[link("https://b.test **x**", "https://a.test")])]
    );
    assert_eq!(
        blocks("<p>go to https://x.test/a now</p>"),
        [para(&[
            t("go to "),
            link("https://x.test/a", "https://x.test/a"),
            t(" now")
        ])]
    );
}

// ---- references

#[test]
fn references_are_resolved_once() {
    assert_eq!(
        shown("Tom &amp; Jerry said &quot;hi&quot;"),
        "Tom & Jerry said \"hi\""
    );
    assert_eq!(shown("AT&T and R&D"), "AT&T and R&D");
    assert_eq!(shown("<p>Tom &amp; Jerry</p>"), "Tom & Jerry");
    assert_eq!(shown("&amp;amp;"), "&amp;");
    assert_eq!(shown("<p>&amp;amp;</p>"), "&amp;");
    assert_eq!(
        shown("<p>a&nbsp;b &mdash; c&hellip; &amp;nbsp;</p>"),
        "a\u{a0}b \u{2014} c\u{2026} &nbsp;"
    );
}

#[test]
fn an_escaped_tag_in_plain_text_stays_text() {
    assert_eq!(
        blocks("&lt;script&gt;alert(1)&lt;/script&gt;"),
        [para(&[t("<script>alert(1)</script>")])]
    );
    assert_eq!(
        shown("<p>&lt;b&gt;not bold&lt;/b&gt;</p>"),
        "<b>not bold</b>"
    );
}

#[test]
fn a_preview_limit_does_not_cut_a_reference_in_half() {
    assert_eq!(
        plain_text(&render("Tom &amp;amp; Jerry", Some(9))),
        "Tom &amp;"
    );
    assert_eq!(
        plain_text(&render("a long plain message", Some(6))),
        "a long"
    );
    assert_eq!(
        plain_text(&render("<p>Tom &amp; Jerry</p>", Some(11))),
        "Tom &"
    );
    assert_eq!(render("", Some(5)), RichText::default());
}

// ---- plain text and Markdown

#[test]
fn plain_text_is_one_paragraph_with_its_line_breaks() {
    assert_eq!(blocks("just words"), [para(&[t("just words")])]);
    assert_eq!(
        blocks("line one\nline two"),
        [para(&[t("line one\nline two")])]
    );
    assert!(blocks("   ").is_empty());
}

#[test]
fn inline_markdown_becomes_styles() {
    assert_eq!(
        blocks("a **bold** b"),
        [para(&[t("a "), bold("bold"), t(" b")])]
    );
    assert_eq!(
        blocks("an *italic* and _another_"),
        [para(&[
            t("an "),
            italic("italic"),
            t(" and "),
            italic("another")
        ])]
    );
    assert_eq!(
        blocks("~~gone~~"),
        [para(&[Span {
            strike: true,
            ..t("gone")
        }])]
    );
    assert_eq!(
        blocks("run `x = 1` now"),
        [para(&[t("run "), code("x = 1"), t(" now")])]
    );
    assert_eq!(
        blocks("**bold with `code`**"),
        [para(&[
            bold("bold with "),
            Span {
                code: true,
                ..bold("code")
            }
        ])]
    );
    assert_eq!(
        blocks("(*aside*)"),
        [para(&[t("("), italic("aside"), t(")")])]
    );
}

#[test]
fn markers_that_are_not_markdown_stay_as_typed() {
    // As in the Electron app, a spaced pair of asterisks is emphasis: the
    // rule only asks that the opening one follows white space.
    assert_eq!(
        blocks("2 * 3 * 4"),
        [para(&[t("2 "), italic(" 3 "), t(" 4")])]
    );
    assert_eq!(shown("2*3*4"), "2*3*4");
    assert_eq!(
        shown("snake_case_name and file_name.txt"),
        "snake_case_name and file_name.txt"
    );
    assert_eq!(blocks("snake_case_name"), [para(&[t("snake_case_name")])]);
    assert_eq!(shown("a ** b"), "a ** b");
    assert_eq!(shown("unclosed `code"), "unclosed `code");
    assert_eq!(shown("*two\nlines*"), "*two\nlines*");
    assert_eq!(shown("~~"), "~~");
    assert_eq!(shown("5*3=15"), "5*3=15");
}

#[test]
fn links_are_made_from_markdown_and_from_bare_addresses() {
    assert_eq!(
        blocks("[the docs](https://example.com/x)"),
        [para(&[link("the docs", "https://example.com/x")])]
    );
    assert_eq!(
        blocks("see https://example.com/a?b=1 ok"),
        [para(&[
            t("see "),
            link("https://example.com/a?b=1", "https://example.com/a?b=1"),
            t(" ok")
        ])]
    );
    assert_eq!(
        blocks("http://a.test"),
        [para(&[link("http://a.test", "http://a.test")])]
    );
    // Not links: another scheme, a word run into the address, an empty label.
    assert_eq!(
        shown("[x](javascript:alert(1))"),
        "[x](javascript:alert(1))"
    );
    assert_eq!(
        blocks("[x](javascript:alert(1))"),
        [para(&[t("[x](javascript:alert(1))")])]
    );
    assert_eq!(blocks("xhttps://a.test"), [para(&[t("xhttps://a.test")])]);
    assert_eq!(blocks("[](https://a.test)").len(), 1);
    assert_eq!(
        blocks("ftp://a.test and https://"),
        [para(&[t("ftp://a.test and https://")])]
    );
}

#[test]
fn a_fenced_block_is_code_and_its_first_line_names_the_language() {
    assert_eq!(
        blocks("```\nconst a = 1;\n```"),
        [Block::Code("const a = 1;".into())]
    );
    assert_eq!(
        blocks("before\n```rust\nlet a = **1**;\n```\nafter"),
        [
            para(&[t("before\n")]),
            Block::Code("let a = **1**;".into()),
            para(&[t("\nafter")])
        ]
    );
    assert_eq!(blocks("```one line```"), [Block::Code("one line".into())]);
}

#[test]
fn the_text_alone_is_a_block_to_a_line() {
    let rich = render(
        "<p>intro</p><ul><li>one</li><li>two</li></ul><blockquote>quoted</blockquote><pre>code</pre>",
        None,
    );
    assert_eq!(plain_text(&rich), "intro\none\ntwo\nquoted\ncode");
}

#[test]
fn what_counts_as_html() {
    assert!(looks_like_html("<p>x</p>"));
    assert!(looks_like_html("a <br> b"));
    assert!(looks_like_html("</b>"));
    assert!(looks_like_html("<!-- c -->"));
    assert!(!looks_like_html("a < b"));
    assert!(!looks_like_html("1 < 2 > 0"));
    assert!(!looks_like_html("<3"));
    assert!(!looks_like_html("no tags at all"));
    assert!(!looks_like_html("<b unclosed"));
}

#[test]
fn the_one_line_form_has_no_line_breaks_whatever_the_text_is() {
    // Plain text of several lines: the chat list has room for one.
    assert_eq!(
        readable_line("Trae says:\n\nOr honestly I was\r\n\tthinking"),
        "Trae says: Or honestly I was thinking"
    );
    assert_eq!(readable_line("a &amp; b\nc"), "a & b c");
    assert_eq!(readable_line("one<br>two"), "one two");
    assert_eq!(readable_line("  plain  "), "plain");
}

#[test]
fn blank_lines_are_kept_in_every_form_a_message_comes_in() {
    let read = |text: &str| plain_text(&render(text, None));
    // Plain text, as typed.
    assert_eq!(read("a\n\nb"), "a\n\nb");
    assert_eq!(read("a\n\n\nb"), "a\n\n\nb");
    // Line breaks, with or without a line end between them.
    assert_eq!(read("a<br><br>b"), "a\n\nb");
    assert_eq!(read("a<br/>\n<br/>b"), "a\n\nb");
    // Paragraphs stand apart by a blank line, as in any browser.
    assert_eq!(read("<p>a</p><p>b</p>"), "a\n\nb");
    assert_eq!(read("<p>a</p>\n<p>b</p>\n<p>c</p>"), "a\n\nb\n\nc");
    assert_eq!(read("<p>a</p>\n<p></p>\n<p>b</p>"), "a\n\nb");
    // A paragraph or a division that holds only a line break is one
    // blank line, not three.
    assert_eq!(read("<p>a</p><p><br></p><p>b</p>"), "a\n\nb");
    assert_eq!(read("<div>a</div><div><br></div><div>b</div>"), "a\n\nb");
    assert_eq!(read("<p>a</p><p><br></p><p><br></p><p>b</p>"), "a\n\n\nb");
    // Divisions are lines, not paragraphs.
    assert_eq!(read("<div>a</div><div>b</div>"), "a\nb");
    // Inside a quote and a list item too.
    assert_eq!(
        read("<blockquote><p>a</p><p>b</p></blockquote><p>c</p>"),
        "a\n\nb\nc"
    );
    assert_eq!(read("<ul><li><p>a</p></li><li><p>b</p></li></ul>"), "a\nb");
    // None at the start or the end.
    assert_eq!(read("<p><br></p><p>a</p><p><br></p>"), "a");
}

#[test]
fn a_blank_line_is_an_empty_paragraph() {
    let rich = render("<p>a</p><p>b</p>", None);
    assert_eq!(rich.blocks.len(), 3);
    assert_eq!(rich.blocks[1], Block::Paragraph(Vec::new()));
}
