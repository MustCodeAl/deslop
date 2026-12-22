//! Terminal-native ANSI styling using standard 16-color SGR codes.
//!
//! Uses only standard ANSI palette codes (never hardcoded RGB/hex values) so colors
//! naturally inherit the user's terminal theme (light or dark). Automatically respects
//! `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE`, `FORCE_COLOR`, `TERM=dumb`, and TTY detection.

use std::io::IsTerminal;

/// Standard terminal-native ANSI emphasis/color tones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Bold,
    Dim,
    Red,
    RedBold,
    Green,
    GreenBold,
    Yellow,
    YellowBold,
    Blue,
    BlueBold,
    Magenta,
    MagentaBold,
    Cyan,
    CyanBold,
}

impl Tone {
    const fn sgr_code(self) -> &'static str {
        match self {
            Self::Bold => "1",
            Self::Dim => "2",
            Self::Red => "31",
            Self::RedBold => "1;31",
            Self::Green => "32",
            Self::GreenBold => "1;32",
            Self::Yellow => "33",
            Self::YellowBold => "1;33",
            Self::Blue => "34",
            Self::BlueBold => "1;34",
            Self::Magenta => "35",
            Self::MagentaBold => "1;35",
            Self::Cyan => "36",
            Self::CyanBold => "1;36",
        }
    }
}

/// Lightweight ANSI styling helper bound to a stream's color capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    enabled: bool,
}

impl Style {
    /// Detects whether stdout should emit standard ANSI styling.
    #[must_use]
    pub fn stdout() -> Self {
        let stream = if std::io::stdout().is_terminal() {
            StreamKind::Tty
        } else {
            StreamKind::Pipe
        };
        Self {
            enabled: should_color(stream),
        }
    }

    /// Always disables ANSI styling (for non-interactive or machine-parsed output).
    #[must_use]
    pub const fn plain() -> Self {
        Self { enabled: false }
    }

    /// Always enables ANSI styling (useful for tests).
    #[must_use]
    pub const fn colored() -> Self {
        Self { enabled: true }
    }

    /// Wraps `text` with a standard 16-color SGR tone when styling is enabled.
    #[must_use]
    pub fn paint(self, tone: Tone, text: &str) -> String {
        if self.enabled {
            format!("\x1b[{}m{text}\x1b[0m", tone.sgr_code())
        } else {
            text.to_string()
        }
    }

    /// Renders a clean section heading with a subtle horizontal rule when colored.
    #[must_use]
    pub fn section(self, title: &str) -> String {
        if self.enabled {
            format!(
                "{}\n{}\n",
                self.paint(Tone::Bold, title),
                self.paint(Tone::Dim, &"─".repeat(title.len().max(24)))
            )
        } else {
            format!("=== {title} ===\n")
        }
    }
}

#[derive(Clone, Copy)]
enum StreamKind {
    Tty,
    Pipe,
}

fn should_color(stream: StreamKind) -> bool {
    if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    if std::env::var("CLICOLOR").ok().as_deref() == Some("0") {
        return false;
    }
    if std::env::var("TERM").ok().as_deref() == Some("dumb") {
        return false;
    }
    if std::env::var("CLICOLOR_FORCE")
        .ok()
        .is_some_and(|v| !v.is_empty() && v != "0")
        || std::env::var("FORCE_COLOR")
            .ok()
            .is_some_and(|v| !v.is_empty() && v != "0")
    {
        return true;
    }
    matches!(stream, StreamKind::Tty)
}

#[cfg(test)]
mod tests {
    use super::{Style, Tone};

    #[test]
    fn plain_style_never_emits_escape_codes() {
        let s = Style::plain();
        assert_eq!(s.paint(Tone::Bold, "hello"), "hello");
        assert_eq!(s.paint(Tone::RedBold, "FAIL"), "FAIL");
        assert_eq!(s.paint(Tone::GreenBold, "PASS"), "PASS");
        assert_eq!(s.section("Gate"), "=== Gate ===\n");
    }

    #[test]
    fn colored_style_uses_standard_16_color_ansi() {
        let s = Style::colored();
        assert_eq!(s.paint(Tone::RedBold, "FAIL"), "\x1b[1;31mFAIL\x1b[0m");
        assert_eq!(s.paint(Tone::GreenBold, "PASS"), "\x1b[1;32mPASS\x1b[0m");
        assert_eq!(
            s.paint(Tone::Cyan, "src/lib.rs:1"),
            "\x1b[36msrc/lib.rs:1\x1b[0m"
        );
        assert!(s.section("Gate").contains("\x1b[1mGate\x1b[0m"));
    }
}
