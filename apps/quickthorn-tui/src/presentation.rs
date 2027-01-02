//! Bounded terminal text. Ratatui performs the grapheme/cell clipping.
use quickthorn_api::TimeFormat;
use ratatui::{buffer::Buffer, layout::Rect, style::Style, text::Line};

pub(crate) fn width(text: &str) -> usize {
    Line::from(text).width()
}

pub(crate) fn escape(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            if c.is_control() {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

fn prefix(text: &str, cells: usize) -> String {
    let cells = u16::try_from(cells).unwrap_or(u16::MAX);
    if cells == 0 {
        return String::new();
    }
    let mut buffer = Buffer::empty(Rect::new(0, 0, cells, 1));
    let (end, _) = buffer.set_stringn(0, 0, text, usize::from(cells), Style::default());
    let mut out = String::new();
    let mut x = 0;
    while x < end {
        let symbol = buffer[(x, 0)].symbol();
        out.push_str(symbol);
        x += u16::try_from(width(symbol).max(1)).unwrap_or(1);
    }
    out
}

pub(crate) fn wrap(text: &str, cells: usize) -> Vec<String> {
    if cells == 0 {
        return Vec::new();
    }
    let text = escape(text);
    let source = Line::from(text.as_str());
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for grapheme in source.styled_graphemes(Style::default()) {
        let grapheme_width = width(grapheme.symbol);
        if !line.is_empty() && used + grapheme_width > cells {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        // Preserve source graphemes, including standalone zero-width ones.
        // Buffer output bytes are not an index into the source string.
        line.push_str(grapheme.symbol);
        used += grapheme_width;
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

pub(crate) fn clip(text: &str, cells: usize, suffix: &str) -> String {
    let text = escape(text);
    if width(&text) <= cells {
        return text;
    }
    let suffix = escape(suffix);
    let suffix = prefix(&suffix, cells.saturating_sub(3));
    if cells < 3 {
        return prefix(&text, cells);
    }
    format!("{}...{suffix}", prefix(&text, cells - 3 - width(&suffix)))
}

/// Inspect by display cells, never starting inside a combining or wide grapheme.
pub(crate) fn pan(text: &str, cells: usize) -> String {
    let text = escape(text);
    let line = Line::from(text.as_str());
    let mut skipped = 0;
    line.styled_graphemes(Style::default())
        .filter_map(|grapheme| {
            if skipped < cells {
                skipped += width(grapheme.symbol);
                None
            } else {
                Some(grapheme.symbol)
            }
        })
        .collect()
}

pub(crate) fn padded(text: &str, cells: usize, right: bool) -> String {
    let text = clip(text, cells, "");
    let padding = " ".repeat(cells.saturating_sub(width(&text)));
    if right {
        format!("{padding}{text}")
    } else {
        format!("{text}{padding}")
    }
}

pub(crate) struct Columns {
    pub name: usize,
    pub extended: bool,
    pub size: bool,
    pub size_width: usize,
    pub usage_bar: bool,
    pub git_width: usize,
    pub vcs_label: &'static str,
    pub git_position: quickthorn_api::VcsBadgePosition,
    /// Column-set cell (Dimensions / Attr); 0 when the set adds none.
    pub extra_width: usize,
    pub extra_label: &'static str,
}

impl Columns {
    pub fn for_usage(cells: u16, usage_active: bool) -> Self {
        let extended = cells >= 56;
        let size = cells >= 40;
        let usage_bar = usage_active && cells >= 72;
        let size_width = if usage_bar { 20 } else { 9 };
        let extra_size = size_width - 9;
        Self {
            name: usize::from(cells).saturating_sub(
                3 + if extended {
                    29 + extra_size
                } else if size {
                    10 + extra_size
                } else {
                    0
                },
            ),
            extended,
            size,
            size_width,
            usage_bar,
            git_width: 0,
            vcs_label: "Git",
            git_position: quickthorn_api::VcsBadgePosition::Right,
            extra_width: 0,
            extra_label: "",
        }
    }

    /// Room for one column-set cell, taken from Name like the VCS badge.
    pub fn with_extra(mut self, label: &'static str) -> Self {
        if self.name >= 24 {
            self.extra_width = 11;
            self.extra_label = label;
            self.name -= self.extra_width + 1;
        }
        self
    }

    pub fn with_git(mut self, position: quickthorn_api::VcsBadgePosition) -> Self {
        // Keep enough room for names when metadata columns are present.
        if self.name >= 24 {
            self.git_width = 5;
            self.git_position = position;
            self.name -= self.git_width + 1;
        }
        self
    }

    pub fn header(&self) -> String {
        let mut text = String::from("   ");
        if self.git_width > 0 && self.git_position == quickthorn_api::VcsBadgePosition::Left {
            text.push_str(&format!(
                "{} ",
                padded(self.vcs_label, self.git_width, false)
            ));
        }
        text.push_str(&padded("Name", self.name, false));
        if self.extended {
            text.push_str(&format!(" {}", padded("Ext", 7, false)));
        }
        if self.size {
            text.push_str(&format!(" {}", padded("Size", self.size_width, true)));
        }
        if self.extended {
            text.push_str(" Modified  ");
        }
        if self.extra_width > 0 {
            text.push_str(&format!(
                " {}",
                padded(self.extra_label, self.extra_width, false)
            ));
        }
        if self.git_width > 0 && self.git_position == quickthorn_api::VcsBadgePosition::Right {
            text.push_str(&format!(
                " {}",
                padded(self.vcs_label, self.git_width, false)
            ));
        }
        text
    }
}

thread_local! {
    // The chosen formats, set wherever the app reads the settings. Dates are drawn by
    // plain helpers in many modules, all on the thread that draws the screen.
    static DATE_FORMAT: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    static TIME_FORMAT: std::cell::Cell<TimeFormat> = const { std::cell::Cell::new(TimeFormat::Hours24) };
}

pub(crate) fn set_date_time_formats(ui: &quickthorn_api::UiSettingsSnapshot) {
    DATE_FORMAT.with(|format| {
        if *format.borrow() != ui.date_format {
            format.replace(ui.date_format.clone());
        }
    });
    TIME_FORMAT.set(ui.time_format);
}

/// `pattern` is a stored `ui.date_format`; `standard` is the terminal's own look.
pub(crate) fn date_in(pattern: &str, year: i64, month: i64, day: i64) -> String {
    let pattern = if pattern.contains("DD") {
        pattern
    } else {
        "YYYY-MM-DD"
    };
    pattern
        .replace("YYYY", &format!("{year:04}"))
        .replace("YY", &format!("{:02}", year.rem_euclid(100)))
        .replace("MM", &format!("{month:02}"))
        .replace("DD", &format!("{day:02}"))
}

/// A time of day on the chosen clock.
pub(crate) fn time_of_day(seconds: i64, with_seconds: bool) -> String {
    let seconds = seconds.rem_euclid(86_400);
    let (hour, minute) = (seconds / 3_600, seconds % 3_600 / 60);
    let tail = if with_seconds {
        format!("{minute:02}:{:02}", seconds % 60)
    } else {
        format!("{minute:02}")
    };
    match TIME_FORMAT.get() {
        TimeFormat::Hours24 => format!("{hour:02}:{tail}"),
        TimeFormat::Hours12 => format!(
            "{:02}:{tail} {}",
            (hour + 11) % 12 + 1,
            if hour < 12 { "AM" } else { "PM" }
        ),
    }
}

/// Columns a date with hours and minutes needs at most.
pub(crate) fn date_time_width() -> usize {
    match TIME_FORMAT.get() {
        TimeFormat::Hours24 => 16,
        TimeFormat::Hours12 => 19,
    }
}

/// A stored UTC timestamp (`2026-09-06T13:02:05Z`); anything else is shown as it is.
pub(crate) fn stored_time(value: &str) -> String {
    let number = |range| {
        value
            .get(range)
            .and_then(|part: &str| part.parse::<i64>().ok())
    };
    match (
        number(0..4),
        number(5..7),
        number(8..10),
        number(11..13),
        number(14..16),
    ) {
        (Some(year), Some(month), Some(day), Some(hour), Some(minute)) if value.ends_with('Z') => {
            let date = DATE_FORMAT.with(|format| date_in(&format.borrow(), year, month, day));
            let time = time_of_day(hour * 3_600 + minute * 60, false);
            format!("{date} {time} UTC")
        }
        _ => value.to_owned(),
    }
}

pub(crate) fn modified(seconds: Option<i64>) -> String {
    let Some(seconds) = seconds else {
        return "-".into();
    };
    // Gregorian civil date from Unix days, including pre-epoch timestamps.
    let days = seconds.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let day = days - era * 146_097;
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let doy = day - (365 * year + year / 4 - year / 100);
    let month = (5 * doy + 2) / 153;
    let date = doy - (153 * month + 2) / 5 + 1;
    let month = month + if month < 10 { 3 } else { -9 };
    let year = year + era * 400 + i64::from(month <= 2);
    if !(0..=9999).contains(&year) {
        return "-".into();
    }
    DATE_FORMAT.with(|format| date_in(&format.borrow(), year, month, date))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_times_follow_the_chosen_formats() {
        let afternoon = 1_788_699_725; // 2026-09-06 13:02:05 UTC
        for (pattern, shown) in [
            ("standard", "2026-09-06"),
            ("DD.MM.YYYY", "06.09.2026"),
            ("MM/DD/YY", "09/06/26"),
            ("YYYY-MM-DD", "2026-09-06"),
        ] {
            DATE_FORMAT.with(|format| format.replace(pattern.into()));
            assert_eq!(modified(Some(afternoon)), shown);
        }
        assert_eq!(time_of_day(afternoon, true), "13:02:05");
        TIME_FORMAT.set(TimeFormat::Hours12);
        assert_eq!(time_of_day(afternoon, true), "01:02:05 PM");
        assert_eq!(
            stored_time("2026-09-06T13:02:05Z"),
            "2026-09-06 01:02 PM UTC"
        );
        assert_eq!(stored_time("soon"), "soon");
        assert_eq!(time_of_day(0, false), "12:00 AM");
        assert_eq!(time_of_day(43_200, false), "12:00 PM");
        assert_eq!(date_time_width(), "2026-09-06 12:00 PM".len());
    }

    #[test]
    fn pane_details_wrap_preserves_zero_width_graphemes_without_utf8_slicing() {
        for text in ["a\u{200b}b", "\u{200b}a", "a\u{200b}", "\u{200b}"] {
            let lines = wrap(text, 2);
            assert_eq!(lines.concat(), text, "full source must survive: {text:?}");
            assert!(lines.iter().all(|line| width(line) <= 2));
        }
    }

    #[test]
    fn pane_details_wrap_keeps_cjk_combining_emoji_and_escaped_controls() {
        for text in [
            "甲乙.txt",
            "cafe\u{301}.txt",
            "👩‍💻-name.txt",
            "long\tname\n.txt",
        ] {
            for cells in [2, 3, 8] {
                let lines = wrap(text, cells);
                assert_eq!(lines.concat(), escape(text));
                assert!(
                    lines.iter().all(|line| width(line) <= cells),
                    "{text:?} at {cells}: {lines:?}"
                );
            }
        }
    }
}
