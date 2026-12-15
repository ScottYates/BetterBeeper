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

/// Where the list stands: its first drawn line and how far down that is.
type Standing = (u32, u32, Pixels);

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
    /// The keys the library last gave. The selection is taken from them
    /// when they change.
    keys: (Option<u64>, Option<u64>),
    /// Where the list stood when those keys came.
    keys_at: Option<Standing>,
    /// What was selected when a click with Shift held began. The click
    /// extends this.
    held: Option<(Place, Place)>,
    /// All of the chat was selected from the menu. The library has no
    /// ends for that; it is only told that there is a selection.
    all: bool,
    /// The first and the last message of the chat as of this draw, each
    /// with where it stands.
    whole: Option<((u32, usize), (u32, usize))>,
    /// Where the library's points are counted from.
    origin: Point<Pixels>,
    lines_at: Option<LinesAt>,
}

impl State {
    fn span(&self) -> Option<Span> {
        if self.all {
            // From the first message to the last, whichever they are now.
            let ((first, first_at), (last, last_at)) = self.whole?;
            return Some(Span {
                start: Place {
                    message: first,
                    line: 0,
                    at: 0,
                },
                end: Place {
                    message: last,
                    line: u32::MAX,
                    at: u32::MAX,
                },
                start_at: first_at,
                end_at: last_at,
            });
        }
        let (anchor, cursor) = self.chosen?;
        Span::between(anchor, cursor, |message| self.order.get(&message).copied())
    }

    fn standing(&self) -> Option<Standing> {
        self.drawn
            .first()
            .map(|line| (line.message, line.line, line.bounds.top()))
    }

    /// The two ends for what the library reports. A click with Shift held
    /// keeps the far end of what was selected before it: the library looks
    /// that end up again in what is drawn now, which is other text once
    /// the list has scrolled.
    fn ends(&self, anchor: Place, cursor: Place) -> (Place, Place) {
        let Some((first, second)) = self.held else {
            return (anchor, cursor);
        };
        let at = |place: Place| {
            self.order
                .get(&place.message)
                .map(|index| (*index, place.line, place.at))
        };
        let (Some(a), Some(b), Some(to)) = (at(first), at(second), at(cursor)) else {
            return (anchor, cursor);
        };
        let (start, end) = if a <= b {
            (first, second)
        } else {
            (second, first)
        };
        if to < a.min(b) {
            (end, cursor)
        } else if to > a.max(b) {
            (start, cursor)
        } else {
            (first, cursor)
        }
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
    /// Draws the window again when the selection changes.
    _refresh: Rc<gpui::Subscription>,
}

impl Selection {
    pub fn new(window: &Window, cx: &mut App) -> Selection {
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
        // The library lets go of what was selected from the menu at a
        // press or at Escape, and says so here.
        handle.clear_with(
            {
                let state = state.clone();
                let window = window.window_handle();
                move |cx: &mut App| {
                    let had = std::mem::take(&mut state.borrow_mut().all);
                    if had {
                        // The window is in the middle of an update when a
                        // press clears the selection, so it is asked after.
                        cx.defer(move |cx| {
                            _ = window.update(cx, |_, window, _| window.refresh());
                        });
                    }
                }
            },
            cx,
        );
        let refresh = Rc::new(handle.refresh_window_on_change(window, cx));
        Selection {
            state,
            handle,
            _refresh: refresh,
        }
    }

    /// Starts a draw of the list. `order` gives the messages as they stand
    /// in the chat now, by id with their place; `lines_at` reads a
    /// message's lines for copying.
    ///
    /// `order` is given only when the chat's rows have changed since the
    /// last draw: going over every message of a long chat at each draw
    /// is work that shows.
    pub fn begin<'a>(
        &self,
        order: Option<impl Iterator<Item = (&'a str, usize)>>,
        lines_at: impl Fn(usize, &App) -> Option<Vec<String>> + 'static,
        window: &Window,
        cx: &App,
    ) {
        {
            let mut state = self.state.borrow_mut();
            let state = &mut *state;
            if order.is_some() {
                state.order.clear();
                state.whole = None;
            }
            for (id, index) in order.into_iter().flatten() {
                let number = state.numbers.of(id);
                state.order.insert(number, index);
                let here = (number, index);
                state.whole = Some(match state.whole {
                    None => (here, here),
                    Some((first, last)) => (
                        if index < first.1 { here } else { first },
                        if index > last.1 { here } else { last },
                    ),
                });
            }
            state.drawing.clear();
            state.lines_at = Some(Rc::new(lines_at));
        }
        // Before the lines are drawn, so that they are marked as selected
        // in this draw.
        self.adopt(window, cx);
    }

    /// Takes from the library what is selected now. Says whether that is
    /// another selection than before.
    fn adopt(&self, window: &Window, cx: &App) -> bool {
        let snapshot = self.handle.snapshot(cx);
        let pointer = window.mouse_position();
        let mut state = self.state.borrow_mut();
        let before = state.chosen;
        match snapshot {
            None if state.all && self.handle.has_local_selection(cx) => {}
            None => {
                state.all = false;
                state.chosen = None;
                state.keys = (None, None);
            }
            Some(snapshot) => {
                state.all = false;
                let key = |end: gpui_base::TextSelectionEndpoint| {
                    end.content_key().map(TextSelectionContentKey::value)
                };
                let keys = (key(snapshot.anchor()), key(snapshot.cursor()));
                let standing = state.standing();
                if keys != state.keys {
                    // A drag went on, or a click with Shift held or a
                    // double click came.
                    state.keys = keys;
                    state.keys_at = standing;
                    if let (Some(anchor), Some(cursor)) =
                        (keys.0.map(Place::from_key), keys.1.map(Place::from_key))
                    {
                        state.chosen = Some(state.ends(anchor, cursor));
                    }
                } else if snapshot.is_selecting() && standing != state.keys_at {
                    // The list scrolled under a pointer that did not move.
                    // The library still has the end where the text was.
                    if let (Some((anchor, _)), Some(cursor)) =
                        (state.chosen, state.place_at(pointer))
                    {
                        state.chosen = Some((anchor, cursor));
                    }
                }
            }
        }
        state.chosen != before
    }

    /// Lets the selection go, as when another chat is opened.
    pub fn forget(&self) {
        let mut state = self.state.borrow_mut();
        state.chosen = None;
        state.all = false;
        state.keys = (None, None);
        state.keys_at = None;
        state.held = None;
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

    /// Selects the text of every message of the list.
    pub fn select_all(&self, window: &mut Window, cx: &mut App) {
        // A selection made with the pointer goes first: the library
        // would report it on.
        gpui_base::TextSelection::clear(window, cx);
        {
            let mut state = self.state.borrow_mut();
            state.chosen = None;
            state.all = true;
            state.held = None;
        }
        self.handle.set_local_selection(true, cx);
        window.refresh();
    }

    /// Whether any text of the list is selected.
    pub fn is_any(&self) -> bool {
        self.state.borrow().span().is_some()
    }

    /// The selected text of each message, with where the message stands
    /// in the chat.
    pub fn parts(&self, cx: &App) -> Vec<(usize, String)> {
        let (span, lines_at) = {
            let state = self.state.borrow();
            (state.span(), state.lines_at.clone())
        };
        match (span, lines_at) {
            (Some(span), Some(lines_at)) => span.parts(|index| lines_at(index, cx)),
            _ => Vec::new(),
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

        // A click with Shift held extends what is selected as it begins.
        window.on_mouse_event({
            let state = self.selection.state.clone();
            move |event: &gpui::MouseDownEvent, phase, _, _| {
                if !phase.capture() || event.button != gpui::MouseButton::Left {
                    return;
                }
                let mut state = state.borrow_mut();
                if event.modifiers.shift && event.click_count == 1 {
                    if state.held.is_none() {
                        state.held = state.chosen;
                    }
                } else {
                    state.held = None;
                }
            }
        });

        // The lines were drawn with the selection as it was taken before
        // them. Where the list has scrolled in this draw it is another
        // now, and the window is drawn once more.
        if self.selection.adopt(window, cx) {
            window.on_next_frame(|window, _| window.refresh());
        }
    }
}
