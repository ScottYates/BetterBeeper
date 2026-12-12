//! The screen shown until the app is signed in to Beeper Desktop.
//! Laid out after `#connect-screen` in the Electron app's `index.html`.

use gpui::StatefulInteractiveElement;
use gpui::{
    AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, Styled, Window, div, px,
};
use gpui_component::Disableable;
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputState};

use crate::PRODUCT;
use crate::store::session::{Busy, PillState, Session};
use crate::ui::theme::{color, tokens};

/// Where the token is kept, in words that are true on this system.
const TOKEN_STORAGE: &str = if cfg!(windows) {
    "It is stored encrypted for your Windows account."
} else {
    "It is stored in a file only you can read."
};

pub struct ConnectScreen {
    session: Entity<Session>,
    token: Entity<InputState>,
    manual_open: bool,
    help_open: bool,
}

impl ConnectScreen {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let token = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("paste your Beeper access token")
                .masked(true)
        });
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        ConnectScreen {
            session,
            token,
            manual_open: false,
            help_open: false,
        }
    }

    pub fn manual_open(&self) -> bool {
        self.manual_open
    }

    /// Shows or hides the token box. Opening it puts the cursor in it.
    pub fn toggle_manual(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.manual_open = !self.manual_open;
        if self.manual_open {
            self.token.update(cx, |token, cx| token.focus(window, cx));
        }
        cx.notify();
    }

    /// Signs in with what is in the token box. The box is emptied once the
    /// token has been accepted.
    pub fn submit_token(&mut self, cx: &mut Context<Self>) {
        let token = self.token.read(cx).value().to_string();
        self.session
            .update(cx, |session, cx| session.connect_with_token(token, cx));
    }

    pub fn connect_label(busy: Busy) -> &'static str {
        match busy {
            Busy::Approval => "Waiting for approval in Beeper\u{2026}",
            _ => "Connect to Beeper",
        }
    }

    pub fn token_label(busy: Busy) -> &'static str {
        match busy {
            Busy::Token => "Verifying\u{2026}",
            _ => "Use this token",
        }
    }
}

impl Render for ConnectScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let session = self.session.read(cx);
        let (pill, busy) = (session.pill().clone(), session.busy());
        let error = session.connect_error().map(str::to_owned);
        let dot = match pill.state {
            PillState::Ok => t.success,
            PillState::Bad => t.danger,
            PillState::Busy => t.warn,
            PillState::Unknown => t.text_faint,
        };

        let brand = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .size(px(44.))
                    .rounded(px(12.))
                    .bg(color(t.accent))
                    .text_color(gpui::white())
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child("B"),
            )
            .child(
                div()
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(PRODUCT),
                    )
                    .child(
                        div()
                            .text_color(color(t.text_dim))
                            .child("A native client for your local Beeper Desktop."),
                    ),
            );

        let status = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .rounded(px(999.))
            .bg(color(t.bg_elev_2))
            .border_1()
            .border_color(color(t.border))
            .child(div().size(px(8.)).rounded(px(4.)).bg(color(dot)))
            .child(div().text_size(px(13.)).child(pill.label));

        let actions = div()
            .flex()
            .gap_2()
            .child(
                Button::new("connect")
                    .primary()
                    .label(Self::connect_label(busy))
                    .disabled(busy != Busy::No)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.session.update(cx, |session, cx| session.connect(cx));
                    })),
            )
            .child(
                Button::new("manual-toggle")
                    .ghost()
                    .label("Use a token instead")
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_manual(window, cx))),
            );

        let manual = self.manual_open.then(|| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().font_weight(FontWeight::MEDIUM).child("Access token"))
                .child(div().text_size(px(13.)).text_color(color(t.text_dim)).child(format!(
                    "In Beeper: Settings \u{2192} Integrations \u{2192} Approved connections \u{2192} +. \
                     Create a token, then paste it here. {TOKEN_STORAGE}"
                )))
                .child(Input::new(&self.token))
                .child(
                    div().flex().child(
                        Button::new("manual")
                            .primary()
                            .label(Self::token_label(busy))
                            .disabled(busy != Busy::No)
                            .on_click(cx.listener(|this, _, _, cx| this.submit_token(cx))),
                    ),
                )
        });

        let help = div()
            .flex()
            .flex_col()
            .gap_1()
            .text_size(px(13.))
            .text_color(color(t.text_dim))
            .child(
                div()
                    .id("connect-help")
                    .cursor_pointer()
                    .child(if self.help_open {
                        "\u{25BE} Having trouble?"
                    } else {
                        "\u{25B8} Having trouble?"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.help_open = !this.help_open;
                        cx.notify();
                    })),
            )
            .children(self.help_open.then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .pl_3()
                    .child("\u{2022} Make sure Beeper Desktop is running on this computer.")
                    .child(
                        "\u{2022} Enable it in Beeper \u{2192} Settings \u{2192} Integrations \u{2192} Desktop API, \
                         then restart Beeper.",
                    )
                    .child("\u{2022} The API listens on http://localhost:23373 by default.")
                    .child(
                        div()
                            .id("api-docs")
                            .cursor_pointer()
                            .text_color(color(t.accent))
                            .child("\u{2022} Read the API docs")
                            .on_click(|_, _, cx| cx.open_url("https://developers.beeper.com/desktop-api/")),
                    )
            }));

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(color(t.bg))
            .text_color(color(t.text))
            .child(
                div()
                    .w(px(460.))
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .rounded(px(t.radius_lg))
                    .bg(color(t.bg_elev))
                    .border_1()
                    .border_color(color(t.border))
                    .child(brand)
                    .child(div().flex().child(status))
                    .children(error.map(|message| {
                        div()
                            .px_3()
                            .py_2()
                            .rounded(px(t.radius))
                            .bg(color(t.danger_soft))
                            .text_color(color(t.danger))
                            .child(message)
                    }))
                    .child(actions)
                    .children(manual)
                    .child(help),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::store::session::Phase;
    use crate::store::testing::{Fixture, until};

    #[gpui::test]
    fn the_token_box_is_hidden_until_asked_for(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let window = cx.add_window(|window, cx| ConnectScreen::new(session.clone(), window, cx));
        cx.run_until_parked();
        assert!(
            !window
                .read_with(cx, |screen, _| screen.manual_open())
                .unwrap()
        );
        window
            .update(cx, |screen, window, cx| screen.toggle_manual(window, cx))
            .unwrap();
        cx.run_until_parked();
        assert!(
            window
                .read_with(cx, |screen, _| screen.manual_open())
                .unwrap()
        );
    }

    #[gpui::test]
    fn the_token_in_the_box_signs_in(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let window = cx.add_window(|window, cx| ConnectScreen::new(session.clone(), window, cx));
        let token = f.fake.token();
        window
            .update(cx, |screen, window, cx| {
                screen
                    .token
                    .update(cx, |input, cx| input.set_value(token, window, cx));
                screen.submit_token(cx);
            })
            .unwrap();
        until(cx, &session, |s| s.phase() == Phase::Main);
    }

    #[test]
    fn the_buttons_say_what_is_being_waited_for() {
        assert_eq!(ConnectScreen::connect_label(Busy::No), "Connect to Beeper");
        assert_eq!(
            ConnectScreen::connect_label(Busy::Approval),
            "Waiting for approval in Beeper\u{2026}"
        );
        assert_eq!(ConnectScreen::token_label(Busy::No), "Use this token");
        assert_eq!(ConnectScreen::token_label(Busy::Token), "Verifying\u{2026}");
    }
}
