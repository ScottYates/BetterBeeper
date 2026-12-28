//! Draws a message's text. The core crate has already reduced the message
//! to styled runs (`bb_core::rich_text`), so nothing here reads HTML.

use std::ops::Range;

use crate::model::thread_search::mark_ranges;
use bb_core::rich_text::{Block, RichText, Span};
use gpui::{
    AnyElement, FontStyle, FontWeight, HighlightStyle, InteractiveElement, InteractiveText,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, StrikethroughStyle,
    Styled, StyledText, UnderlineStyle, div, px,
};

/// How far the pointer may move between press and release and still
/// click a link, in pixels.
const CLICK_SLACK: f32 = 4.0;

use crate::model::theme::Tokens;
use crate::ui::theme::color;

/// One styled stretch of text within a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunSpec {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub code: bool,
    pub link: Option<String>,
}

/// One drawn line of a message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// How many list levels deep the line sits.
    pub indent: u8,
    /// How many quote bars stand left of the line.
    pub quote: u8,
    /// Preformatted text.
    pub code: bool,
    /// The marker of a list item, on its first line.
    pub bullet: Option<String>,
    pub runs: Vec<RunSpec>,
}

impl Line {
    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }
}

fn run_of(span: &Span, text: &str) -> RunSpec {
    RunSpec {
        text: text.to_owned(),
        bold: span.bold,
        italic: span.italic,
        strike: span.strike,
        underline: span.underline,
        code: span.code,
        link: span.link.clone(),
    }
}

fn push_blocks(blocks: &[Block], indent: u8, quote: u8, out: &mut Vec<Line>) {
    for block in blocks {
        match block {
            Block::Paragraph(spans) => {
                let mut line = Line {
                    indent,
                    quote,
                    ..Line::default()
                };
                for span in spans {
                    // A newline in a run is a line break the sender typed.
                    let mut parts = span.text.split('\n');
                    if let Some(first) = parts.next()
                        && !first.is_empty()
                    {
                        line.runs.push(run_of(span, first));
                    }
                    for part in parts {
                        out.push(std::mem::replace(
                            &mut line,
                            Line {
                                indent,
                                quote,
                                ..Line::default()
                            },
                        ));
                        if !part.is_empty() {
                            line.runs.push(run_of(span, part));
                        }
                    }
                }
                out.push(line);
            }
            Block::Quote(inner) => push_blocks(inner, indent, quote.saturating_add(1), out),
            Block::Code(text) => {
                for row in text.trim_end_matches('\n').split('\n') {
                    out.push(Line {
                        indent,
                        quote,
                        code: true,
                        bullet: None,
                        runs: vec![RunSpec {
                            text: row.to_owned(),
                            bold: false,
                            italic: false,
                            strike: false,
                            underline: false,
                            code: true,
                            link: None,
                        }],
                    });
                }
            }
            Block::List { ordered, items } => {
                for (number, item) in items.iter().enumerate() {
                    let start = out.len();
                    push_blocks(item, indent.saturating_add(1), quote, out);
                    if out.len() == start {
                        out.push(Line {
                            indent: indent.saturating_add(1),
                            quote,
                            ..Line::default()
                        });
                    }
                    out[start].bullet = Some(if *ordered {
                        format!("{}.", number + 1)
                    } else {
                        "\u{2022}".to_owned()
                    });
                }
            }
        }
    }
}

/// The lines a message's text is drawn as.
pub fn lines(text: &RichText) -> Vec<Line> {
    let mut out = Vec::new();
    push_blocks(&text.blocks, 0, 0, &mut out);
    out
}

/// The byte range each run covers in its line's text, with the link it
/// carries.
fn run_ranges(line: &Line) -> Vec<(Range<usize>, &RunSpec)> {
    let mut at = 0;
    line.runs
        .iter()
        .map(|run| {
            let range = at..at + run.text.len();
            at = range.end;
            (range, run)
        })
        .collect()
}

/// Draws rich text. `id` tells this text's lines from every other text's,
/// `order` is this text's place among the texts on screen (a selection over
/// several of them is copied in that order), `link` is the colour of a
/// link, `selection` the colour behind selected text, and `open` is called
/// with a link's address when it is clicked. `terms` are the words of a
/// search in the conversation: they are marked where they are found.
/// How a text is drawn in its bubble.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    /// The colour of a link.
    pub link: gpui::Hsla,
    /// The colour behind selected text.
    pub selection: gpui::Hsla,
    /// The words of a search in the conversation. They are marked where
    /// they are found.
    pub terms: &'a [String],
    /// The selection of the list the text is in.
    pub lines: &'a crate::ui::message_selection::Selection,
}

pub fn element(
    id: &str,
    text: &RichText,
    tokens: &Tokens,
    look: Look<'_>,
    open: impl Fn(&str, &mut gpui::App) + Clone + 'static,
) -> AnyElement {
    let Look {
        link,
        selection,
        terms,
        lines: lines_of_list,
    } = look;
    let rows = lines(text).into_iter().enumerate().map(|(ix, line)| {
        let content: SharedString = if line.runs.is_empty() {
            // An empty line still takes a line's height.
            " ".into()
        } else {
            line.text().into()
        };
        let mut highlights = Vec::new();
        let mut link_ranges = Vec::new();
        let mut link_urls = Vec::new();
        for (range, run) in run_ranges(&line) {
            if range.is_empty() {
                continue;
            }
            let mut style = HighlightStyle::default();
            if run.bold {
                style.font_weight = Some(FontWeight::BOLD);
            }
            if run.italic {
                style.font_style = Some(FontStyle::Italic);
            }
            if run.strike {
                style.strikethrough = Some(StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                });
                style.fade_out = Some(0.4);
            }
            if run.code && !line.code {
                style.background_color = Some(color(tokens.bg_elev_2));
            }
            if run.underline || run.link.is_some() {
                style.underline = Some(UnderlineStyle {
                    thickness: px(1.),
                    color: None,
                    wavy: false,
                });
            }
            if let Some(url) = &run.link {
                style.color = Some(link);
                link_ranges.push(range.clone());
                link_urls.push(url.clone());
            }
            if style != HighlightStyle::default() {
                highlights.push((range, style));
            }
        }
        // The words that are searched for, over whatever style the text
        // has there.
        let marks = mark_ranges(&content, terms).into_iter().map(|range| {
            (
                range,
                HighlightStyle {
                    background_color: Some(color(tokens.warn).opacity(0.45)),
                    ..HighlightStyle::default()
                },
            )
        });
        let marked: Vec<_> = marks.clone().map(|(range, _)| range).collect();
        let mark_color = color(tokens.warn).opacity(0.45);
        let highlights: Vec<_> = gpui::combine_highlights(highlights, marks)
            .map(|(range, mut style)| {
                // The mark's background wins over the text's own, such as
                // the one behind code.
                if marked
                    .iter()
                    .any(|mark| mark.start <= range.start && range.end <= mark.end)
                {
                    style.background_color = Some(mark_color);
                }
                (range, style)
            })
            .collect();
        // Text that can be selected with the pointer and copied. The list
        // it is in keeps the selection, also when this line is not drawn.
        let selectable = lines_of_list.line(
            id,
            ix,
            content.clone(),
            StyledText::new(content.clone()).with_highlights(highlights.clone()),
            selection,
        );
        let words: AnyElement = if link_ranges.is_empty() {
            selectable.into_any_element()
        } else {
            // A line with a link: the same words once more on top, not
            // drawn, only to tell which link a click is on. Underneath
            // them the line is selected like any other.
            let unseen: Vec<_> = highlights
                .iter()
                .map(|(range, style)| {
                    let mut style = *style;
                    style.color = Some(gpui::transparent_black());
                    style.background_color = None;
                    style.underline = None;
                    style.strikethrough = None;
                    (range.clone(), style)
                })
                .collect();
            let styled = StyledText::new(content).with_highlights(unseen);
            // Where each letter is, to tell which link a click is on.
            let layout = styled.layout().clone();
            let open = open.clone();
            let ranges = link_ranges.clone();
            // gpui's link text only gives the pointer its hand over a
            // link here. Its own click is not used: it keeps a press whose
            // release it did not see, as after a drag that selects, and
            // then misses the next click.
            let hand = InteractiveText::new(SharedString::from(format!("{id}-{ix}-links")), styled)
                .on_click(link_ranges, |_, _, _| {});
            div()
                .relative()
                .min_w_0()
                .child(selectable)
                .child(
                    div()
                        .id(SharedString::from(format!("{id}-{ix}-clicks")))
                        .absolute()
                        .inset_0()
                        .text_color(gpui::transparent_black())
                        .on_click(move |event, _, cx| {
                            let gpui::ClickEvent::Mouse(click) = event else {
                                return;
                            };
                            // A press that travelled is a drag that selects
                            // text, not a click. A hand is not still, so a
                            // few pixels are allowed.
                            let travelled = click.up.position - click.down.position;
                            if travelled.x.abs() > px(CLICK_SLACK)
                                || travelled.y.abs() > px(CLICK_SLACK)
                            {
                                return;
                            }
                            let link_at = |position| {
                                let at = layout.index_for_position(position).ok()?;
                                ranges.iter().position(|range| range.contains(&at))
                            };
                            // Pressed and released on the same link.
                            let pressed = link_at(click.down.position);
                            if pressed.is_some()
                                && pressed == link_at(click.up.position)
                                && let Some(url) = pressed.and_then(|which| link_urls.get(which))
                            {
                                open(url, cx);
                            }
                        })
                        .child(hand),
                )
                .into_any_element()
        };

        let mut row = div().flex().min_w_0();
        if line.indent > 0 {
            row = row.pl(px(f32::from(line.indent.saturating_sub(1)) * 16.0));
        }
        for _ in 0..line.quote {
            row = row.child(
                div()
                    .w(px(2.))
                    .mr(px(8.))
                    .flex_none()
                    .bg(color(tokens.accent)),
            );
        }
        if line.indent > 0 {
            row = row.child(
                div()
                    .w(px(18.))
                    .flex_none()
                    .child(line.bullet.clone().unwrap_or_default()),
            );
        }
        let mut body = div().flex_1().min_w_0().child(words);
        if line.code {
            body = body
                .font_family("Consolas")
                .text_size(px(tokens.scaled(12.5)))
                .px(px(6.))
                .bg(color(tokens.bg_elev_2));
        }
        row.child(body)
    });
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .children(rows)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use bb_core::rich_text::render;

    use super::*;

    #[test]
    fn a_blank_line_is_drawn_as_a_line_of_its_own() {
        for text in ["one\n\ntwo", "<p>one</p><p>two</p>", "one<br><br>two"] {
            let texts: Vec<String> = lines(&render(text, None)).iter().map(Line::text).collect();
            assert_eq!(texts, ["one", "", "two"], "{text}");
        }
        let quoted = lines(&render(
            "<blockquote><p>one</p><p>two</p></blockquote>",
            None,
        ));
        assert_eq!(quoted.len(), 3);
        assert!(quoted.iter().all(|line| line.quote == 1), "{quoted:?}");
    }

    #[test]
    fn spans_become_runs_and_blocks_become_lines() {
        let rich = render("**bold** and https://example.com", None);
        let lines = lines(&rich);
        assert!(
            lines[0].runs.iter().any(|r| r.bold && r.text == "bold"),
            "{lines:?}"
        );
        assert!(
            lines[0]
                .runs
                .iter()
                .any(|r| r.link.as_deref() == Some("https://example.com")),
            "{lines:?}"
        );
    }

    #[test]
    fn a_quote_in_a_quote_has_two_bars() {
        let rich = render(
            "<p>said</p><blockquote>outer<blockquote>inner</blockquote></blockquote>",
            None,
        );
        let shape: Vec<(u8, String)> = lines(&rich).iter().map(|l| (l.quote, l.text())).collect();
        assert_eq!(
            shape,
            [
                (0, "said".to_owned()),
                (1, "outer".to_owned()),
                (2, "inner".to_owned())
            ]
        );
    }

    #[test]
    fn a_typed_line_break_starts_a_new_line() {
        let rich = render("one\ntwo\n\nfour", None);
        let texts: Vec<String> = lines(&rich).iter().map(Line::text).collect();
        assert_eq!(texts, ["one", "two", "", "four"]);
    }

    #[test]
    fn a_very_long_word_is_one_line_the_view_may_break_anywhere() {
        let rich = render(&"x".repeat(5000), None);
        let lines = lines(&rich);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text().len(), 5000);
    }

    #[test]
    fn lists_and_code_from_html() {
        let rich = render(
            "<ol><li>first</li><li>second</li></ol><pre><code>let a = 1;\nlet b = 2;</code></pre>",
            None,
        );
        let lines = lines(&rich);
        let shape: Vec<(Option<&str>, u8, bool, String)> = lines
            .iter()
            .map(|l| (l.bullet.as_deref(), l.indent, l.code, l.text()))
            .collect();
        assert_eq!(
            shape,
            [
                (Some("1."), 1, false, "first".to_owned()),
                (Some("2."), 1, false, "second".to_owned()),
                (None, 0, true, "let a = 1;".to_owned()),
                (None, 0, true, "let b = 2;".to_owned()),
            ]
        );
    }

    #[test]
    fn run_ranges_are_byte_ranges_of_the_line() {
        let rich = render("caf\u{e9} **na\u{ef}ve** end", None);
        let line = &lines(&rich)[0];
        let text = line.text();
        for (range, run) in run_ranges(line) {
            assert_eq!(&text[range], run.text.as_str());
        }
    }
}
