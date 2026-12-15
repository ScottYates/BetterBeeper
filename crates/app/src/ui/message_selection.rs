//! Selecting text across the messages of a chat.
//!
//! The list draws only the messages near the part that is in view, and the
//! selection library lets a selection go when the text at one of its ends
//! is no longer drawn. So the whole list is one participant of the
//! library, which never goes away, and the selection is kept here as two
//! places in the chat's text (`model::message_selection`). The library
//! still runs the gesture: the press, the drag, a double click, a
//! shift-click, the scrolling at the list's edge, the clearing, the copy.
//! Each end it reports carries the place in the text that was under it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    App, Bounds, ContentMask, Element, ElementId, GlobalElementId, HitboxBehavior, Hsla,
    InspectorElementId, LayoutId, Pixels, Point, SharedString, StyledText, TextLayout, Window,
    fill, point, px,
};
use gpui_base::{
    TextSelectionContentKey, TextSelectionHandle, TextSelectionRegistration, TextSelectionRun,
};

use crate::model::message_selection::{Ordinals, Place, Span};

/// One line of a message as it was drawn.
#[derive(Clone)]
struct Drawn {
    message: u32,
    line: u32,
    text: SharedString,
    layout: TextLayout,
    bounds: Bounds<Pixels>,
}

/// The lines of a message, for copying. Nothing for a row without text.
type LinesAt = Rc<dyn Fn(usize, &App) -> Option<Vec<String>>>;

#[derive(Default)]
struct State {
    numbers: Ordinals,
    /// Where each message stands in the chat, as of this draw.
    order: HashMap<u32, usize>,
    /// The lines drawn so far in this draw.
    drawing: Vec<Drawn>,
    /// The lines of the last finished draw. Presses are looked up here.
    drawn: Vec<Drawn>,
    /// The selection: where it began and where it ends now.
    chosen: Option<(Place, Place)>,
    /// The keys the library last gave. A selection that is at rest changes
    /// only when these do.
    keys: (Option<u64>, Option<u64>),
    /// Where the library's points are counted from.
    origin: Point<Pixels>,
    lines_at: Option<LinesAt>,
}

impl State {
    fn span(&self) -> Option<Span> {
        let (anchor, cursor) = self.chosen?;
        Span::between(anchor, cursor, |message| self.order.get(&message).copied())
    }

    /// The place in the text nearest to a point of the window.
    fn place_at(&self, at: Point<Pixels>) -> Option<Place> {
        let lines = if self.drawn.is_empty() {
            &self.drawing
        } else {
            &self.drawn
        };
        // The line the point is on, else the one nearest above or below.
        let away = |line: &Drawn| {
            if at.y < line.bounds.top() {
                line.bounds.top() - at.y
            } else if at.y > line.bounds.bottom() {
                at.y - line.bounds.bottom()
            } else {
                px(0.)
            }
        };
        let line = lines.iter().min_by(|a, b| {
            away(a)
                .partial_cmp(&away(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
        // Above a line is before its first letter, below it after its last.
        let index = if at.y < line.bounds.top() {
            0
        } else if at.y > line.bounds.bottom() {
            line.text.len()
        } else {
            match line.layout.index_for_position(at) {
                // On a letter: before it or after it, whichever is nearer.
                Ok(index) => {
                    let next = (index + 1..=line.text.len())
                        .find(|next| line.text.is_char_boundary(*next))
                        .unwrap_or(line.text.len());
                    let x = |index| line.layout.position_for_index(index).map(|at| at.x);
                    match (x(index), x(next)) {
                        (Some(before), Some(after))
                            if after > before && at.x - before > after - at.x =>
                        {
                            next
                        }
                        _ => index,
                    }
                }
                Err(index) => index,
            }
        };
        Some(Place {
            message: line.message,
            line: line.line,
            at: index.min(line.text.len()) as u32,
        })
    }
}

/// The selection of one message list. The view that draws the list owns it.
#[derive(Clone)]
pub struct Selection {
    state: Rc<RefCell<State>>,
    handle: TextSelectionHandle,
}

impl Selection {
    pub fn new(cx: &mut App) -> Selection {
        let state = Rc::new(RefCell::new(State::default()));
        let handle = TextSelectionHandle::new("", cx);
        // Each end of a selection is told which place in the text it is at.
        handle.resolve_content_key_with(
            {
                let state = state.clone();
                move |content: Point<Pixels>, _| {
                    let state = state.borrow();
                    state
                        .place_at(content + state.origin)
                        .map(|place| TextSelectionContentKey::new(place.key()))
                }
            },
            cx,
        );
        // What is copied is read from the messages, drawn or not.
        handle.copy_with(
            {
                let state = state.clone();
                move |cx: &mut App| {
                    let (span, lines_at) = {
                        let state = state.borrow();
                        (state.span(), state.lines_at.clone())
                    };
                    match (span, lines_at) {
                        (Some(span), Some(lines_at)) => span.text(|index| lines_at(index, cx)),
                        _ => String::new(),
                    }
                }
            },
            cx,
        );
        Selection { state, handle }
    }

    /// Starts a draw of the list. `order` gives the messages as they stand
    /// in the chat now, by id with their place; `lines_at` reads a
    /// message's lines for copying.
    pub fn begin<'a>(
        &self,
        order: impl Iterator<Item = (&'a str, usize)>,
        lines_at: impl Fn(usize, &App) -> Option<Vec<String>> + 'static,
    ) {
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        state.order.clear();
        for (id, index) in order {
            let number = state.numbers.of(id);
            state.order.insert(number, index);
        }
        state.drawing.clear();
        state.lines_at = Some(Rc::new(lines_at));
    }

    /// Lets the selection go, as when another chat is opened.
    pub fn forget(&self) {
        let mut state = self.state.borrow_mut();
        state.chosen = None;
        state.keys = (None, None);
        state.drawn.clear();
        state.drawing.clear();
    }

    /// One line of a message's text, which can be selected. `colour` goes
    /// behind the selected part.
    pub fn line(
        &self,
        message_id: &str,
        line: usize,
        text: SharedString,
        styled: StyledText,
        colour: Hsla,
    ) -> Line {
        let message = self.state.borrow_mut().numbers.of(message_id);
        Line {
            selection: self.clone(),
            message,
            line: line as u32,
            text,
            styled,
            colour,
        }
    }

    /// Ends a draw of the list. Goes after the list, over all of it.
    pub fn finish(&self) -> Finish {
        Finish {
            selection: self.clone(),
        }
    }

    /// The selected text, as it would be copied.
    #[cfg(test)]
    pub fn text(&self, cx: &App) -> String {
        let (span, lines_at) = {
            let state = self.state.borrow();
            (state.span(), state.lines_at.clone())
        };
        match (span, lines_at) {
            (Some(span), Some(lines_at)) => span.text(|index| lines_at(index, cx)),
            _ => String::new(),
        }
    }
}

/// A line of a message, drawn with the selected part marked.
pub struct Line {
    selection: Selection,
    message: u32,
    line: u32,
    text: SharedString,
    styled: StyledText,
    colour: Hsla,
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.styled.request_layout(None, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.styled
            .prepaint(None, inspector_id, bounds, state, window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled.layout().clone();
        // The selected part, behind the letters.
        let part = {
            let state = self.selection.state.borrow();
            state.order.get(&self.message).and_then(|index| {
                state
                    .span()
                    .and_then(|span| span.part_of(*index, self.line, self.text.len()))
            })
        };
        if let Some(part) = part.filter(|part| !part.is_empty()) {
            for quad in marks(&layout, bounds, part.start, part.end) {
                window.paint_quad(fill(quad, self.colour));
            }
        }
        self.styled
            .paint(None, inspector_id, bounds, state, &mut (), window, cx);
        self.selection.state.borrow_mut().drawing.push(Drawn {
            message: self.message,
            line: self.line,
            text: self.text.clone(),
            layout,
            bounds,
        });
    }
}

/// The rectangles behind the letters from `from` to `to` of a text that
/// may be wrapped over several rows.
fn marks(
    layout: &TextLayout,
    bounds: Bounds<Pixels>,
    from: usize,
    to: usize,
) -> Vec<Bounds<Pixels>> {
    let (Some(start), Some(end)) = (
        layout.position_for_index(from),
        layout.position_for_index(to),
    ) else {
        return Vec::new();
    };
    let row = layout.line_height();
    if start.y == end.y {
        return vec![Bounds::from_corners(start, point(end.x, end.y + row))];
    }
    let mut out = vec![Bounds::from_corners(
        start,
        point(bounds.right(), start.y + row),
    )];
    if end.y > start.y + row {
        out.push(Bounds::from_corners(
            point(bounds.left(), start.y + row),
            point(bounds.right(), end.y),
        ));
    }
    out.push(Bounds::from_corners(
        point(bounds.left(), end.y),
        point(end.x, end.y + row),
    ));
    out
}

/// Tells the selection library about the list as it was just drawn, and
/// takes from it what is selected now.
pub struct Finish {
    selection: Selection,
}

/// How far past the list the library is told the text goes. It scrolls a
/// list during a drag only where text is cut off at an edge.
const BEYOND: f32 = 100_000.;

impl Element for Finish {
    type RequestLayoutState = ();
    type PrepaintState = Option<gpui::Hitbox>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        // Over the whole list, without taking room in it.
        let style = gpui::Style {
            position: gpui::Position::Absolute,
            inset: gpui::Edges::all(px(0.).into()),
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Option<gpui::Hitbox> {
        // The text is said to go on above and below what is in view, cut
        // off at the list's edges.
        let text = Bounds::from_corners(
            point(bounds.left(), bounds.top() - px(BEYOND)),
            point(bounds.right(), bounds.bottom() + px(BEYOND)),
        );
        Some(
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.insert_hitbox(text, HitboxBehavior::Normal)
            }),
        )
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Option<gpui::Hitbox>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(hitbox) = hitbox.take() else {
            return;
        };
        let handle = self.selection.handle.clone();
        let text = hitbox.bounds;
        // What was drawn in this draw is what presses are looked up in
        // from now on.
        let (runs, lines) = {
            let mut state = self.selection.state.borrow_mut();
            state.origin = text.origin;
            state.drawn = std::mem::take(&mut state.drawing);
            (
                state
                    .drawn
                    .iter()
                    .map(|line| {
                        TextSelectionRun::new(line.text.clone(), line.layout.clone(), line.bounds)
                    })
                    .collect::<Vec<_>>(),
                state
                    .drawn
                    .iter()
                    .map(|line| line.bounds)
                    .collect::<Vec<_>>(),
            )
        };
        let registration = TextSelectionRegistration::new(hitbox, text)
            .with_text_bounds(lines)
            .with_rendered_element(&handle, window, cx);
        handle.register(registration, window, cx);
        // The library looks words up in these for a double click. What it
        // works out from them as selected is not used.
        let _ = handle.update_runs(&runs, cx);

        let snapshot = handle.snapshot(cx);
        let pointer = window.mouse_position();
        let mut state = self.selection.state.borrow_mut();
        let before = state.chosen;
        match snapshot {
            None => {
                state.chosen = None;
                state.keys = (None, None);
            }
            Some(snapshot) => {
                let key = |end: gpui_base::TextSelectionEndpoint| {
                    end.content_key().map(TextSelectionContentKey::value)
                };
                let keys = (key(snapshot.anchor()), key(snapshot.cursor()));
                let place = |key: Option<u64>| key.map(Place::from_key);
                if snapshot.is_selecting() {
                    // While it is dragged the end is where the pointer is
                    // now: the list may have scrolled under a pointer that
                    // did not move.
                    let cursor = state.place_at(pointer).or(place(keys.1));
                    if let (Some(anchor), Some(cursor)) = (place(keys.0), cursor) {
                        state.chosen = Some((anchor, cursor));
                    }
                    state.keys = keys;
                } else if keys != state.keys {
                    // At rest it changes when the library says so: a click
                    // with Shift held, a double click.
                    if let (Some(anchor), Some(cursor)) = (place(keys.0), place(keys.1)) {
                        state.chosen = Some((anchor, cursor));
                    }
                    state.keys = keys;
                }
            }
        }
        // The lines were drawn with the selection as it was. Drawn again
        // when it is another now.
        if state.chosen != before {
            window.refresh();
        }
    }
}
