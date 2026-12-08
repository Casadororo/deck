//! Color themes: the 50 editor themes of cerne (shared by vitals, meridian and grove) plus the
//! terminal's own colors, turned into the colors deck draws with, and the picker that tries them.

use cerne::text::fold;
use cerne::themes::{Theme, blend, color};
use ratatui::style::{Color, Modifier, Style};

pub use cerne::themes::{THEMES, find, truecolor_from_env};

/// A theme's colors, ready to draw with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// `Color::Reset` for the terminal's own background.
    pub bg: Color,
    pub fg: Color,
    muted: Option<Color>,
    /// Panel titles and deck's name.
    pub title: Color,
    /// Keys, the picker frame and the selected row's marker.
    pub accent: Color,
    pub red: Color,
    pub yellow: Color,
    pub green: Color,
    pub cyan: Color,
    pub blue: Color,
    pub purple: Color,
    /// Background of the selected row.
    pub selection: Color,
    /// Background of what floats over the screen, as a select's list: lighter than the screen,
    /// darker than the selected row.
    pub raised: Color,
}

impl Palette {
    /// Secondary text: the theme's comment color, or dimmed text in the terminal's colors.
    pub fn muted(&self) -> Style {
        match self.muted {
            Some(color) => Style::new().fg(color),
            None => Style::new().add_modifier(Modifier::DIM),
        }
    }

    /// Colors for the whole screen.
    pub fn base(&self) -> Style {
        Style::new().fg(self.fg).bg(self.bg)
    }
}

/// With `truecolor` off, colors come from the 256-color palette.
pub fn palette(theme: &Theme, truecolor: bool) -> Palette {
    let Some(colors) = theme.colors else {
        return Palette {
            bg: Color::Reset,
            fg: Color::Reset,
            muted: None,
            title: Color::Cyan,
            accent: Color::Cyan,
            red: Color::Red,
            yellow: Color::Yellow,
            green: Color::Green,
            cyan: Color::Cyan,
            blue: Color::Blue,
            purple: Color::Magenta,
            selection: Color::Indexed(236),
            raised: Color::Indexed(235),
        };
    };
    let rgb = |value: u32| color(value, truecolor);
    Palette {
        bg: rgb(colors.bg),
        fg: rgb(colors.fg),
        muted: Some(rgb(colors.comment)),
        title: rgb(colors.slot(theme.primary)),
        accent: rgb(colors.slot(theme.accent)),
        red: rgb(colors.red),
        yellow: rgb(colors.yellow),
        green: rgb(colors.green),
        cyan: rgb(colors.cyan),
        blue: rgb(colors.blue),
        purple: rgb(colors.purple),
        // A shade a quarter of the way from the background to the comments.
        selection: rgb(blend(colors.bg, colors.comment, 0.25)),
        raised: rgb(blend(colors.bg, colors.comment, 0.12)),
    }
}

/// The theme list. Moving through it shows each theme at once; Esc goes back to the one in use
/// before.
pub struct Picker {
    pub query: String,
    /// Indices into `THEMES` whose names contain the query.
    pub matches: Vec<usize>,
    pub selected: usize,
    pub original: usize,
}

impl Picker {
    pub fn new(current: usize) -> Self {
        Self {
            query: String::new(),
            matches: (0..THEMES.len()).collect(),
            selected: current,
            original: current,
        }
    }

    pub fn filter(&mut self) {
        let wanted = fold(&self.query);
        self.matches = (0..THEMES.len())
            .filter(|&index| fold(THEMES[index].name).contains(&wanted))
            .collect();
        self.selected = 0;
    }

    pub fn current(&self) -> Option<usize> {
        self.matches.get(self.selected).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_come_from_the_theme_or_the_256_palette() {
        let tokyo = &THEMES[find("Tokyo Night").unwrap()];
        let colors = palette(tokyo, true);
        assert_eq!(colors.bg, Color::Rgb(0x1a, 0x1b, 0x26));
        assert_eq!(colors.title, Color::Rgb(0x7a, 0xa2, 0xf7));
        // A quarter of the way from #1a1b26 to #565f89.
        assert_eq!(colors.selection, Color::Rgb(0x29, 0x2c, 0x3f));
        assert_eq!(palette(tokyo, false).bg, Color::Indexed(234));
        assert_eq!(palette(&THEMES[0], true).bg, Color::Reset);
    }

    #[test]
    fn the_picker_filters_by_part_of_the_name() {
        let mut picker = Picker::new(0);
        picker.query = "rose".into();
        picker.filter();
        let names: Vec<&str> = picker
            .matches
            .iter()
            .map(|&index| THEMES[index].name)
            .collect();
        assert_eq!(names, ["Rosé Pine", "Rosé Pine Moon", "Rosé Pine Dawn"]);
        assert_eq!(
            picker.current().map(|index| THEMES[index].name),
            Some("Rosé Pine")
        );
    }
}
