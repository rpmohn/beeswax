//! The About box: what beeswax is, where it lives, and which version this is.

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use crate::app::App;
use super::centered_rect;

const WEBSITE: &str = "https://waxandwane.org/beeswax/";
const GITHUB:  &str = "https://github.com/rpmohn/beeswax";

/// The two labelled links, kept together so the box can line their values up
/// without the width being written down anywhere twice.
const LINKS: [(&str, &str); 2] = [("Website", WEBSITE), ("GitHub", GITHUB)];

/// What beeswax is, in the fewest lines that say it.
const BLURB: [&str; 2] = [
    "A terminal personal information manager, after",
    "Lotus Agenda: items, categories and views.",
];

pub fn render_overlay(frame: &mut Frame, app: &App, area: Rect) {
    if !app.about_open {
        return;
    }

    let version   = format!("Version {}", env!("CARGO_PKG_VERSION"));
    let label_w   = LINKS.iter().map(|(l, _)| l.chars().count()).max().unwrap_or(0);
    let link_rows: Vec<String> = LINKS.iter()
        .map(|(label, url)| format!("{:<w$}  {}", label, url, w = label_w))
        .collect();

    // Wide enough for the longest thing in it, and no wider.  The links are
    // the longest by some way, so the box is really the GitHub URL plus room
    // to breathe.
    let widest = BLURB.iter().map(|s| s.chars().count())
        .chain(link_rows.iter().map(|s| s.chars().count()))
        .max().unwrap_or(0);
    let w = (widest + 6).clamp(34, area.width.saturating_sub(2) as usize) as u16;
    // Blank, tagline, blank, the blurb, blank, the links, blank, the version,
    // and the two border rows: six fixed rows plus two borders around the two
    // blocks that can change length.
    let h = (BLURB.len() + LINKS.len() + 8) as u16;
    let dlg = centered_rect(w, h, area);

    frame.render_widget(Clear, dlg);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title_top(Line::from(" About beeswax ").alignment(Alignment::Center))
        .title_bottom(Line::from(" Press any key to continue ").alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);

    let iw = inner.width as usize;
    // One indent for everything in the box, so the blurb, the links and the
    // version all start in the same column.
    let indent = 2;
    let row = |text: &str| Line::from(Span::raw(format!("{}{}", " ".repeat(indent), text)));

    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            format!("{}beeswax \u{2014} mind your own beeswax!", " ".repeat(indent)),
            app.theme.dialog_label_sel,
        )),
        Line::from(""),
    ];
    lines.extend(BLURB.iter().map(|s| row(s)));
    lines.push(Line::from(""));
    lines.extend(link_rows.iter().map(|s| row(s)));
    lines.push(Line::from(""));
    // The version sits at the foot of the box, against the right-hand side:
    // it is the one line a reader comes here to copy into a bug report.
    let pad = iw.saturating_sub(version.chars().count() + indent);
    lines.push(Line::from(Span::styled(
        format!("{}{}", " ".repeat(pad), version),
        app.theme.dialog_label,
    )));

    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);
}
