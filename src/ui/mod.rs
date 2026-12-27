pub mod about;
pub mod catmgr;
pub mod customize;
pub mod fkeys;
pub mod input;
pub mod menu;
pub mod print;
pub mod render;
pub mod view;
pub mod viewmgr;

use ratatui::layout::Rect;

/// Compute a centered Rect of `width` × `height` inside `area`.
pub fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    let x = area.x + (area.width.saturating_sub(w)) / 2;
    let y = area.y + (area.height.saturating_sub(h)) / 2;
    Rect { x, y, width: w, height: h }
}

/// Return `selected` style when `active`, otherwise `normal`.
/// Used to compute dialog-label styles based on whether a field is active.
pub fn dlabel_style(active: bool, normal: ratatui::style::Style, selected: ratatui::style::Style) -> ratatui::style::Style {
    if active { selected } else { normal }
}

/// Pad `s` to width `w` with spaces, or truncate it to `w` chars.
pub use crate::text::pad_or_trunc;

/// Build a centered Yes/No button line for confirmation dialogs.
/// `inner_w` is the available inner width. `yes_active` selects which button is reversed.
pub fn yes_no_line(inner_w: usize, yes_active: bool, rev: ratatui::style::Style) -> ratatui::text::Line<'static> {
    let yes_label = "[ Yes ]";
    let no_label  = "[ No ]";
    let gap = inner_w.saturating_sub(yes_label.len() + no_label.len() + 6);
    let lpad = gap / 2;
    let yes_sty = if yes_active { rev } else { ratatui::style::Style::default() };
    let no_sty  = if yes_active { ratatui::style::Style::default() } else { rev };
    ratatui::text::Line::from(vec![
        ratatui::text::Span::raw(" ".repeat(lpad)),
        ratatui::text::Span::styled(yes_label, yes_sty),
        ratatui::text::Span::raw("      "),
        ratatui::text::Span::styled(no_label, no_sty),
    ])
}

/// Build the status line that runs along the bottom of every screen:
/// the file on the left, what is being looked at in the middle, the version on
/// the right, and a screen's own movement hints just before it.
///
/// A path too long for its share is elided from the front rather than the
/// back.  The end of a path says which file this is; the beginning only says
/// where it lives, and that is the part a reader can do without.
pub fn status_bar(
    width: u16,
    file_path: Option<&std::path::Path>,
    dirty: bool,
    centre: &str,
    hint: &str,
    dirty_style: ratatui::style::Style,
) -> ratatui::text::Line<'static> {
    use ratatui::text::{Line, Span};

    let w     = width as usize;
    // The name reads as part of the version it stands before -- `beeswax
    // v0.1.0` -- which is what it is for.  On the menu bar, where it used to
    // be, it stood alone at the far end and looked like a menu.
    let right = if hint.is_empty() {
        format!("beeswax v{} ", env!("CARGO_PKG_VERSION"))
    } else {
        format!("{}  beeswax v{} ", hint, env!("CARGO_PKG_VERSION"))
    };
    let prefix = " File: ";
    // The dirty marker is two characters either side of the path.
    let marker = if dirty { 4 } else { 0 };

    // What is left for the path once everything that cannot shrink has had its
    // share, with one space of gap on each side of the middle.
    let fixed  = prefix.chars().count() + marker + right.chars().count()
               + centre.chars().count() + 3;
    let budget = w.saturating_sub(fixed);
    let path   = file_path.map(|p| p.display().to_string()).unwrap_or_default();
    let path   = elide_front(&path, budget);

    let shown  = if dirty { format!("* {} *", path) } else { path };
    let left_w = prefix.chars().count() + shown.chars().count();

    // The middle sits in the middle of the whole line where there is room for
    // it there, and immediately after the file where there is not.
    let mid_x  = (w.saturating_sub(centre.chars().count())) / 2;
    // Two spaces at least, or a long path and the middle read as one string.
    let gap1   = mid_x.saturating_sub(left_w).max(if centre.is_empty() { 0 } else { 2 });
    let used   = left_w + gap1 + centre.chars().count();
    let gap2   = w.saturating_sub(used + right.chars().count());

    Line::from(vec![
        Span::raw(prefix),
        Span::styled(shown, if dirty { dirty_style } else { ratatui::style::Style::default() }),
        Span::raw(" ".repeat(gap1)),
        Span::raw(centre.to_string()),
        Span::raw(" ".repeat(gap2)),
        Span::raw(right),
    ])
}

/// `s` cut to `w` characters, keeping the end and marking the cut with an
/// ellipsis.  A `w` of nought or one leaves nothing worth showing.
fn elide_front(s: &str, w: usize) -> String {
    let n = s.chars().count();
    if n <= w {
        return s.to_string();
    }
    if w < 2 {
        return String::new();
    }
    let tail: String = s.chars().skip(n - (w - 1)).collect();
    format!("\u{2026}{}", tail)
}

/// Renders a scrollable text-entry field of fixed width, keeping the cursor always visible.
/// Returns spans filling exactly `field_w` columns: `cursor_sty` for the character under the
/// cursor, `text_sty` for all other characters (including trailing padding).
/// A typed setting's value: a caret while it is open for text, the whole value
/// reversed while it is merely the setting under the cursor.
///
/// A closed setting is *selected*, not being edited, so it should look like
/// every other selected setting in its box -- the value reversed end to end.
/// These fields used to show a caret parked at the end of the value whether or
/// not the text was open, which read as an edit already in progress in a box
/// that had not been asked for one.
///
/// An empty value still reverses one column, or the setting would vanish
/// exactly when the cursor was on it.
pub fn setting_value_spans(
    buf: &str,
    cursor: usize,
    scroll: usize,
    field_w: usize,
    editing: bool,
    rev: ratatui::style::Style,
) -> Vec<ratatui::text::Span<'static>> {
    if editing {
        return text_field_spans(buf, cursor, scroll, field_w,
                                ratatui::style::Style::default(), rev);
    }
    if field_w == 0 { return vec![]; }
    let shown: String = buf.chars().take(field_w).collect();
    let shown = if shown.is_empty() { " ".to_string() } else { shown };
    let pad = field_w.saturating_sub(shown.chars().count());
    let mut spans = vec![ratatui::text::Span::styled(shown, rev)];
    if pad > 0 {
        spans.push(ratatui::text::Span::raw(" ".repeat(pad)));
    }
    spans
}

pub fn text_field_spans(
    buf: &str,
    cursor: usize,
    scroll: usize,
    field_w: usize,
    text_sty: ratatui::style::Style,
    cursor_sty: ratatui::style::Style,
) -> Vec<ratatui::text::Span<'static>> {
    if field_w == 0 { return vec![]; }
    let chars: Vec<char> = buf.chars().collect();
    let cur   = cursor.min(chars.len());
    // Clamp stored scroll so cursor is always visible (lazy: window moves only as needed).
    let start = scroll.min(cur).max(cur.saturating_sub(field_w - 1));
    let visible: String = chars[start..].iter().take(field_w).collect();
    let cur_in_win = cur - start;
    let (left, hi, right) = cursor_split(&visible, cur_in_win);
    let used = left.chars().count() + 1 + right.chars().count();
    let pad  = field_w.saturating_sub(used);
    let mut spans = vec![
        ratatui::text::Span::styled(left,  text_sty),
        ratatui::text::Span::styled(hi,    cursor_sty),
        ratatui::text::Span::styled(right, text_sty),
    ];
    if pad > 0 {
        spans.push(ratatui::text::Span::styled(" ".repeat(pad), text_sty));
    }
    spans
}

/// Split `buffer` at char index `cursor` into (left, highlighted, right).
/// `highlighted` is the char at cursor, or a space when past the end,
/// so there is always a visible reversed cell.
pub fn cursor_split(buffer: &str, cursor: usize) -> (String, String, String) {
    let mut chars = buffer.chars();
    let left:  String = chars.by_ref().take(cursor).collect();
    let hi_ch          = chars.next();
    let right: String  = chars.collect();
    let hi = match hi_ch {
        Some(c) => c.to_string(),
        None    => " ".to_string(),
    };
    (left, hi, right)
}
