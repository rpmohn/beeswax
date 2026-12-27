use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
};
use crate::app::{App, CatInsert, CatMode, CatPropsField, FlatCat, cat_note_for_id, cat_note_indicator, flatten_cats};
use ratatui::layout::Alignment;
use ratatui::widgets::BorderType;
use crate::model::CategoryKind;
use super::{centered_rect, cursor_split, fkeys, menu, status_bar};

/// The mark the category in flight wears in place of its kind indicator, as an
/// item in flight wears one in place of its bullet.  Both indicators stand down
/// for the length of the move; neither is worth more than saying which row is
/// the one travelling.
///
/// Not the item's \u{2195}, though, because a category moves in four directions
/// and an item in two.  Unicode has no four-headed arrow -- the move cursor
/// everyone pictures comes from icon fonts -- so this is the nearest single
/// cell that radiates from a centre.  It is also East Asian Width Narrow, which
/// matches the `*` and `#` indicators it stands in for; the item's \u{2195} is
/// Ambiguous, which is right there, because the bullet it replaces is Ambiguous
/// too and the two agree on a terminal that draws Ambiguous wide.
const MOVE_MARK: &str = "\u{2725}";   // four club-spoked asterisk

/// Spaces before the indicator column at a given depth.
fn base_indent(depth: usize) -> String {
    " ".repeat(depth * 2)
}

/// The single-character type indicator.
/// Standard cats show their note indicator (♪ inline, ♬ file); other types show their symbol.
pub fn kind_indicator(kind: CategoryKind, note_ind: &'static str) -> &'static str {
    match kind {
        CategoryKind::Standard  => if !note_ind.is_empty() { note_ind } else { " " },
        CategoryKind::Date      => "*",
        CategoryKind::Numeric   => "#",
        CategoryKind::Unindexed => "\u{25A1}",  // □
    }
}

/// Leading indent and type indicator for one row of a category *picker*.
///
/// Pickers indent one space further than the Category Manager tree, so the
/// list clears the dialog border; the trailing space separates icon from name.
pub fn picker_prefix(depth: usize, kind: CategoryKind, note_ind: &'static str) -> String {
    format!("{}{} ", " ".repeat(depth * 2 + 1), kind_indicator(kind, note_ind))
}

/// Build the leading indent + indicator for a row.
pub fn leading(entry: &FlatCat, note_ind: &'static str) -> (String, &'static str) {
    (base_indent(entry.depth), kind_indicator(entry.kind, note_ind))
}

/// The bottom line of the Category Manager.
///
/// The category search borrows it while it is open and the menu borrows it to
/// describe what the cursor is on; otherwise it names the screen and the keys
/// that move a category about, which are Ctrl+Arrow and nowhere near an F-key
/// bar that only has room for F-keys.
///
/// Reposition borrows it too, and has to: inside the mode the four keys are
/// bare, and `BareKey::dispatch` swallows chords, so the permanent bar's
/// `^<-Prm ^->Dem ^^Up ^vDwn` was naming four keys that all did nothing for
/// exactly as long as it was the only instruction on screen.
fn status_line(app: &App, width: u16) -> Line<'static> {
    if let Some(buf) = &app.cat_search {
        return Line::from(Span::raw(format!(" Search for: {}", buf)));
    }
    if let Some(desc) = menu::current_description(app) {
        return Line::from(Span::raw(format!(" {}", desc)));
    }
    if matches!(app.cat_state.mode, CatMode::Move) {
        return Line::from(Span::raw(
            " Moving: j/k or \u{2191}/\u{2193} reorder, h/l or \u{2190}/\u{2192} change level, \
 Enter keeps, Esc reverts."));
    }
    status_bar(
        width,
        app.file_path.as_deref(),
        app.dirty,
        "Category Manager",
        "^\u{2190}Prm ^\u{2192}Dem ^\u{2191}Up ^\u{2193}Dwn",
        app.theme.item_selected_field,
    )
}

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();

    // The status line sits above the menu bar, the two of them reading as one
    // header: what file and view this is, then the names of the menus.  It was
    // at the foot of the screen under the F-key bar, which is now the only
    // thing down there and is itself on its way out.
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),  // status line
            Constraint::Length(1),  // menu bar
            Constraint::Min(0),     // body
            Constraint::Length(2),  // fkey bar
        ])
        .split(area);

    // ── Status line and menu bar ─────────────────────────────────────────────
    frame.render_widget(
        Paragraph::new(status_line(app, area.width)).style(app.theme.bar),
        chunks[0],
    );
    menu::render_bar(frame, chunks[1], app);

    // ── Body ─────────────────────────────────────────────────────────────────
    let body_block = Block::default().borders(Borders::NONE);
    let body_inner = body_block.inner(chunks[2]);
    frame.render_widget(body_block, chunks[2]);

    let flat = flatten_cats(&app.categories);
    let cursor = if flat.is_empty() {
        0
    } else {
        app.cat_state.cursor.min(flat.len() - 1)
    };

    let body_h = body_inner.height as usize;
    app.cat_state.body_height.set(body_h);
    let mut lines: Vec<Line> = Vec::new();
    let mut cursor_first_line: usize = 0;
    let mut cursor_last_line:  usize = 0;
    let mut cursor_line_found = false;

    if flat.is_empty() {
        match &app.cat_state.mode {
            CatMode::Create { buffer, cursor: buf_cur, .. } => {
                // Show create input at depth 0, standard (blank indicator)
                let (left, hi, right) = cursor_split(buffer, *buf_cur);
                lines.push(Line::from(vec![
                    Span::raw(""),   // no base indent at depth 0
                    Span::raw(" "),  // blank indicator
                    Span::raw(" "),  // separator
                    Span::raw(left),
                    Span::styled(hi, app.theme.item_selected_field),
                    Span::raw(right),
                ]));
                cursor_first_line = 0;
                cursor_last_line  = 0;
                cursor_line_found = true;
            }
            _ => {
                lines.push(Line::from(Span::styled(
                    " (no categories \u{2014} press INS to add)",
                    Style::default().add_modifier(Modifier::DIM),
                )));
            }
        }
    } else {
        // Sibling-below (o / Ins): input row appears after all descendants of cursor.
        // Child-create (pickers):   input row appears immediately after cursor.
        // Sibling-above (O):        input row appears just before the cursor row.
        let create_show_after: Option<usize> = match &app.cat_state.mode {
            CatMode::Create { insert: CatInsert::Below, .. } => {
                let cursor_path = &flat[cursor].path;
                Some(flat.iter().enumerate().rev()
                    .find(|(_, e)| e.path.starts_with(cursor_path.as_slice()))
                    .map(|(i, _)| i)
                    .unwrap_or(cursor))
            }
            CatMode::Create { insert, .. } if insert.is_child() => Some(cursor),
            _ => None,
        };
        let create_show_before: Option<usize> = match &app.cat_state.mode {
            CatMode::Create { insert: CatInsert::Above, .. } => Some(cursor),
            _ => None,
        };
        // The input row is identical wherever it lands, so build it once.
        let create_row: Option<Line> = match &app.cat_state.mode {
            CatMode::Create { buffer, cursor: buf_cur, insert } => {
                let create_depth = if insert.is_child() {
                    flat[cursor].depth + 1
                } else {
                    flat[cursor].depth
                };
                let (left, hi, right) = cursor_split(buffer, *buf_cur);
                Some(Line::from(vec![
                    Span::raw(base_indent(create_depth)),
                    Span::raw(" "),  // blank indicator — new cats are Standard
                    Span::raw(" "),  // separator
                    Span::raw(left),
                    Span::styled(hi, app.theme.item_selected_field),
                    Span::raw(right),
                ]))
            }
            _ => None,
        };

        for (row, entry) in flat.iter().enumerate() {
            let cursor_here = row == cursor;

            // ── Create-mode input row, sibling-above (O) ──────────────────
            let mut before_idx: Option<usize> = None;
            if Some(row) == create_show_before {
                if let Some(l) = create_row.clone() {
                    before_idx = Some(lines.len());
                    lines.push(l);
                }
            }
            let note_ind     = cat_note_indicator(&app.categories, entry.id);
            let (ind, kchar) = leading(entry, note_ind);

            // ── Category row ─────────────────────────────────────────────
            let line = if cursor_here {
                match &app.cat_state.mode {
                    CatMode::Normal | CatMode::ConfirmDelete { .. } | CatMode::ProtectedWarning { .. } => Line::from(vec![
                        Span::raw(ind),
                        Span::raw(kchar),
                        Span::raw(" "),
                        Span::styled(entry.name.clone(), app.theme.item_selected_field),
                    ]),
                    // Reposition: the kind indicator stands down for the mark,
                    // so the row in flight reads as one here the way an item
                    // does on the View screen.
                    CatMode::Move => Line::from(vec![
                        Span::raw(ind),
                        Span::raw(MOVE_MARK),
                        Span::raw(" "),
                        Span::styled(entry.name.clone(), app.theme.item_selected_field),
                    ]),
                    CatMode::Edit { buffer, cursor: buf_cur } => {
                        // Indicator stays; only the name is being edited
                        let (left, hi, right) = cursor_split(buffer, *buf_cur);
                        Line::from(vec![
                            Span::raw(ind),
                            Span::raw(kchar),
                            Span::raw(" "),
                            Span::raw(left),
                            Span::styled(hi, app.theme.item_selected_field),
                            Span::raw(right),
                        ])
                    }
                    // Create mode: cursor row loses highlight; input row appears below subtree
                    CatMode::Create { .. } => Line::from(vec![
                        Span::raw(ind),
                        Span::raw(kchar),
                        Span::raw(" "),
                        Span::raw(entry.name.clone()),
                    ]),
                    // Props modal overlaid — background row stays highlighted
                    CatMode::Props { .. } => Line::from(vec![
                        Span::raw(ind),
                        Span::raw(kchar),
                        Span::raw(" "),
                        Span::styled(entry.name.clone(), app.theme.item_selected_field),
                    ]),
                }
            } else {
                Line::from(vec![
                    Span::raw(ind),
                    Span::raw(kchar),
                    Span::raw(" "),
                    Span::raw(entry.name.clone()),
                ])
            };

            if cursor_here && !cursor_line_found {
                cursor_first_line = lines.len();
                cursor_line_found = true;
            }
            lines.push(line);
            if cursor_here {
                cursor_last_line = lines.len() - 1;
            }

            // The create input row is the cursor row for scrolling purposes.
            if let Some(idx) = before_idx {
                cursor_first_line = idx;
                cursor_last_line  = idx;
            }

            // ── Create-mode input row, sibling-below / child ──────────────
            if Some(row) == create_show_after {
                if let Some(l) = create_row.clone() {
                    let create_line_idx = lines.len();
                    lines.push(l);
                    cursor_first_line = create_line_idx;
                    cursor_last_line  = create_line_idx;
                }
            }
        }
    }

    // ── Scroll to keep cursor visible ────────────────────────────────────────
    let mut off = app.cat_state.scroll_offset.get();
    if cursor_line_found && body_h > 0 {
        if cursor_first_line < off {
            off = cursor_first_line;
        }
        if cursor_last_line >= off + body_h {
            off = cursor_last_line + 1 - body_h;
            if cursor_first_line < off { off = cursor_first_line; }
        }
    }
    app.cat_state.scroll_offset.set(off);

    let visible: Vec<Line> = lines.into_iter().skip(off).take(body_h).collect();
    frame.render_widget(Paragraph::new(visible).style(app.theme.dialog), body_inner);

    // ── Protected-category warning modal ─────────────────────────────────────
    render_cat_protected_warning_modal(frame, app, area);

    // ── Delete confirmation modal ─────────────────────────────────────────────
    render_cat_confirm_delete_modal(frame, app, area);

    // ── Category Properties modal ─────────────────────────────────────────────
    render_cat_props_modal(frame, app, area);

    // ── F-key bar ─────────────────────────────────────────────────────────────
    fkeys::render_fkey_bar(frame, chunks[3], app);
}

/// Render both category overlay modals (protected warning + confirm delete).
/// Call this instead of the two individual functions wherever both are needed.
pub fn render_cat_overlays(frame: &mut Frame, app: &App, area: Rect) {
    render_cat_protected_warning_modal(frame, app, area);
    render_cat_confirm_delete_modal(frame, app, area);
}

/// Render the protected-category warning modal. No-op unless `CatMode::ProtectedWarning`.
pub fn render_cat_protected_warning_modal(frame: &mut Frame, app: &App, area: Rect) {
    let CatMode::ProtectedWarning { ref message } = app.cat_state.mode else { return; };

    let w = (message.chars().count() as u16 + 6).min(area.width);
    let modal_rect = centered_rect(w, 5, area);
    frame.render_widget(Clear, modal_rect);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .title_bottom(
            Line::from(" Press any key to continue ")
                .alignment(Alignment::Center),
        )
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), modal_rect);
    let inner = block.inner(modal_rect);

    let rows = vec![
        Line::from(""),
        Line::from(format!("  {}", message)),
        Line::from(""),
    ];
    frame.render_widget(
        Paragraph::new(rows).style(app.theme.dialog),
        inner,
    );
}

/// Render the delete confirmation modal. No-op unless `CatMode::ConfirmDelete`.
pub fn render_cat_confirm_delete_modal(frame: &mut Frame, app: &App, area: Rect) {
    let CatMode::ConfirmDelete { yes, has_assignments, has_children } = app.cat_state.mode else { return; };

    let modal_rect = centered_rect(58, 5, area);
    frame.render_widget(Clear, modal_rect);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .title_bottom(
            super::box_footer(app, true, "ENTER to accept, ESC to cancel", modal_rect.width)
                .alignment(Alignment::Center),
        )
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), modal_rect);
    let inner = block.inner(modal_rect);

    let rev = app.theme.item_selected_field;
    let question = if has_assignments {
        "Category has assignments. Discard the category?"
    } else if has_children {
        "Category has children. Discard the category?"
    } else {
        "Discard this category?"
    };
    let val_str = if yes { "Yes" } else { "No" };

    let rows = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw(format!("  {}  ", question)),
            Span::styled(val_str.to_string(), rev),
        ]),
        Line::from(""),
    ];
    frame.render_widget(
        Paragraph::new(rows).style(app.theme.dialog),
        inner,
    );
}

/// Render the Category Properties modal centered on `area`.
/// No-op unless `app.cat_state.mode` is `CatMode::Props`.
pub fn render_cat_props_modal(frame: &mut Frame, app: &App, area: Rect) {
    if let CatMode::Props {
        name_buf, name_cur, short_name_buf, short_name_cur,
        also_match_buf, also_match_cur, note_file_buf,
        excl_children, match_cat_name, match_short_name,
        active_field, parent_name, kind, cat_id, editing, ..
    } = &app.cat_state.mode {
        let modal_rect = centered_rect(64, 15, area);
        frame.render_widget(Clear, modal_rect);
        let block = Block::default().borders(Borders::ALL)
            .border_type(BorderType::Double)
            .title(" Category Properties ")
            .title_bottom(
                super::box_footer(app, true, "ENTER when done, ESC to cancel", modal_rect.width)
                    .alignment(Alignment::Center),
            )
            .style(app.theme.dialog_border);
        frame.render_widget(block.clone(), modal_rect);
        let inner = block.inner(modal_rect);

        let dim = Style::default().add_modifier(Modifier::DIM);

        let kind_str = match kind {
            CategoryKind::Standard  => "Standard",
            CategoryKind::Date      => "Date",
            CategoryKind::Numeric   => "Numeric",
            CategoryKind::Unindexed => "Unindexed",
        };

        let sel        = app.theme.item_selected_field;
        let dlabel     = app.theme.dialog_label;
        let dlabel_sel = app.theme.dialog_label_sel;

        // A value with no caret of its own: the whole of it in the selected
        // style when the cursor is on it, plain text when it is not.  Note
        // file is the only row that wants nothing else -- it takes no text, so
        // there is nothing for a caret to sit in -- while the three typed
        // settings come here for their closed state and to `typed` below for
        // their open one.
        fn text_field(buf: &str, field_w: usize, active: bool, sel: Style) -> Span<'static> {
            let displayed: String = buf.chars().take(field_w).collect();
            let pad = field_w.saturating_sub(displayed.chars().count());
            let s = format!("{}{}", displayed, " ".repeat(pad));
            if active { Span::styled(s, sel) } else { Span::raw(s) }
        }

        fn bool_field(val: bool, active: bool, sel: Style) -> Span<'static> {
            let s = if val { "Yes" } else { "No " };
            if active { Span::styled(s, sel) } else { Span::raw(s) }
        }

        // Note field: empty → "...", non-empty → content with \n shown as ↵, truncated with "..."
        fn note_field(note: &str, field_w: usize, active: bool, sel: Style) -> Span<'static> {
            let text = if note.is_empty() {
                let pad = field_w.saturating_sub(3);
                format!("...{}", " ".repeat(pad))
            } else {
                let processed: String = note.chars()
                    .map(|c| if c == '\n' { '\u{21B5}' } else { c })  // ↵
                    .collect();
                let n = processed.chars().count();
                if n <= field_w {
                    format!("{}{}", processed, " ".repeat(field_w - n))
                } else {
                    let truncated: String = processed.chars().take(field_w.saturating_sub(3)).collect();
                    format!("{}...", truncated)
                }
            };
            if active { Span::styled(text, sel) } else { Span::raw(text) }
        }

        // All text-field labels are 17 chars; fields are 20 chars wide → 37 total = rc.
        // Right column starts at inner col 37, occupies the remaining 25 chars (inner=62).
        let rc = 37usize;
        let fw = 20usize;
        let _iw = inner.width as usize;

        // A typed setting draws the way it does in Column and Section
        // Properties: the whole value in the selected style while the cursor
        // is merely on it, a caret once F2 has opened it.  These three rows
        // drew the first of those in both states, so an open field was
        // indistinguishable from a closed one -- the box took text with
        // nothing to say where the next character would land.
        //
        // Scroll is nought because this box keeps none: `text_field_spans`
        // clamps the window so the caret stays visible, so a value longer than
        // the field still follows it.
        let typed = |buf: &str, cur: usize, active: bool| -> Vec<Span<'static>> {
            if active {
                super::setting_value_spans(buf, cur, 0, fw, *editing, sel)
            } else {
                vec![text_field(buf, fw, false, sel)]
            }
        };

        // Read note live so it reflects edits made via F2 or SPACE without
        // reopening Props.  F3 used to be a third way in and is gone: nothing
        // in that box offers a list for Choices to show.
        let note_text = cat_note_for_id(&app.categories, *cat_id);

        // Agenda draws the three match settings for Standard categories only.
        let standard = matches!(kind, CategoryKind::Standard);

        let name_active   = *active_field == CatPropsField::Name;
        let short_active  = *active_field == CatPropsField::ShortName;
        let also_active   = *active_field == CatPropsField::AlsoMatch;
        let note_active   = *active_field == CatPropsField::Note;
        let nfile_active  = *active_field == CatPropsField::NoteFile;
        let excl_active   = *active_field == CatPropsField::ExclChildren;
        let mcat_active   = *active_field == CatPropsField::MatchCatName;
        let mshort_active = *active_field == CatPropsField::MatchShortName;

        // Row 0: blank
        let row0 = Line::from("");

        // Row 1: " Category name:  "(17) + field(20) + "    Type: <kind>"
        let mut row1_spans = vec![
            Span::styled(" Category name:  ", if name_active { dlabel_sel } else { dlabel }),
        ];
        row1_spans.extend(typed(name_buf, *name_cur, name_active));
        row1_spans.push(Span::raw(format!("    Type: {}", kind_str)));
        let row1 = Line::from(row1_spans);

        // Row 2: " Parent is <name...>"(37) + "Match cat name:  " + bool
        let parent_disp: String = parent_name.chars().take(rc.saturating_sub(11)).collect();
        let parent_pad = rc.saturating_sub(11 + parent_disp.chars().count());
        let mut row2_spans = vec![
            Span::styled(format!(" Parent is {}{}", parent_disp, " ".repeat(parent_pad)), dlabel),
        ];
        if standard {
            row2_spans.push(Span::styled("Match cat name:  ",
                                         if mcat_active { dlabel_sel } else { dlabel }));
            row2_spans.push(bool_field(*match_cat_name, mcat_active, sel));
        }
        let row2 = Line::from(row2_spans);

        // Row 3: " Short name:     "(17) + field(20) + "    Match short name: " + bool
        let mut row3_spans = vec![
            Span::styled(" Short name:     ", if short_active { dlabel_sel } else { dlabel }),
        ];
        row3_spans.extend(typed(short_name_buf, *short_name_cur, short_active));
        if standard {
            row3_spans.push(Span::styled("    Match short name: ",
                                         if mshort_active { dlabel_sel } else { dlabel }));
            row3_spans.push(bool_field(*match_short_name, mshort_active, sel));
        }
        let row3 = Line::from(row3_spans);

        // Row 4: " Also match:     "(17) + field(20)
        let mut row4_spans = vec![
            Span::styled(" Also match:     ", if also_active { dlabel_sel } else { dlabel }),
        ];
        row4_spans.extend(typed(also_match_buf, *also_match_cur, also_active));
        let row4 = Line::from(row4_spans);

        // Row 5: " Note:           "(17) + note_field(20) + "Assignment conditions:"
        let row5 = Line::from(vec![
            Span::styled(" Note:           ", if note_active { dlabel_sel } else { dlabel }),
            note_field(&note_text, fw, note_active, sel),
            Span::styled("Assignment conditions:", dlabel),
        ]);

        // Row 6: " Note file:      "(17) + field(20)
        let row6 = Line::from(vec![
            Span::styled(" Note file:      ", if nfile_active { dlabel_sel } else { dlabel }),
            text_field(note_file_buf, fw, nfile_active, sel),
        ]);

        // Row 7: " Exclusive children: "(21) + bool(3) + padding + "Assignment actions:"
        let excl_pad = rc.saturating_sub(21 + 3);
        let mut row7_spans = Vec::new();
        if standard {
            row7_spans.push(Span::styled(" Exclusive children: ",
                                         if excl_active { dlabel_sel } else { dlabel }));
            row7_spans.push(bool_field(*excl_children, excl_active, sel));
            row7_spans.push(Span::raw(" ".repeat(excl_pad)));
        } else {
            row7_spans.push(Span::raw(" ".repeat(rc)));
        }
        row7_spans.push(Span::styled("Assignment actions:", dlabel));
        let row7 = Line::from(row7_spans);

        // Row 8: Special actions
        let row8 = Line::from(Span::styled(" Special actions:    No action", dlabel));

        // Row 9: blank
        let row9 = Line::from("");

        // Row 10: Statistics
        let row10 = Line::from(Span::styled(" Statistics:         ...", dim));

        // Row 11: Advanced settings
        let row11 = Line::from(Span::styled(" Advanced settings:  ...", dim));

        // Row 12: blank
        let row12 = Line::from("");

        frame.render_widget(
            Paragraph::new(vec![
                row0, row1, row2, row3, row4, row5, row6, row7, row8,
                row9, row10, row11, row12,
            ]).style(app.theme.dialog),
            inner,
        );
    }
}
