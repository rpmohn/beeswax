//! The printing dialogs: the Print box and the message that follows it.

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};

use crate::app::{App, PrintField, PrintMode};
use crate::print;
use super::{centered_rect, dlabel_style, pad_or_trunc};
use super::view::cell_edit_spans;

/// The printing dialog and the message that follows it, drawn over whatever
/// screen is up.
pub fn render_overlay(frame: &mut Frame, app: &App, area: Rect) {
    match &app.print_mode {
        PrintMode::Normal => {}
        PrintMode::Final { field, what, include, dest, width, width_buf, file_buf, file_cur,
                           file_editing, .. } =>
            render_final(frame, app, area, *field, *what, *include, *dest,
                         *width, width_buf.as_deref(), file_buf, *file_cur, *file_editing),
        PrintMode::Done { message } => render_done(frame, app, area, message),
    }
}

fn render_final(
    frame: &mut Frame, app: &App, area: Rect,
    field: PrintField,
    what: print::PrintWhat,
    include: print::PrintInclude,
    dest: print::PrintDest,
    width: usize,
    width_buf: Option<&str>,
    file_buf: &str,
    file_cur: usize,
    file_editing: bool,
) {
    let dlg = centered_rect(60, 15, area);
    frame.render_widget(Clear, dlg);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title_top(Line::from(" Print ").alignment(Alignment::Center))
        // The SPACE and +/- this used to name are how every cycling setting in
        // every box works, and no other border spells them out; saying it here
        // left no room for the key that is particular to this one.  F2 opens
        // the file name for typing, which was bound from the start and said
        // nowhere -- `edit_field_available` had no arm for Print until now.
        .title_bottom(
            super::box_footer(app, true, "ENTER to print, ESC to cancel", dlg.width)
                .alignment(Alignment::Center),
        )
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);

    let dlabel  = app.theme.dialog_label;
    let dsel    = app.theme.dialog_label_sel;
    let rev     = app.theme.item_selected_field;
    let label_w = 14usize;
    let field_w = (inner.width as usize).saturating_sub(label_w + 1);

    // A choice field: its value is highlighted when the field is on.
    let choice = |label: &str, value: &str, active: bool| {
        Line::from(vec![
            Span::styled(format!("{:<w$}", label, w = label_w), dlabel_style(active, dlabel, dsel)),
            Span::raw(" "),
            Span::styled(
                pad_or_trunc(value, field_w.saturating_sub(1)),
                if active { rev } else { app.theme.view_item },
            ),
        ])
    };

    // The width, or the digits being typed over it.
    let width_active = field == PrintField::Width;
    let width_shown  = match (width_active, width_buf) {
        (true, Some(text)) => format!("{}\u{2588}", text),
        _ => width.to_string(),
    };

    let file_active = field == PrintField::File;
    // Empty means the default, so show what that is rather than nothing.  The
    // destination decides the extension, so the name shown has to follow the
    // field above it rather than the default setting.
    let default_name = || {
        let def = print::resolve_file(
            &print::PrintSettings { dest, ..print::PrintSettings::default() },
            app.file_path.as_deref(),
        );
        def.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    };
    let file_spans: Vec<Span> = {
        let label = Span::styled(
            format!("{:<w$}", "  File:", w = label_w),
            dlabel_style(file_active, dlabel, dsel),
        );
        let fw = field_w.saturating_sub(1);
        if file_active && file_editing {
            let mut spans = vec![label, Span::raw(" ")];
            spans.extend(cell_edit_spans(
                file_buf, file_cur, fw, None,
                app.theme.view_item, rev,
            ));
            spans
        } else if file_active {
            // Selected but not open: the whole value in the selected style, the
            // way a selected setting looks in every other box.  A caret used to
            // sit at the end of the name whether or not F2 had opened it, which
            // read as an edit already under way; and when the name was empty
            // that caret was all there was, so putting the cursor on the row
            // hid the very default the row shows when the cursor is elsewhere.
            let shown = if file_buf.trim().is_empty() { default_name() }
                        else { file_buf.to_string() };
            let mut spans = vec![label, Span::raw(" ")];
            spans.extend(super::setting_value_spans(&shown, 0, 0, fw, false, rev));
            spans
        } else if file_buf.trim().is_empty() {
            vec![label, Span::raw(" "),
                 Span::styled(pad_or_trunc(&default_name(), fw), dlabel)]
        } else {
            vec![label, Span::raw(" "),
                 Span::styled(pad_or_trunc(file_buf, fw), app.theme.view_item)]
        }
    };

    let lines = vec![
        Line::from(""),
        choice("  Print:",   what.label(),    field == PrintField::What),
        Line::from(""),
        choice("  Include:", include.label(), field == PrintField::Include),
        Line::from(""),
        choice("  Print to:", dest.label(), field == PrintField::Dest),
        Line::from(""),
        choice("  Line width:", &width_shown, width_active),
        Line::from(""),
        Line::from(file_spans),
        Line::from(""),
        Line::from(Span::styled(
            match dest {
                print::PrintDest::TextFile => format!(
                    "  Lines are wrapped at {} characters.",
                    App::print_pending_width(width, width_buf),
                ),
                print::PrintDest::HtmlFile =>
                    "  Notes fold away, and the width is the reader's own.".to_string(),
            },
            dlabel,
        )),
    ];
    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);
}

fn render_done(frame: &mut Frame, app: &App, area: Rect, message: &str) {
    let w = (message.chars().count() + 6).clamp(30, area.width.saturating_sub(4) as usize) as u16;
    let dlg = centered_rect(w, 7, area);
    frame.render_widget(Clear, dlg);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .title_top(Line::from(" Print ").alignment(Alignment::Center))
        .title_bottom(Line::from(" Press any key to continue ").alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);

    let iw   = inner.width as usize;
    let text: String = message.chars().take(iw).collect();
    let pad  = (iw.saturating_sub(text.chars().count())) / 2;
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::raw(format!("{}{}", " ".repeat(pad), text))),
            Line::from(""),
        ]).style(app.theme.dialog),
        inner,
    );
}
