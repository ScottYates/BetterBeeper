//! The colours of the Electron app's stylesheet (`styles.css`, `:root` and
//! `:root[data-theme="light"]`).

/// A colour with its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl Rgba {
    pub const fn rgb(value: u32) -> Rgba {
        Rgba::with_alpha(value, 1.0)
    }

    pub const fn with_alpha(value: u32, a: f32) -> Rgba {
        Rgba {
            r: (value >> 16) as u8,
            g: (value >> 8) as u8,
            b: value as u8,
            a,
        }
    }

    /// The colour without its opacity, as the stylesheet writes it.
    pub fn hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Dark,
    Light,
}

/// The `theme` setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeSetting {
    System,
    Dark,
    Light,
}

impl ThemeSetting {
    /// Reads the setting. Anything that is not `light` or `system` is dark,
    /// as in the Electron app.
    pub fn from_setting(value: &str) -> ThemeSetting {
        match value {
            "light" => ThemeSetting::Light,
            "system" => ThemeSetting::System,
            _ => ThemeSetting::Dark,
        }
    }

    pub fn resolve(self, system_is_dark: bool) -> Appearance {
        match self {
            ThemeSetting::Light => Appearance::Light,
            ThemeSetting::Dark => Appearance::Dark,
            ThemeSetting::System if system_is_dark => Appearance::Dark,
            ThemeSetting::System => Appearance::Light,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub appearance: Appearance,
    pub bg: Rgba,
    pub bg_elev: Rgba,
    pub bg_elev_2: Rgba,
    pub bg_hover: Rgba,
    pub border: Rgba,
    pub border_soft: Rgba,
    pub text: Rgba,
    pub text_dim: Rgba,
    pub text_faint: Rgba,
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub accent_soft: Rgba,
    pub danger: Rgba,
    pub danger_soft: Rgba,
    pub success: Rgba,
    pub warn: Rgba,
    pub bubble_in: Rgba,
    pub bubble_out: Rgba,
    /// The text on an outgoing bubble.
    pub bubble_out_text: Rgba,
    pub radius: f32,
    pub radius_lg: f32,
    /// The text size setting: 1.0 is the default size.
    pub scale: f32,
    /// Less room around the rows of the chat list and the messages.
    pub compact: bool,
}

/// The text sizes the settings offer, as the Electron app lists them.
pub const TEXT_SCALES: [(f32, &str); 5] = [
    (0.9, "Small (90%)"),
    (1.0, "Default (100%)"),
    (1.15, "Large (115%)"),
    (1.3, "Larger (130%)"),
    (1.5, "Largest (150%)"),
];

/// The smallest and largest text size the window is drawn at, whatever the
/// settings file says.
pub const SCALE_LIMITS: (f32, f32) = (0.5, 3.0);

/// The `textScale` setting as a factor. Anything that is not a positive
/// number is the default size.
pub fn text_scale_from_setting(value: f64) -> f32 {
    if value.is_finite() && value > 0.0 {
        (value as f32).clamp(SCALE_LIMITS.0, SCALE_LIMITS.1)
    } else {
        1.0
    }
}

/// The label of a text size: one of the offered sizes, or `Custom (N%)`.
pub fn text_scale_label(scale: f32) -> String {
    TEXT_SCALES
        .iter()
        .find(|(value, _)| (value - scale).abs() < 0.001)
        .map(|(_, label)| (*label).to_owned())
        .unwrap_or_else(|| format!("Custom ({}%)", (scale * 100.0).round()))
}

/// The next offered size above or below `scale`, for zooming in and out.
pub fn text_scale_step(scale: f32, up: bool) -> f32 {
    let sizes = TEXT_SCALES.map(|(value, _)| value);
    let next = if up {
        sizes.iter().copied().find(|value| *value > scale + 0.001)
    } else {
        sizes
            .iter()
            .rev()
            .copied()
            .find(|value| *value < scale - 0.001)
    };
    next.unwrap_or(scale)
}

impl Tokens {
    /// The colours for an appearance, at a text size.
    pub fn new(appearance: Appearance, scale: f32) -> Tokens {
        Tokens {
            scale,
            ..Tokens::for_appearance(appearance)
        }
    }

    /// The same tokens with compact rows, or without.
    pub fn with_compact(mut self, compact: bool) -> Tokens {
        self.compact = compact;
        self
    }

    /// A length that is `roomy` as a rule and `tight` with compact rows.
    pub fn dense(&self, roomy: f32, tight: f32) -> f32 {
        if self.compact { tight } else { roomy }
    }

    /// A length that grows with the text size.
    pub fn scaled(&self, px: f32) -> f32 {
        px * self.scale
    }

    pub fn for_appearance(appearance: Appearance) -> Tokens {
        let dark = Tokens {
            appearance: Appearance::Dark,
            bg: Rgba::rgb(0x0d0d0f),
            bg_elev: Rgba::rgb(0x141417),
            bg_elev_2: Rgba::rgb(0x1c1c20),
            bg_hover: Rgba::rgb(0x232329),
            border: Rgba::rgb(0x2a2a30),
            border_soft: Rgba::rgb(0x212127),
            text: Rgba::rgb(0xececee),
            text_dim: Rgba::rgb(0x9b9ba4),
            text_faint: Rgba::rgb(0x6a6a74),
            accent: Rgba::rgb(0x0b6cf0),
            accent_hover: Rgba::rgb(0x2b82ff),
            accent_soft: Rgba::with_alpha(0x0b6cf0, 0.16),
            danger: Rgba::rgb(0xff5f56),
            danger_soft: Rgba::with_alpha(0xff5f56, 0.14),
            success: Rgba::rgb(0x3ecf8e),
            warn: Rgba::rgb(0xf5b445),
            bubble_in: Rgba::rgb(0x26262b),
            bubble_out: Rgba::rgb(0x0b6cf0),
            bubble_out_text: Rgba::rgb(0xffffff),
            radius: 10.0,
            radius_lg: 16.0,
            scale: 1.0,
            compact: false,
        };
        match appearance {
            Appearance::Dark => dark,
            Appearance::Light => Tokens {
                appearance: Appearance::Light,
                bg: Rgba::rgb(0xf4f6fa),
                bg_elev: Rgba::rgb(0xffffff),
                bg_elev_2: Rgba::rgb(0xf7f8fb),
                bg_hover: Rgba::rgb(0xeaeef5),
                border: Rgba::rgb(0xdde2ec),
                border_soft: Rgba::rgb(0xe8ecf3),
                text: Rgba::rgb(0x161a22),
                text_dim: Rgba::rgb(0x5b6472),
                text_faint: Rgba::rgb(0x8b95a5),
                accent: Rgba::rgb(0x2f6bff),
                accent_hover: Rgba::rgb(0x1f57e6),
                accent_soft: Rgba::with_alpha(0x2f6bff, 0.1),
                bubble_in: Rgba::rgb(0xffffff),
                bubble_out: Rgba::rgb(0xd9e5ff),
                bubble_out_text: Rgba::rgb(0x161a22),
                ..dark
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_tokens_are_the_electron_values() {
        let t = Tokens::for_appearance(Appearance::Dark);
        assert_eq!(t.bg.hex(), "#0d0d0f");
        assert_eq!(t.bg_elev.hex(), "#141417");
        assert_eq!(t.bg_elev_2.hex(), "#1c1c20");
        assert_eq!(t.bg_hover.hex(), "#232329");
        assert_eq!(t.border.hex(), "#2a2a30");
        assert_eq!(t.border_soft.hex(), "#212127");
        assert_eq!(t.text.hex(), "#ececee");
        assert_eq!(t.text_dim.hex(), "#9b9ba4");
        assert_eq!(t.text_faint.hex(), "#6a6a74");
        assert_eq!(t.accent.hex(), "#0b6cf0");
        assert_eq!(t.accent_hover.hex(), "#2b82ff");
        assert_eq!(t.bubble_in.hex(), "#26262b");
        assert_eq!(t.bubble_out.hex(), "#0b6cf0");
        assert_eq!(
            (t.accent_soft.hex(), t.accent_soft.a),
            ("#0b6cf0".to_owned(), 0.16)
        );
        assert_eq!(
            (t.danger_soft.hex(), t.danger_soft.a),
            ("#ff5f56".to_owned(), 0.14)
        );
        assert_eq!(t.success.hex(), "#3ecf8e");
        assert_eq!(t.warn.hex(), "#f5b445");
        assert_eq!(t.danger.hex(), "#ff5f56");
        assert_eq!((t.radius, t.radius_lg), (10.0, 16.0));
    }

    #[test]
    fn light_tokens_override_only_what_the_stylesheet_overrides() {
        let d = Tokens::for_appearance(Appearance::Dark);
        let l = Tokens::for_appearance(Appearance::Light);
        assert_eq!(l.bg.hex(), "#f4f6fa");
        assert_eq!(l.bg_elev.hex(), "#ffffff");
        assert_eq!(l.bg_elev_2.hex(), "#f7f8fb");
        assert_eq!(l.bg_hover.hex(), "#eaeef5");
        assert_eq!(l.border.hex(), "#dde2ec");
        assert_eq!(l.border_soft.hex(), "#e8ecf3");
        assert_eq!(l.text.hex(), "#161a22");
        assert_eq!(l.text_dim.hex(), "#5b6472");
        assert_eq!(l.text_faint.hex(), "#8b95a5");
        assert_eq!(l.accent.hex(), "#2f6bff");
        assert_eq!(l.accent_hover.hex(), "#1f57e6");
        assert_eq!(
            (l.accent_soft.hex(), l.accent_soft.a),
            ("#2f6bff".to_owned(), 0.1)
        );
        assert_eq!(l.bubble_in.hex(), "#ffffff");
        assert_eq!(l.bubble_out.hex(), "#d9e5ff");
        assert_eq!((l.danger, l.success, l.warn), (d.danger, d.success, d.warn));
        assert_eq!(l.danger_soft, d.danger_soft);
    }

    #[test]
    fn text_sizes_are_read_labelled_and_stepped() {
        assert_eq!(text_scale_from_setting(1.15), 1.15);
        assert_eq!(text_scale_from_setting(0.0), 1.0);
        assert_eq!(text_scale_from_setting(-2.0), 1.0);
        assert_eq!(text_scale_from_setting(f64::NAN), 1.0);
        assert_eq!(text_scale_from_setting(40.0), 3.0);
        assert_eq!(text_scale_from_setting(0.01), 0.5);
        assert_eq!(text_scale_label(1.0), "Default (100%)");
        assert_eq!(text_scale_label(1.5), "Largest (150%)");
        assert_eq!(text_scale_label(1.2), "Custom (120%)");
        assert_eq!(text_scale_step(1.0, true), 1.15);
        assert_eq!(text_scale_step(1.0, false), 0.9);
        assert_eq!(text_scale_step(1.5, true), 1.5);
        assert_eq!(text_scale_step(0.9, false), 0.9);
        assert_eq!(text_scale_step(1.2, true), 1.3);
        assert_eq!(text_scale_step(1.2, false), 1.15);
        let tight = Tokens::new(Appearance::Dark, 1.0).with_compact(true);
        assert_eq!((tight.dense(56., 44.), tight.scaled(10.)), (44., 10.));
        assert_eq!(Tokens::new(Appearance::Dark, 1.0).dense(56., 44.), 56.);
        let big = Tokens::new(Appearance::Dark, 1.5);
        assert_eq!(big.scaled(14.0), 21.0);
        assert_eq!(big.bg, Tokens::for_appearance(Appearance::Dark).bg);
        assert_eq!(Tokens::for_appearance(Appearance::Light).scale, 1.0);
    }

    #[test]
    fn the_theme_setting_is_read_as_the_electron_app_reads_it() {
        assert_eq!(ThemeSetting::from_setting("light"), ThemeSetting::Light);
        assert_eq!(ThemeSetting::from_setting("dark"), ThemeSetting::Dark);
        assert_eq!(ThemeSetting::from_setting("system"), ThemeSetting::System);
        assert_eq!(ThemeSetting::from_setting(""), ThemeSetting::Dark);
        assert_eq!(ThemeSetting::from_setting("solarized"), ThemeSetting::Dark);
        assert_eq!(ThemeSetting::System.resolve(true), Appearance::Dark);
        assert_eq!(ThemeSetting::System.resolve(false), Appearance::Light);
        assert_eq!(ThemeSetting::Light.resolve(true), Appearance::Light);
        assert_eq!(ThemeSetting::Dark.resolve(false), Appearance::Dark);
    }
}
