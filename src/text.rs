//! Text helpers shared by everything that lays characters out in a grid.
//!
//! The screen and the printed page differ in width and in nothing else that
//! matters here, so they wrap and pad the same way.  `word_wrap_lines` was
//! private to the view renderer until the printer needed it, and duplicating a
//! wrap algorithm is how two of them come to disagree.

/// Pad `s` with spaces, or cut it, to exactly `w` chars.
pub fn pad_or_trunc(s: &str, w: usize) -> String {
    let len = s.chars().count();
    if len >= w {
        s.chars().take(w).collect()
    } else {
        format!("{}{}", s, " ".repeat(w - len))
    }
}

/// Word-wrap `text` to lines of at most `width` chars, tracking char offsets.
/// Breaks at the last space within each line; hard-breaks words longer than `width`.
/// Returns `(lines, starts)` where `starts[i]` is the char index in `text` where line i begins.
/// Always returns at least one element.
pub fn word_wrap_lines(text: &str, width: usize) -> (Vec<String>, Vec<usize>) {
    if width == 0 { return (vec![String::new()], vec![0]); }
    let chars: Vec<char> = text.chars().collect();
    let total = chars.len();
    let mut lines:  Vec<String> = Vec::new();
    let mut starts: Vec<usize>  = Vec::new();
    let mut pos = 0usize; // char index into chars
    while pos < total {
        // Skip leading spaces (only on lines after the first)
        if !lines.is_empty() {
            while pos < total && chars[pos] == ' ' { pos += 1; }
            if pos >= total { break; }
        }
        let line_start = pos;
        // Find the furthest break point within [pos, pos+width)
        let end = (pos + width).min(total);
        // Look for last space in [pos, end)
        let last_space = chars[pos..end].iter().rposition(|&c| c == ' ');
        let break_at = if end == total {
            // Reached end of text — take everything
            end
        } else if let Some(sp) = last_space {
            pos + sp
        } else {
            // No space found → hard break
            end
        };
        let line: String = chars[pos..break_at].iter().collect();
        // Trim trailing spaces except on the last segment, where trailing spaces
        // are intentionally typed by the user and must be preserved for cursor rendering.
        let is_last = break_at == total;
        let line = if is_last { line } else { line.trim_end_matches(' ').to_string() };
        lines.push(line);
        starts.push(line_start);
        pos = break_at;
    }
    if lines.is_empty() {
        lines.push(String::new());
        starts.push(0);
    }
    (lines, starts)
}
