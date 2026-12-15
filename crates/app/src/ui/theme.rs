//! The theme tokens as the views read them.

use gpui::{App, Global, Hsla, px};
use gpui_component::{Theme, ThemeMode};

use crate::model::theme::{Appearance, Rgba, Tokens};

struct Current(Tokens);

impl Global for Current {}

/// A token as a GPUI colour.
pub fn color(value: Rgba) -> Hsla {
    Hsla::from(gpui::Rgba {
        r: f32::from(value.r) / 255.0,
        g: f32::from(value.g) / 255.0,
        b: f32::from(value.b) / 255.0,
        a: value.a,
    })
}

/// Makes `tokens` the colours of every window, and gives the component
/// library the same colours so its buttons and inputs match.
pub fn apply(tokens: &Tokens, cx: &mut App) {
    let mode = match tokens.appearance {
        Appearance::Dark => ThemeMode::Dark,
        Appearance::Light => ThemeMode::Light,
    };
    Theme::change(mode, None, cx);
    let theme = Theme::global_mut(cx);
    theme.background = color(tokens.bg);
    theme.foreground = color(tokens.text);
    theme.border = color(tokens.border);
    theme.input = color(tokens.border);
    theme.ring = color(tokens.accent);
    theme.primary = color(tokens.accent);
    theme.primary_hover = color(tokens.accent_hover);
    theme.primary_foreground = color(Rgba::rgb(0xffffff));
    theme.muted = color(tokens.bg_elev_2);
    theme.muted_foreground = color(tokens.text_dim);
    theme.secondary = color(tokens.bg_elev_2);
    theme.popover = color(tokens.bg_elev);
    theme.radius = px(tokens.radius);
    theme.radius_lg = px(tokens.radius_lg);
    cx.set_global(Current(*tokens));
    cx.refresh_windows();
}

/// Works the theme out from the settings and the system's appearance, and
/// applies it when it differs from the one in use. `force` applies it even
/// then: the component library sets its own colours again when a window
/// reports its appearance, and they have to be put back.
pub fn sync(settings: &bb_core::settings::Settings, force: bool, cx: &mut App) {
    use crate::model::theme::{ThemeSetting, text_scale_from_setting};
    let dark = !matches!(
        cx.window_appearance(),
        gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
    );
    let appearance = ThemeSetting::from_setting(&settings.theme).resolve(dark);
    let wanted = Tokens::new(appearance, text_scale_from_setting(settings.text_scale))
        .with_compact(settings.compact_density);
    if force
        || cx
            .try_global::<Current>()
            .is_none_or(|current| current.0 != wanted)
    {
        apply(&wanted, cx);
    }
}

/// The colours in use. Dark until `apply` has been called.
pub fn tokens(cx: &App) -> Tokens {
    cx.try_global::<Current>()
        .map(|current| current.0)
        .unwrap_or_else(|| Tokens::for_appearance(Appearance::Dark))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn applying_tokens_changes_what_views_and_library_components_read(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            assert_eq!(tokens(cx).appearance, Appearance::Dark);
            let light = Tokens::for_appearance(Appearance::Light);
            apply(&light, cx);
            assert_eq!(tokens(cx), light);
            assert_eq!(Theme::global(cx).background, color(light.bg));
            assert_eq!(Theme::global(cx).primary, color(light.accent));
            assert!(!Theme::global(cx).mode.is_dark());
        });
    }
}
