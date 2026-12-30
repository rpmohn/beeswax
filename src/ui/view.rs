use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph},
};
use crate::app::{App, AskChoice, AssignMode, CatInsert, CatMode, ChoicesKind, ColFormField, ColMode, ColPos, ColScope, props_choice_list, date_code_label, DISPLAYS, TIME_SEPS, DATE_SEPS, SetPick, DisplayFormatSub, DatesBox, DatesField, DatesPick, InputBox, InputField,
                 dates_label, dates_value, dates_is_typed, dates_choice_list,
                 input_label, input_value, input_choice_list,
                 CursorPos, FilePropsField, FilePropsPasswordSub, FilterState, Mode,
                 PropsField, SUB_PICK_ROWS, SaveState, SecPropsField, SectionFormField, SectionInsert,
                 SectionMode, SortField, SortState, TimeField, cat_is_date,
                 cat_note_indicator, col_autocomplete_match, flatten_cats,
                 format_date_value, stored_scroll_start, today, visible_item_indices};
use crate::doc;
use crate::text::word_wrap_lines;

// The page has its own, in ASCII: see print.rs.
const SECTION_PREFIX:    &str = " ";
const ITEM_PREFIX:       &str = "    \u{2022} ";   // bullet  •
const ITEM_NOTE_PREFIX:  &str = "    \u{266A} ";   // musical eighth note ♪ (single note indicator)
const ITEM_DONE_PREFIX:  &str = "    \u{203C} ";   // double exclamation mark ‼
const ITEM_MOVE_PREFIX:  &str = "    \u{2195} ";   // up-down arrow ↕ (item in flight)
/// The mark the column in flight wears at the head of its header cell.
///
/// ↔ to the item's ↕, because a column moves left and right where an item
/// moves up and down.  It costs the first cell of the header name: a column has
/// no indicator of its own to stand down, the way an item has a bullet and a
/// category a kind glyph, so there is nowhere else for it to go.
const COL_MOVE_MARK:     &str = "\u{2194}";        // left-right arrow ↔ (column in flight)
use crate::model::{FilterOp, SortNewItems, SortOn, SortOrder, SortSeq};
use crate::model::ColFormat;
use crate::model::{CategoryKind, Column, Clock, DateDisplay, DateFmt};
use super::{catmgr, centered_rect, cursor_split, menu, pad_or_trunc, status_bar};

/// The bottom line of the View screen.
///
/// Three things borrow it while they are up -- the search prompt, the open
/// menu's description of what the cursor is on, and the Item Properties
/// dialog's note about the field it is on -- and the rest of the time it says
/// which file and view this is.  They are the same three that borrowed the
/// second title row before the bars changed places.
fn status_line(app: &App, width: u16) -> Line<'static> {
    if let Some((buf, cur, fwd)) = &app.item_search {
        let label = if *fwd { " /: " } else { " ?: " };
        let (left, hi, right) = cursor_split(buf, *cur);
        return Line::from(vec![
            Span::raw(label),
            Span::styled(left,  app.theme.bar_selected),
            Span::styled(hi,    app.theme.cursor),
            Span::styled(right, app.theme.bar_selected),
        ]);
    }
    if let Some(desc) = menu::current_description(app) {
        return Line::from(Span::raw(format!(" {}", desc)));
    }
    if matches!(app.mode, Mode::ItemMove { .. }) {
        return Line::from(Span::raw(
            " Moving: j/k or \u{2191}/\u{2193} to place the item, Enter to keep it, Esc to put it back."));
    }
    if matches!(app.col_mode, ColMode::Move) {
        return Line::from(Span::raw(
            " Moving: h/l or \u{2190}/\u{2192} to place the column, Enter to keep it, Esc to put it back."));
    }
    if let Mode::ItemProps { cursor, edit_buf, .. } = &app.mode {
        let s = if edit_buf.is_some() {
            " Type to edit. Press ENTER to save, ESC to cancel."
        } else {
            // The same question the bar asks, so the hint cannot promise a key
            // the cell beneath it has gone blank for.  Three of these rows used
            // to say "Press F2" where F2 did nothing: the note file, which
            // nothing in beeswax sets for an item, and both kinds of assignment
            // row, where F2 is the column calendar and so wants a Date category
            // that this view carries as a column.
            match cursor {
                0 => " Press F2 to edit the item text.",
                1 => " Press F2 or SPACE to open the note.",
                2 => " The note file is read-only.",
                3 => " Item statistics are read-only.",
                _ if app.item_props_can_edit() =>
                    " Press F2 for the calendar. Del to remove assignment.",
                _ => " Del removes this assignment.",
            }
        };
        return Line::from(Span::raw(s));
    }
    status_bar(
        width,
        app.file_path.as_deref(),
        app.dirty,
        &format!("View: {}{}", app.view.name, app.view_filter_notation()),
        "",
        app.theme.item_selected_field,
    )
}

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();

    // The status line sits above the menu bar, the two of them reading as one
    // header: what file and view this is, then the names of the menus.  It was
    // at the foot of the screen under the F-key bar, and both of those have
    // gone from down there -- the body now runs to the last row.
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),  // status line
            Constraint::Length(1),  // menu bar
            Constraint::Min(0),     // body
        ])
        .split(area);

    // ── Status line and menu bar ─────────────────────────────────────────
    frame.render_widget(
        Paragraph::new(status_line(app, area.width)).style(app.theme.bar),
        chunks[0],
    );
    menu::render_bar(frame, chunks[1], app);

    // ── Body ─────────────────────────────────────────────────────────────
    let body_block = Block::default().borders(Borders::NONE);
    let body_inner = body_block.inner(chunks[2]);
    frame.render_widget(body_block, chunks[2]);

    // Column layout: left columns | main items column | right columns.  The
    // widths used to be worked out here, once for the view; they are worked out
    // per section inside the loop below, because a section shows its own
    // columns and so has its own main-column width.
    let total_body_w = body_inner.width as usize;

    // Which column position is active: `col_cursor` is 0 on the item column
    // and 1..=n on the columns of the section the cursor is in, so this is
    // already a position within a section's own list and needs no resolving.
    // It is applied in every section, which is what keeps a column head's
    // move-mark and highlight lined up down the screen while the lists agree.
    let active_col: Option<usize> = if app.col_cursor > 0 {
        Some(app.col_cursor - 1)
    } else {
        None
    };

    let body_h = body_inner.height as usize;
    let mut lines: Vec<Line> = Vec::new();
    let mut cursor_first_line: usize = 0;
    let mut cursor_last_line:  usize = 0;
    let mut cursor_line_found  = false;
    let mut lmap: Vec<(CursorPos, usize, usize)> = Vec::new();

    // What the view holds, resolved once.  Which sections and items are visible,
    // the note indicators, the Done flag and the column values all used to be
    // worked out here, in among the spans; `doc::view_doc` answers all of it and
    // the printer asks the same questions of it.
    let doc = doc::view_doc(app);

    for (display_pos, sec) in doc.sections.iter().enumerate() {
        let s_idx = sec.idx;
        let cursor_on_head = matches!(&app.cursor, CursorPos::SectionHead(i) if *i == s_idx);

        // ── This section's columns ───────────────────────────────
        // A section shows its own columns, in its own order, with its own split
        // between the ones left of the main column and the ones right of it.
        // Every section lists every column of the view today, so these come out
        // the same for all of them and the screen is what it was -- but the
        // main column's width, and so where item text wraps, is now a property
        // of the section rather than of the view.
        let cols: Vec<&Column> = sec.columns.iter().collect();
        let lc = sec.left_count.min(cols.len());
        let (left_cols, right_cols) = cols.split_at(lc);
        // Each added column occupies col.width + 1 chars (the +1 is the '·' prefix).
        let added_w: usize = cols.iter().map(|c| c.width + 1).sum();
        // Reserve 1 extra char for the gap between the main column and right columns.
        let right_gap  = if right_cols.is_empty() { 0 } else { 1 };
        let main_col_w = total_body_w.saturating_sub(added_w + right_gap);
        // The active column as a position in *this* section's list.
        let sec_active = active_col;

        // ── Section head row ─────────────────────────────────────────────
        // Note indicator: leading space replaced with ♪/♬ when backing category has a note/file.
        let sec_prefix = if !sec.note_ind.is_empty() { sec.note_ind } else { SECTION_PREFIX };
        let sec_display_name = &sec.name;

        // Left column header cells
        let head_col_text_style = if cursor_on_head && matches!(app.mode, Mode::Normal) {
            app.theme.item_selected_line
        } else {
            app.theme.view_col_head
        };
        let left_head_vals: Vec<String> =
            left_cols.iter().enumerate().map(|(i, c)| head_name(app, i, c)).collect();
        let left_active  = if cursor_on_head { sec_active.filter(|&i| i < lc) } else { None };
        let left_head_edit = head_cell_edit(left_active, &app.mode);
        let left_head_spans = col_cells(left_cols, &left_head_vals,
                                        left_active, left_head_edit, None, "", head_col_text_style, app.theme.item_selected_field);

        // Main column content
        // When left columns exist, indent section header to align with item text.
        let sec_indent = if lc > 0 {
            ITEM_PREFIX.chars().count().saturating_sub(SECTION_PREFIX.chars().count())
        } else { 0 };
        let pfx_w      = SECTION_PREFIX.chars().count() + sec_indent;
        let max_name_w = main_col_w.saturating_sub(pfx_w);
        let ind = " ".repeat(sec_indent);
        let (mut head_spans, head_used): (Vec<Span<'static>>, usize) = if cursor_on_head {
            match &app.mode {
                Mode::Normal => {
                    let name: String = sec_display_name.chars().take(max_name_w).collect();
                    let w = pfx_w + name.chars().count();
                    let name_style = if app.col_cursor == 0 {
                        app.theme.item_selected_field.add_modifier(Modifier::BOLD)
                    } else {
                        app.theme.item_selected_line.add_modifier(Modifier::BOLD)
                    };
                    (vec![
                        Span::styled(ind, app.theme.item_selected_line),
                        Span::styled(sec_prefix, app.theme.item_selected_line),
                        Span::styled(name, name_style),
                    ], w)
                }
                Mode::Edit { buffer, cursor, col, .. } if *col == 0 => {
                    let (left, hi, right) = cursor_split(buffer, *cursor);
                    let w = pfx_w + buffer.chars().count();
                    let sec_style = app.theme.view_sec_head.add_modifier(Modifier::BOLD);
                    (vec![
                        Span::raw(ind),
                        Span::raw(sec_prefix),
                        Span::styled(left,  sec_style),
                        Span::styled(hi,    app.theme.item_selected_field),
                        Span::styled(right, sec_style),
                    ], w)
                }
                _ => {
                    let name: String = sec_display_name.chars().take(max_name_w).collect();
                    let w = pfx_w + name.chars().count();
                    (vec![Span::raw(ind), Span::raw(sec_prefix),
                          Span::styled(name, app.theme.view_sec_head.add_modifier(Modifier::BOLD))], w)
                }
            }
        } else {
            let name: String = sec_display_name.chars().take(max_name_w).collect();
            let w = pfx_w + name.chars().count();
            (vec![Span::raw(ind), Span::raw(sec_prefix),
                  Span::styled(name, app.theme.view_sec_head.add_modifier(Modifier::BOLD))], w)
        };
        if head_used < main_col_w {
            let pad = " ".repeat(main_col_w - head_used);
            if cursor_on_head && matches!(app.mode, Mode::Normal) {
                head_spans.push(Span::styled(pad, app.theme.item_selected_line));
            } else {
                head_spans.push(Span::raw(pad));
            }
        }

        // Right column header cells
        let right_head_vals: Vec<String> =
            right_cols.iter().enumerate().map(|(i, c)| head_name(app, lc + i, c)).collect();
        let right_active = if cursor_on_head { sec_active.filter(|&i| i >= lc).map(|i| i - lc) } else { None };
        let right_head_edit = head_cell_edit(right_active.map(|i| i + lc), &app.mode);
        let right_head_spans = col_cells(right_cols, &right_head_vals,
                                         right_active, right_head_edit, None, "", head_col_text_style, app.theme.item_selected_field);

        let mut row = left_head_spans;
        row.extend(head_spans);
        if !right_cols.is_empty() {
            if cursor_on_head && matches!(app.mode, Mode::Normal) {
                row.push(Span::styled(" ", app.theme.item_selected_line));
            } else {
                row.push(Span::raw(" "));
            }
        }
        row.extend(right_head_spans);
        if cursor_on_head && matches!(app.mode, Mode::Normal) {
            row.push(Span::styled(" ".repeat(total_body_w), app.theme.item_selected_line));
        }
        if cursor_on_head { cursor_first_line = lines.len(); cursor_line_found = true; }
        let head_first = lines.len();
        let head_line_style = if cursor_on_head && matches!(app.mode, Mode::Normal) {
            app.theme.item_selected_line
        } else {
            app.theme.view_head_bg
        };
        lines.push(Line::from(row).style(head_line_style));

        if cursor_on_head {
            if let Mode::Create { buffer, cursor } = &app.mode {
                let used  = ITEM_PREFIX.chars().count() + buffer.chars().count();
                let empty: Vec<String> = sec.columns.iter().map(|_| String::new()).collect();
                let left_empty  = &empty[..lc];
                let right_empty = &empty[lc..];
                let mut spans = col_cells(left_cols, left_empty, None, None, None, "\u{00B7}", app.theme.view_col_entry, app.theme.item_selected_field);
                spans.extend(input_row_spans(buffer, *cursor, app.theme.view_item, app.theme.item_selected_field));
                if used < main_col_w { spans.push(Span::raw(" ".repeat(main_col_w - used))); }
                if !right_cols.is_empty() { spans.push(Span::raw(" ")); }
                spans.extend(col_cells(right_cols, right_empty, None, None, None, "\u{00B7}", app.theme.view_col_entry, app.theme.item_selected_field));
                lines.push(Line::from(spans));
            }
            cursor_last_line = lines.len() - 1;
        }
        lmap.push((CursorPos::SectionHead(s_idx), head_first, lines.len() - 1));

        // ── Item rows ────────────────────────────────────────────────────
        for (i_idx, it) in sec.items.iter().enumerate() {
            let cursor_on_item = matches!(
                &app.cursor,
                CursorPos::Item { section: si, item: ii } if *si == s_idx && *ii == i_idx
            );
            // In Create mode the new item is what the user is working on; the anchor
            // item should lose its selection highlight immediately.
            let show_selected = cursor_on_item && !matches!(app.mode, Mode::Create { .. });

            let item_pfx   = if cursor_on_item && matches!(app.mode, Mode::ItemMove { .. }) {
                                 ITEM_MOVE_PREFIX
                             }
                             else if it.done { ITEM_DONE_PREFIX }
                             else if !it.has_note() { ITEM_PREFIX }
                             else { ITEM_NOTE_PREFIX };
            let pfx_w      = item_pfx.chars().count();
            let max_text_w = main_col_w.saturating_sub(pfx_w);

            // Cache the item text column width so app.rs navigation methods can use it.
            if cursor_on_item { app.item_wrap_width.set(max_text_w); }

            // Determine the text source for wrapping: buffer when editing col=0, else item.text.
            let editing_text = cursor_on_item && matches!(&app.mode, Mode::Edit { col, .. } if *col == 0);
            let wrap_src = if editing_text {
                if let Mode::Edit { buffer, .. } = &app.mode { buffer.as_str() } else { it.text.as_str() }
            } else {
                it.text.as_str()
            };
            let (wrapped_lines, wrap_starts) = word_wrap_lines(wrap_src, max_text_w);
            let n_text_rows = wrapped_lines.len();

            // Column values, outer per column and inner per assignment.  A date
            // column holds the one raw string; col_cells formats it via date_fmt.
            let all_vals_lines = &it.cells;

            // How many display rows does this item need?
            let n_col_rows = all_vals_lines.iter().map(|v| v.len().max(1)).max().unwrap_or(1);
            let n_rows     = n_text_rows.max(n_col_rows);

            // Which cell (if any) is in edit mode — only applies to row 0.
            let (item_active_col, item_cell_edit): (Option<usize>, Option<(&str, usize)>) =
                if cursor_on_item {
                    match &app.mode {
                        Mode::Edit { col, buffer, cursor, .. } if *col > 0 =>
                            (Some(col - 1), Some((buffer.as_str(), *cursor))),
                        Mode::Normal if app.col_cursor > 0 =>
                            (Some(app.col_cursor - 1), None),
                        _ => (None, None),
                    }
                } else {
                    (None, None)
                };

            // Autocomplete hint for standard-column edit cells (row 0 only).
            let autocomplete_hint: Option<String> =
                if cursor_on_item {
                    if let Mode::Edit { col, buffer, .. } = &app.mode {
                        if *col > 0 {
                            let col_idx = col - 1;
                            if app.col_at(col_idx).is_some_and(|c| c.date_fmt.is_none())
                            {
                                let col_cat_id = app.col_at(col_idx)
                                    .map(|c| c.cat_id).unwrap_or(0);
                                let trimmed = buffer.trim();
                                col_autocomplete_match(&app.categories, col_cat_id, trimmed)
                                    .map(|(_, name)| {
                                        let pfx = trimmed.chars().count();
                                        name.chars().skip(pfx).collect::<String>()
                                    })
                            } else { None }
                        } else { None }
                    } else { None }
                } else { None };

            let sec_item_active   = item_active_col;
            let left_item_active  = sec_item_active.filter(|&i| i < lc);
            let right_item_active = sec_item_active.filter(|&i| i >= lc).map(|i| i - lc);

            // Compute the edit cursor position once (doesn't vary by row).
            let edit_cursor_line_col: Option<(usize, usize)> = if editing_text {
                if let Mode::Edit { cursor, .. } = &app.mode {
                    Some(find_cursor_in_wrapped(&wrap_starts, &wrapped_lines, *cursor))
                } else { None }
            } else { None };

            // When the cursor sits at the end of a line that fills max_text_w exactly, a
            // trailing cursor-block space would overflow into the right columns.  Remap:
            //   • non-last line → show cursor at start of the next wrapped line
            //   • last line     → overlay the cursor on the last visible character
            let edit_cursor_display: Option<(usize, usize)> = edit_cursor_line_col.map(|(cl, cc)| {
                let lw = wrapped_lines[cl].chars().count();
                if cc >= lw && pfx_w + lw >= main_col_w {
                    if cl + 1 < n_text_rows       { (cl + 1, 0) }
                    else if lw > 0                { (cl, lw - 1) }
                    else                          { (cl, cc) }
                } else {
                    (cl, cc)
                }
            });

            if cursor_on_item { cursor_first_line = lines.len(); cursor_line_found = true; }
            let item_first = lines.len();
            for row_i in 0..n_rows {
                // Values for this sub-row (empty string if this column has fewer assignments).
                let left_vals_row: Vec<String> = all_vals_lines[..lc].iter()
                    .map(|v| v.get(row_i).cloned().unwrap_or_default())
                    .collect();
                let right_vals_row: Vec<String> = all_vals_lines[lc..].iter()
                    .map(|v| v.get(row_i).cloned().unwrap_or_default())
                    .collect();

                // Edit / active highlight applies to the focused sub-row.
                let (left_active, right_active, left_edit, right_edit, hint_ref) = if row_i == app.sub_row {
                    let le = item_cell_edit.filter(|_| left_item_active.is_some());
                    let re = item_cell_edit.filter(|_| right_item_active.is_some());
                    let h  = autocomplete_hint.as_deref();
                    (left_item_active, right_item_active, le, re, h)
                } else {
                    (None, None, None, None, None)
                };

                let col_text_style = if show_selected {
                    app.theme.item_selected_line
                } else {
                    app.theme.view_col_entry
                };
                let left_item_spans = col_cells(left_cols, &left_vals_row,
                                                left_active, left_edit,
                                                hint_ref.filter(|_| left_active.is_some()), "\u{00B7}", col_text_style, app.theme.item_selected_field);

                // Main column content: item text (word-wrapped) across rows.
                let is_text_row = row_i < n_text_rows;
                let line_text = if is_text_row { wrapped_lines[row_i].clone() } else { String::new() };
                let indent = if row_i == 0 { item_pfx.to_string() } else { " ".repeat(pfx_w) };

                let mut item_spans: Vec<Span<'static>> = if show_selected && is_text_row {
                    match &app.mode {
                        Mode::Normal | Mode::ItemMove { .. } => {
                            // Prefix (indent + icon) always gets line style; only the text gets field style.
                            let text_style = if app.col_cursor == 0 {
                                app.theme.item_selected_field
                            } else {
                                app.theme.item_selected_line
                            };
                            vec![
                                Span::styled(indent, app.theme.item_selected_line),
                                Span::styled(line_text, text_style),
                            ]
                        }
                        Mode::Edit { col, .. } if *col == 0 => {
                            let body_style = app.theme.view_bg.patch(app.theme.view_item);
                            if let Some((dcl, dcc)) = edit_cursor_display {
                                if row_i == dcl {
                                    let (left, hi, right) = cursor_split(&line_text, dcc);
                                    vec![
                                        Span::styled(indent, app.theme.item_selected_line),
                                        Span::styled(left,   body_style),
                                        Span::styled(hi,     app.theme.item_selected_field),
                                        Span::styled(right,  body_style),
                                    ]
                                } else {
                                    vec![Span::styled(indent, app.theme.item_selected_line),
                                         Span::styled(line_text, body_style)]
                                }
                            } else {
                                vec![Span::styled(indent, app.theme.item_selected_line),
                                     Span::styled(line_text, body_style)]
                            }
                        }
                        _ =>
                            vec![Span::styled(indent, app.theme.item_selected_line),
                                 Span::styled(line_text, app.theme.item_selected_line)],
                    }
                } else if is_text_row {
                    vec![Span::styled(indent, app.theme.view_item), Span::styled(line_text, app.theme.view_item)]
                } else {
                    vec![Span::raw(" ".repeat(main_col_w))]
                };
                // Pad to main_col_w.  cursor_extra accounts for the trailing cursor-block
                // space when the cursor is past the last char of a short line.
                let text_chars = if is_text_row {
                    let line_w = wrapped_lines[row_i].chars().count();
                    let cursor_extra = if let Some((dcl, dcc)) = edit_cursor_display {
                        if row_i == dcl && dcc >= line_w { 1 } else { 0 }
                    } else { 0 };
                    pfx_w + line_w + cursor_extra
                } else {
                    main_col_w
                };
                if text_chars < main_col_w {
                    let pad = " ".repeat(main_col_w - text_chars);
                    if show_selected {
                        item_spans.push(Span::styled(pad, app.theme.item_selected_line));
                    } else {
                        item_spans.push(Span::raw(pad));
                    }
                }

                let right_item_spans = col_cells(right_cols, &right_vals_row,
                                                 right_active, right_edit,
                                                 hint_ref.filter(|_| right_active.is_some()), "\u{00B7}", col_text_style, app.theme.item_selected_field);

                let mut row = left_item_spans;
                row.extend(item_spans);
                if !right_cols.is_empty() {
                    if show_selected {
                        row.push(Span::styled(" ", app.theme.item_selected_line));
                    } else {
                        row.push(Span::raw(" "));
                    }
                }
                row.extend(right_item_spans);
                if show_selected {
                    row.push(Span::styled(" ".repeat(total_body_w), app.theme.item_selected_line));
                }
                lines.push(Line::from(row));
            }

            if cursor_on_item {
                if let Mode::Create { buffer, cursor } = &app.mode {
                    let create_pfx_w = ITEM_PREFIX.chars().count();
                    let create_text_w = main_col_w.saturating_sub(create_pfx_w);
                    let (create_lines, create_starts) = word_wrap_lines(buffer, create_text_w);
                    let (cur_line, cur_col) = find_cursor_in_wrapped(&create_starts, &create_lines, *cursor);
                    // Remap cursor when it would overflow (same logic as edit mode above).
                    let (dcl, dcc) = {
                        let lw = create_lines[cur_line].chars().count();
                        if cur_col >= lw && create_pfx_w + lw >= main_col_w {
                            if cur_line + 1 < create_lines.len() { (cur_line + 1, 0) }
                            else if lw > 0                        { (cur_line, lw - 1) }
                            else                                  { (cur_line, cur_col) }
                        } else {
                            (cur_line, cur_col)
                        }
                    };
                    let empty: Vec<String> = sec.columns.iter().map(|_| String::new()).collect();
                    let left_empty  = &empty[..lc];
                    let right_empty = &empty[lc..];
                    for (row_i, line) in create_lines.iter().enumerate() {
                        let indent = if row_i == 0 { ITEM_PREFIX.to_string() } else { " ".repeat(create_pfx_w) };
                        let (left, hi, right) = if row_i == dcl {
                            cursor_split(line, dcc)
                        } else {
                            (line.clone(), String::new(), String::new())
                        };
                        let mut spans = if row_i == 0 {
                            col_cells(left_cols, left_empty, None, None, None, "\u{00B7}", app.theme.view_col_entry, app.theme.item_selected_field)
                        } else {
                            let blanks: Vec<String> = left_empty.iter().map(|_| String::new()).collect();
                            col_cells(left_cols, &blanks, None, None, None, "\u{00B7}", app.theme.view_col_entry, app.theme.item_selected_field)
                        };
                        spans.push(Span::styled(indent, app.theme.view_item));
                        spans.push(Span::styled(left,   app.theme.view_item));
                        if !hi.is_empty() || row_i == dcl {
                            spans.push(Span::styled(
                                if hi.is_empty() { " ".to_string() } else { hi },
                                app.theme.item_selected_field,
                            ));
                        }
                        spans.push(Span::styled(right, app.theme.view_item));
                        let cursor_extra = if row_i == dcl && dcc >= line.chars().count() { 1 } else { 0 };
                        let used = create_pfx_w + line.chars().count() + cursor_extra;
                        if used < main_col_w { spans.push(Span::raw(" ".repeat(main_col_w - used))); }
                        if !right_cols.is_empty() { spans.push(Span::raw(" ")); }
                        let right_blanks: Vec<String> = right_empty.iter().map(|_| String::new()).collect();
                        spans.extend(col_cells(right_cols, &right_blanks, None, None, None, "\u{00B7}", app.theme.view_col_entry, app.theme.item_selected_field));
                        lines.push(Line::from(spans));
                    }
                }
            }
            if cursor_on_item { cursor_last_line = lines.len() - 1; }
            lmap.push((CursorPos::Item { section: s_idx, item: i_idx }, item_first, lines.len() - 1));
        }

        // Blank line between sections
        if display_pos + 1 < doc.sections.len() {
            lines.push(Line::from(""));
        }
    }

    // Compute scroll offset to keep the cursor row visible.
    let mut off = app.scroll_offset.get();
    if cursor_line_found && body_h > 0 {
        if cursor_first_line < off {
            off = cursor_first_line;
        }
        if cursor_last_line >= off + body_h {
            off = cursor_last_line + 1 - body_h;
            // Don't scroll so far that cursor_first_line goes off the top.
            if cursor_first_line < off { off = cursor_first_line; }
        }
    }
    app.scroll_offset.set(off);
    app.cursor_line.set(cursor_first_line);
    app.body_height.set(body_h);
    *app.line_map.borrow_mut() = lmap;
    let visible: Vec<Line> = lines.into_iter().skip(off).take(body_h).collect();
    frame.render_widget(Paragraph::new(visible).style(app.theme.view_bg), body_inner);


    // ── Column form modal ─────────────────────────────────────────────────
    let show_form = matches!(app.col_mode, ColMode::Form { .. } | ColMode::Choices { .. });
    if show_form {
        let (head_cat_idx, width_buf, width_cur, position, insert_in, active_field) = match &app.col_mode {
            ColMode::Form { head_cat_idx, width_buf, width_cur, position, insert_in, active_field, .. } |
            ColMode::Choices { head_cat_idx, width_buf, width_cur, position, insert_in, active_field, .. } =>
                (*head_cat_idx, width_buf.as_str(), *width_cur, *position, *insert_in, *active_field),
            _ => unreachable!(),
        };

        // One row taller than it was: `Insert in` has come off the fixed line
        // at the foot and become a setting of its own.
        let modal_rect = centered_rect(64, 10, area);
        frame.render_widget(Clear, modal_rect);

        // One name, and not the one it shared.  This box served the View >
        // Column > Properties menu entry as well until that entry was pointed
        // at the properties box F6 opens, which left two dialogs titled
        // "Column Properties" doing two different jobs.
        let title = " Column Add ";
        // The F3 picker draws over this box and stays `ColMode::Choices`, which
        // `show_form` keeps this form drawn under.  Unguarded, the form named
        // the picker's own keys: the Head field's tree says F2 and F6, and both
        // appeared along this border with the picker's box punched through the
        // middle of them.
        let form_focused = matches!(app.col_mode, ColMode::Form { .. });
        let block = Block::default().borders(Borders::ALL)
            .border_type(BorderType::Double)
            .title(title)
            .title_bottom(
                super::box_footer(app, form_focused, "ENTER when done, ESC to cancel",
                                  modal_rect.width)
                    .alignment(Alignment::Center),
            )
            .style(app.theme.dialog_border);
        frame.render_widget(block.clone(), modal_rect);
        let inner = block.inner(modal_rect);

        let flat = flatten_cats(&app.categories);
        let cat_name = head_cat_idx
            .and_then(|i| flat.get(i))
            .map(|c| c.name.as_str())
            .unwrap_or("");

        let rev        = app.theme.item_selected_field;
        let dlabel     = app.theme.dialog_label;
        let dlabel_sel = app.theme.dialog_label_sel;

        // Only the form gates its width; the Choices picker overlaid on it has
        // no such flag, and a field under an open picker is not being typed
        // into, so false is the right answer for it.
        let form_editing = matches!(&app.col_mode, ColMode::Form { editing: true, .. });

        // Head — fully highlighted when active; show at least one space when blank
        let head_line = {
            let head_active = active_field == ColFormField::Head;
            let label = Span::styled(" Column head:  ", if head_active { dlabel_sel } else { dlabel });
            if head_active {
                let display = if cat_name.is_empty() { " " } else { cat_name };
                Line::from(vec![label, Span::styled(display.to_string(), rev)])
            } else {
                Line::from(vec![label, Span::raw(cat_name.to_string())])
            }
        };

        // Width — the whole value while the cursor is merely on it, a caret
        // once F2 has opened it, as in every other box with a typed setting.
        // It used to be the whole value in both states, so there was no way to
        // see that the digits were open or where the next one would land.
        //
        // The field is one column wider than the value because the box pads
        // nothing: that column is where the caret sits past the end.
        let width_line = {
            let width_active = active_field == ColFormField::Width;
            let label = Span::styled(" Width:        ", if width_active { dlabel_sel } else { dlabel });
            if width_active {
                let field_w = width_buf.chars().count() + 1;
                let mut spans = vec![label];
                spans.extend(super::setting_value_spans(
                    width_buf, width_cur, 0, field_w, form_editing, rev));
                Line::from(spans)
            } else {
                Line::from(vec![label, Span::raw(width_buf.to_string())])
            }
        };

        // Insert in — Agenda puts it above Position, and it is the setting
        // that decides whether the other sections get this column at all.
        let insert_line = {
            let ins_active = active_field == ColFormField::InsertIn;
            let label = Span::styled(" Insert in:    ", if ins_active { dlabel_sel } else { dlabel });
            if ins_active {
                Line::from(vec![label, Span::styled(insert_in.label(), rev)])
            } else {
                Line::from(vec![label, Span::raw(insert_in.label())])
            }
        };

        // Position — only shown (and focusable) when adding
        let pos_label = match position {
            ColPos::Right => "Right of current column",
            ColPos::Left  => "Left of current column",
        };
        let position_line = {
            let pos_active = active_field == ColFormField::Position;
            let label = Span::styled(" Position:     ", if pos_active { dlabel_sel } else { dlabel });
            if pos_active {
                Line::from(vec![label, Span::styled(pos_label, rev)])
            } else {
                Line::from(vec![label, Span::raw(pos_label)])
            }
        };

        let form_lines = vec![
            Line::from(""),
            head_line,
            width_line,
            insert_line,
            position_line,
            Line::from(vec![Span::styled(" Format:       ", dlabel), Span::raw("Name only")]),
            Line::from(""),
            Line::from(" Category type: Standard"),
        ];

        frame.render_widget(Paragraph::new(form_lines).style(app.theme.dialog), inner);
    }

    // ── Choices picker overlay ────────────────────────────────────────────
    // The two-value settings: a fixed short list, so no header, search or
    // create row.  Position and Insert in share the overlay and differ only in
    // what they list.
    if let ColMode::Choices { picker_cursor, picker_scroll,
                              kind: kind @ (ChoicesKind::Position | ChoicesKind::InsertIn), .. }
        = &app.col_mode {
        let rev = app.theme.item_selected_field;
        let stored_scroll = *picker_scroll;

        let lines: Vec<Line> = {
            let opts: Vec<&str> = match kind {
                ChoicesKind::InsertIn => ColScope::ALL.iter().map(|s| s.label()).collect(),
                _ => vec!["Right of current column", "Left of current column"],
            };
            opts.iter().enumerate().map(|(i, &label)| {
                let text = format!(" {}", label);
                if i == *picker_cursor {
                    Line::from(Span::styled(text, rev))
                } else {
                    Line::from(Span::raw(text))
                }
            }).collect()
        };

        let picker_h = (lines.len() as u16 + 2).min(area.height.saturating_sub(4)).max(4);
        let picker_rect = centered_rect(40, picker_h, area);
        frame.render_widget(Clear, picker_rect);

        let block = Block::default().borders(Borders::ALL)
            .title(" Choices ").style(app.theme.dialog_border);
        frame.render_widget(block.clone(), picker_rect);
        let inner = block.inner(picker_rect);

        // Scroll so picker_cursor is visible (lazy scroll)
        let visible = inner.height as usize;
        let offset  = stored_scroll_start(stored_scroll, *picker_cursor, visible);
        app.list_view.publish(visible, offset);

        let visible_lines: Vec<Line> = lines.into_iter()
            .skip(offset)
            .take(visible)
            .collect();

        frame.render_widget(Paragraph::new(visible_lines).style(app.theme.dialog), inner);
    }

    // ── Column-head category picker: F3 on the Column form Head field ────────
    // Both pick a category from the same list, so they share one overlay and
    // differ only in the title.
    let cat_picker = match &app.col_mode {
        ColMode::Choices { kind: ChoicesKind::Category, picker_cursor, picker_scroll,
                           confirm_delete, .. } =>
            Some((*picker_cursor, *picker_scroll, *confirm_delete, " Choices ")),
        ColMode::QuickAdd { position, picker_cursor, picker_scroll, confirm_delete } =>
            Some((*picker_cursor, *picker_scroll, *confirm_delete, match position {
                ColPos::Right => " Add Column Right ",
                ColPos::Left  => " Add Column Left ",
            })),
        _ => None,
    };
    if let Some((pc, stored_scroll, confirm_delete, box_title)) = cat_picker {
        let rev  = app.theme.item_selected_field;
        let dim  = Style::default().add_modifier(Modifier::DIM);
        let flat = flatten_cats(&app.categories);

        // Header line: search or instruction
        let header_text = if let Some(buf) = &app.cat_search {
            format!(" Search for: {}", buf)
        } else {
            " Select category for column head".to_string()
        };

        // Build scrollable category rows (may include an inline create row)
        let in_create = matches!(app.cat_state.mode, CatMode::Create { .. });
        let mut cat_lines: Vec<Line<'static>> = Vec::new();

        if flat.is_empty() {
            if let CatMode::Create { buffer, cursor: buf_cur, .. } = &app.cat_state.mode {
                let (left, hi, right) = cursor_split(buffer, *buf_cur);
                cat_lines.push(Line::from(vec![
                    Span::raw("   "),
                    Span::raw(left), Span::styled(hi, rev), Span::raw(right),
                ]));
            } else {
                cat_lines.push(Line::from(Span::styled(
                    " (no categories \u{2014} press INS to add)", dim,
                )));
            }
        } else {
            for (i, cat) in flat.iter().enumerate() {
                let note_ind = cat_note_indicator(&app.categories, cat.id);
                let is_cur = i == pc;
                cat_lines.push(Line::from(vec![
                    Span::raw(catmgr::picker_prefix(cat.depth, cat.kind, note_ind)),
                    if is_cur { Span::styled(cat.name.clone(), rev) }
                    else      { Span::raw(cat.name.clone()) },
                ]));

                // Inline create row appears after the cursor row
                if is_cur {
                    if let CatMode::Create { buffer, cursor: buf_cur, insert, .. } = &app.cat_state.mode {
                        let d = if insert.is_child() { cat.depth + 1 } else { cat.depth };
                        let cr_indent = " ".repeat(d * 2 + 1);
                        let (left, hi, right) = cursor_split(buffer, *buf_cur);
                        cat_lines.push(Line::from(vec![
                            Span::raw(format!("{}  ", cr_indent)),
                            Span::raw(left), Span::styled(hi, rev), Span::raw(right),
                        ]));
                    }
                }
            }
        }

        // Box sizing: +3 = 2 borders + 1 header line.
        const MAX_ROWS: usize = 20;
        let n = cat_lines.len();
        let picker_h = (n.min(MAX_ROWS) as u16 + 3).min(area.height.saturating_sub(4)).max(5);
        let picker_rect = centered_rect(44, picker_h, area);
        frame.render_widget(Clear, picker_rect);

        // This border was blank, the bar alone saying that F2 renames a
        // category and F6 opens its properties -- and, with a search open,
        // that F7 and F8 step through the matches.
        let block = Block::default().borders(Borders::ALL)
            .title(box_title)
            .title_bottom(super::box_footer(app, !confirm_delete, "ENTER to accept, ESC to cancel", picker_rect.width)
                .alignment(Alignment::Center))
            .style(app.theme.dialog_border);
        frame.render_widget(block.clone(), picker_rect);
        let inner = block.inner(picker_rect);

        let list_h  = inner.height.saturating_sub(1) as usize;
        // If a create row follows cursor, need to keep it visible too; use as the bottom anchor.
        let bottom  = if in_create { pc + 1 } else { pc };
        // Lazy scroll: start from stored_scroll, clamped so bottom (and cursor) stay
        // visible, and never past the last page so a short list cannot scroll at all.
        let offset  = stored_scroll.min(pc)
            .max(bottom.saturating_sub(list_h.saturating_sub(1)))
            .min(n.saturating_sub(list_h));
        app.list_view.publish(list_h, offset);

        let mut all_lines = vec![Line::from(Span::raw(header_text))];
        all_lines.extend(cat_lines.into_iter().skip(offset).take(list_h));
        frame.render_widget(Paragraph::new(all_lines).style(app.theme.dialog), inner);

        // ── Delete confirmation overlay ───────────────────────────────────
        if confirm_delete {
            let cat_name = flat.get(pc).map(|e| e.name.as_str()).unwrap_or("?");
            let rev = app.theme.item_selected_field;
            // Make the dialog wide enough to show the category name.
            let msg = format!("Discard \"{}\"?", cat_name);
            let dlg_w = (msg.chars().count() + 4).max(30).min(area.width as usize) as u16;
            let dlg_rect = centered_rect(dlg_w, 5, area);
            frame.render_widget(Clear, dlg_rect);
            let dlg_block = Block::default().borders(Borders::ALL)
                .border_type(BorderType::Plain)
                .title(" Discard Category? ").style(app.theme.dialog_border);
            frame.render_widget(dlg_block.clone(), dlg_rect);
            let dlg_inner = dlg_block.inner(dlg_rect);
            let iw = dlg_inner.width as usize;
            let mpad = (iw.saturating_sub(msg.chars().count())) / 2;
            let yes_label = " Yes ";
            let no_label  = " No  ";
            let gap  = iw.saturating_sub(yes_label.chars().count() + no_label.chars().count() + 2);
            let lpad = gap / 2;
            frame.render_widget(Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::raw(format!("{}{}", " ".repeat(mpad), msg))),
                Line::from(vec![
                    Span::raw(" ".repeat(lpad)),
                    Span::styled(yes_label, rev),
                    Span::raw("  "),
                    Span::raw(no_label),
                ]),
            ]).style(app.theme.dialog), dlg_inner);
        }
    }

    // ── Column Properties modal ───────────────────────────────────────────────
    if let ColMode::Props { head_buf, head_cur, head_scroll, width_buf, width_cur, width_scroll,
                            pattern_buf, pattern_cur, pattern_scroll,
                            format, date_fmt, active_field, is_date, editing, linked, .. } = &app.col_mode {
        // A pattern says the whole cell, so the six settings under
        // `Display date and/or time` are not settings at all while it is on:
        // the clock, both separators, the day of week and the date code are
        // all things the pattern itself spells out.  Leaving them drawn
        // would offer two ways to ask for the same thing.
        let custom = app.col_props_custom_p();
        // Agenda's two boxes, counted off the screenshots: a blank, the two
        // paired rows, a blank and Format for a Standard column; the same top
        // plus a rule, the date block's heading, its four rows and the sample
        // for a Date one.
        // One height for a Date column whether or not a pattern is on: the
        // settings a pattern replaces leave blank space behind rather than
        // shrinking the box under the cursor.
        let modal_h = if *is_date { 17u16 } else { 8u16 };
        let modal_rect = centered_rect(66, modal_h, area);
        frame.render_widget(Clear, modal_rect);

        let block = Block::default().borders(Borders::ALL)
            .border_type(BorderType::Double)
            .title(" Column Properties ")
            .title_bottom(
                super::box_footer(app, true, "ENTER when done, ESC to cancel", modal_rect.width)
                    .alignment(Alignment::Center),
            )
            .style(app.theme.dialog_border);
        frame.render_widget(block.clone(), modal_rect);
        let inner = block.inner(modal_rect);

        let rev        = app.theme.item_selected_field;
        let dlabel     = app.theme.dialog_label;
        let dlabel_sel = app.theme.dialog_label_sel;

        // Helper: field value span (REVERSED when active; label styled dlabel/dlabel_sel)
        // Columns, fixed once so that every row of the box lines up, which is
        // what Agenda does.  The two top-right labels are right-aligned on
        // their colon and their values begin together at `RVAL`; the date
        // block's own right-hand pair uses the same value column.
        let inner_w = inner.width as usize;
        const LVAL: usize = 28;   // every left-hand value in the box
        const RLAB: usize = 38;   // the date block's right-hand label
        let  rval:  usize = inner_w.saturating_sub(9);   // and every right-hand value

        let field_span = |label: String, val: String, af: PropsField, target: PropsField| -> Vec<Span<'static>> {
            let active = af == target;
            if active {
                vec![Span::styled(label, dlabel_sel), Span::styled(val, rev)]
            } else {
                vec![Span::styled(label, dlabel), Span::raw(val)]
            }
        };

        // Column head — editable text with cursor
        let head_line = {
            let head_active = *active_field == PropsField::Head;
            let label = Span::styled(" Column head:  ", if head_active { dlabel_sel } else { dlabel });
            let cat_type = if *is_date { "Date" } else { "Standard" };
            // Right-aligned on the colon, so it and `Link with other
            // sections:` below line their values up at `rval`.
            let type_col = rval.saturating_sub(1 + "Category type:".len());
            let head_field_w = type_col.saturating_sub(" Column head:  ".len());
            let mut spans = vec![label];
            if head_active {
                spans.extend(super::setting_value_spans(head_buf, *head_cur, *head_scroll, head_field_w, *editing, rev));
            } else {
                let displayed: String = head_buf.chars().take(head_field_w).collect();
                let pad = head_field_w.saturating_sub(displayed.chars().count());
                spans.push(Span::raw(format!("{}{}", displayed, " ".repeat(pad))));
            }
            pad_spans_to(&mut spans, type_col);
            // Read-only -- Category type is not reachable yet -- but Agenda
            // draws it in the same two colours as the settings around it.
            spans.push(Span::styled("Category type:", dlabel));
            spans.push(Span::raw(format!(" {}", cat_type)));
            Line::from(spans)
        };

        // Width, and beside it Link with other sections.  Agenda pairs them
        // on one row the way it pairs Column head with Category type, rather
        // than giving Link a row of its own.
        let width_line = {
            let width_active = *active_field == PropsField::Width;
            let label = Span::styled(" Width:        ", if width_active { dlabel_sel } else { dlabel });
            let link_col = rval.saturating_sub(1 + "Link with other sections:".len());
            let width_field_w = link_col.saturating_sub(" Width:        ".len());
            let mut spans = vec![label];
            if width_active {
                spans.extend(super::setting_value_spans(width_buf, *width_cur, *width_scroll, width_field_w, *editing, rev));
            } else {
                spans.push(Span::raw(width_buf.clone()));
            }
            pad_spans_to(&mut spans, link_col);
            spans.extend(field_span("Link with other sections: ".to_string(),
                                    if *linked { "Yes" } else { "No" }.to_string(),
                                    *active_field, PropsField::Link));
            Line::from(spans)
        };

        // Format field (Standard columns only)
        let format_line = if !*is_date {
            let fmt_label = match format {
                ColFormat::NameOnly       => "Name only",
                ColFormat::ParentCategory => "Parent:Category",
                ColFormat::Ancestor       => "Ancestor",
                ColFormat::Star           => "*  (Star)",
                ColFormat::YesNo          => "Yes/No",
                ColFormat::CategoryNote   => "Category note",
            };
            let fmt_spans = field_span(" Format:       ".to_string(), fmt_label.to_string(),
                                       *active_field, PropsField::Format);
            Some(Line::from(fmt_spans))
        } else {
            None
        };

        let mut form_lines: Vec<Line<'static>> = vec![
            Line::from(""),
            head_line,
            width_line,
        ];
        // A blank between the pair above and Format, as in the screenshot.
        if let Some(fl) = format_line {
            form_lines.push(Line::from(""));
            form_lines.push(fl);
            form_lines.push(Line::from(""));
        }

        if *is_date {
            if let Some(fmt) = date_fmt {
                // Agenda's own four labels, from the one table that also
                // drives F3's list and the arrow keys.
                // Just `Custom` on this row: the pattern has a row of its
                // own below, and showing it twice meant showing it stale --
                // the setting only takes the typed pattern on ENTER.
                let disp_label = match &fmt.display {
                    DateDisplay::Custom(_) => "Custom".to_string(),
                    d => DISPLAYS.iter().find(|(_, x)| x == d)
                                 .map_or("?".to_string(), |(l, _)| l.to_string()),
                };
                let clock_label = match fmt.clock {
                    Clock::Hr12 => "12 hr",
                    Clock::Hr24 => "24 hr",
                };
                // The bare code, as Agenda writes it.  It used to be spelt
                // `MM/DD/YY`, with a separator baked into the label that
                // contradicted the Date separator setting next to it.
                let code_label = date_code_label(&fmt.code);
                let dow_label   = if fmt.show_dow  { "Yes" } else { "No" };
                let ampm_label  = if fmt.show_ampm { "Yes" } else { "No" };
                let dsep_label  = DATE_SEPS.iter().find(|(_, c)| *c == fmt.date_sep)
                                            .map_or("?", |(l, _)| *l).to_string();
                let tsep_label  = TIME_SEPS.iter().find(|(_, t)| *t == fmt.time_sep)
                                            .map_or("?", |(l, _)| *l).to_string();

                let sample = format_date_value("2026-03-04 15:16:00", fmt);

                // A rule under the two shared rows, then the date block's
                // own heading, centred.  Both are Agenda's.
                form_lines.push(Line::from("\u{2500}".repeat(inner_w)));
                form_lines.push(centred("Date Column Properties", inner_w));
                // A live indicator, not a caption: it says whether the block
                // below still holds what the file's defaults say.  Those
                // defaults are the compiled-in ones until File Properties
                // grows the global date settings to hold them.
                form_lines.push(centred(
                    if app.col_props_on_defaults() { "(Global defaults)" } else { "(Local settings)" },
                    inner_w));
                form_lines.push(Line::from(""));

                // Every left-hand value starts at LVAL, every right-hand
                // label at RLAB and every right-hand value at `rval`, so the
                // four rows below read as two columns rather than as four
                // ragged ones.  They were laid out with hand-counted padding
                // before, which lined up none of them.
                let left  = |l: &str| pad_label(l, LVAL);
                let right = |l: &str| pad_label(l, rval.saturating_sub(RLAB));

                form_lines.push(Line::from(field_span(
                    left(" Display date and/or time:"), disp_label.clone(),
                    *active_field, PropsField::DateDisplay)));

                if custom {
                    // The pattern, and then nothing else: the Formatted
                    // Sample below is the only live check that it says what
                    // was meant, which is why it is kept.
                    let on = *active_field == PropsField::Pattern;
                    let mut spans = vec![Span::styled(
                        pad_label(" Pattern:", LVAL), if on { dlabel_sel } else { dlabel })];
                    let w = inner_w.saturating_sub(LVAL + 1);
                    if on {
                        spans.extend(super::setting_value_spans(
                            pattern_buf, *pattern_cur, *pattern_scroll, w, *editing, rev));
                    } else {
                        spans.push(Span::raw(pattern_buf.clone()));
                    }
                    form_lines.push(Line::from(spans));
                    // Off the buffer, not off the setting, so it answers
                    // every keystroke.  It is the only live check that a
                    // pattern says what was meant, which is the whole
                    // reason for keeping it on this version of the box.
                    let live = DateFmt {
                        display: DateDisplay::Custom(pattern_buf.clone()),
                        ..fmt.clone()
                    };
                    let live_sample = format_date_value("2026-03-04 15:16:00", &live);
                    // The three setting rows the pattern stands in for are
                    // left blank, so the sample keeps the row it has on the
                    // other version of this box instead of jumping up it.
                    for _ in 0..3 { form_lines.push(Line::from("")); }
                    form_lines.push(centred("Formatted Sample", inner_w));
                    form_lines.push(centred(&live_sample, inner_w));
                    form_lines.push(Line::from(""));
                    frame.render_widget(Paragraph::new(form_lines).style(app.theme.dialog), inner);
                    return;
                }

                // "(Only if Clock set to 12 hr)": on a 24 hr clock Show
                // am/pm is not a setting at all, so its half of the row goes
                // with it rather than standing there inert.
                let ampm_shown = fmt.clock == Clock::Hr12;
                for (llab, lval, ltgt, right_cell) in [
                    (" Show day of week:", dow_label.to_string(), PropsField::ShowDow,
                     Some(("Clock:", clock_label.to_string(), PropsField::Clock))),
                    (" Date format:",     code_label.to_string(), PropsField::DateFmtCode,
                     ampm_shown.then(|| ("Show am/pm:", ampm_label.to_string(), PropsField::ShowAmPm))),
                    (" Date separator:",  dsep_label.clone(),     PropsField::DateSep,
                     Some(("Time separator:", tsep_label.clone(), PropsField::TimeSep))),
                ] {
                    let mut spans = field_span(left(llab), lval, *active_field, ltgt);
                    if let Some((rlab, rvl, rtgt)) = right_cell {
                        pad_spans_to(&mut spans, RLAB);
                        spans.extend(field_span(right(rlab), rvl, *active_field, rtgt));
                    }
                    form_lines.push(Line::from(spans));
                }

                form_lines.push(Line::from(""));
                form_lines.push(centred("Formatted Sample", inner_w));
                form_lines.push(centred(&sample, inner_w));
            }
        }

        frame.render_widget(Paragraph::new(form_lines).style(app.theme.dialog), inner);
    }

    // ── Calendar modal ────────────────────────────────────────────────────────
    if let ColMode::Calendar { year, month, day, hour, min, sec } = &app.col_mode {
        render_calendar(frame, app, area, *year, *month, *day, Some((*hour, *min, *sec)));
    }

    // ── SetTime modal ─────────────────────────────────────────────────────────
    if let ColMode::SetTime { year, month, day, hour_buf, min_buf, sec_buf, active, .. } = &app.col_mode {
        let rev = app.theme.item_selected_field;

        let st_rect = centered_rect(28, 7, area);
        frame.render_widget(Clear, st_rect);
        let block = Block::default().borders(Borders::ALL)
            .title(" Set Time ").style(app.theme.dialog_border);
        frame.render_widget(block.clone(), st_rect);
        let inner = block.inner(st_rect);

        let date_line = Line::from(Span::raw(
            format!(" Date: {:04}-{:02}-{:02}", year, month, day)
        ));

        let make_field = |buf: &str, field: TimeField| -> Span<'static> {
            let s = format!("{:>2}", buf);
            if *active == field { Span::styled(s, rev) } else { Span::raw(s) }
        };

        let time_line = Line::from(vec![
            Span::raw(" Time: "),
            make_field(hour_buf, TimeField::Hour),
            Span::raw(":"),
            make_field(min_buf, TimeField::Min),
            Span::raw(":"),
            make_field(sec_buf, TimeField::Sec),
        ]);

        let help_line = Line::from(Span::raw(
            " \u{2190}\u{2192} field   ENTER saves   ESC cancels"
        ));

        frame.render_widget(Paragraph::new(vec![
            Line::from(""),
            date_line,
            Line::from(""),
            time_line,
            Line::from(""),
            help_line,
        ]).style(app.theme.dialog), inner);
    }

    // ── Sub-category picker (F3 on standard column) ───────────────────────────
    if let ColMode::SubPick { col_idx, picker_cursor, picker_scroll } = &app.col_mode {
        let col_idx       = *col_idx;
        let picker_cursor = *picker_cursor;
        let stored_scroll = *picker_scroll;

        // Build the list: column head first, then all descendants.
        let all_cats  = flatten_cats(&app.categories);
        let head_id   = app.col_at(col_idx).map(|c| c.cat_id).unwrap_or(0);
        let head_entry = all_cats.iter().find(|e| e.id == head_id);
        let (head_path, head_depth) = match head_entry {
            Some(h) => (h.path.clone(), h.depth),
            None    => return,
        };
        let flat_subs: Vec<&crate::app::FlatCat> = all_cats.iter()
            .filter(|e| e.id == head_id || e.path.starts_with(&head_path))
            .collect();

        // Current item: global index and its assigned values.
        let (item_text, item_vals, cond_cats) = match &app.cursor {
            CursorPos::Item { section, item } => {
                let gi = visible_item_indices(&app.items, &app.view, *section, &app.categories)
                    .get(*item).copied();
                let it = gi.and_then(|gi| app.items.get(gi));
                (
                    it.map(|i| i.text.as_str()).unwrap_or(""),
                    it.map(|i| &i.values),
                    it.map(|i| &i.cond_cats),
                )
            }
            _ => ("", None, None),
        };
        let empty_vals  = std::collections::HashMap::new();
        let empty_conds = std::collections::HashSet::new();
        let item_vals   = item_vals.unwrap_or(&empty_vals);
        let cond_cats   = cond_cats.unwrap_or(&empty_conds);

        let rev  = app.theme.item_selected_field;
        let bold = Style::default().add_modifier(Modifier::BOLD);

        let in_create = matches!(app.cat_state.mode, CatMode::Create { .. });

        // Scroll window: same 16-row limit as Assignment Profile.
        //
        // The box is as tall as the list and stays that tall while the inline
        // create row is up: it grew by a row on Ins until this commit, and
        // because it is centred the whole dialog shifted half a row under the
        // cursor as well.  The input row takes a category row's place instead.
        // The floor of two is so a head with no children still has a row to
        // put it on.
        let rows    = flat_subs.len().min(SUB_PICK_ROWS).max(2);
        let visible = (if in_create { rows - 1 } else { rows }).min(flat_subs.len());

        // Where the inline create row goes, placed as the Category Manager
        // places it: O before the cursor row, a child straight after it, and o
        // after the last row of the cursor's own subtree -- which is where the
        // category itself lands, Below meaning the cursor's next sibling.  The
        // row was drawn after the cursor whatever the direction until this
        // commit, so O put its input row below the cursor and read as o.
        let (create_before, create_after) = match &app.cat_state.mode {
            CatMode::Create { insert: CatInsert::Above, .. } =>
                (Some(picker_cursor), None),
            CatMode::Create { insert, .. } if insert.is_child() =>
                (None, Some(picker_cursor)),
            CatMode::Create { .. } => {
                let last = flat_subs.get(picker_cursor).map_or(picker_cursor, |cur| {
                    flat_subs.iter().enumerate().rev()
                        .find(|(_, e)| e.path.starts_with(&cur.path))
                        .map_or(picker_cursor, |(i, _)| i)
                });
                (None, Some(last))
            }
            _ => (None, None),
        };
        // The window has to hold the input row, which for o can sit several
        // rows below the cursor -- as far below as the cursor's subtree is deep.
        let anchor  = create_after.unwrap_or(picker_cursor).max(picker_cursor);
        // Never further down than the last windowful: a window past the end of
        // the list draws blank rows at the bottom with rows still above the top,
        // whatever the stored scroll says.  It can say anything, because it was
        // stored against a window of a different height -- the create row makes
        // this one a row shorter while it is up.
        let start   = stored_scroll_start(stored_scroll, anchor, visible)
            .min(flat_subs.len().saturating_sub(visible));
        app.list_view.publish(visible, start);

        let box_h    = (rows + 3) as u16;
        let box_w    = 50u16;
        let dlg_rect = centered_rect(box_w, box_h, area);
        frame.render_widget(Clear, dlg_rect);
        let block = Block::default()
            .borders(Borders::ALL)
            .title_top(Line::from(" Select Category ").alignment(Alignment::Center))
            .title_bottom(super::box_footer(app, true, "ENTER to accept", dlg_rect.width).alignment(Alignment::Center))
            .style(app.theme.dialog_border);
        frame.render_widget(block.clone(), dlg_rect);
        let inner = block.inner(dlg_rect);

        // Header line: the search prompt while searching, else a bold description.
        let header = match &app.cat_search {
            Some(buf) => format!(" Search for: {}", buf),
            None      => format!(" Select categories for \"{}\"", item_text),
        };
        let mut cat_lines: Vec<Line<'static>> = vec![
            Line::from(Span::styled(header, bold)),
        ];

        // The input row is the same wherever it lands, so build it once.  It is
        // indented by where the category will land rather than by the row above
        // it: on the head row Ins makes a child, and drawing it flush with the
        // head said it was making a sibling -- which the column could never show.
        let create_row: Option<Line<'static>> = match &app.cat_state.mode {
            CatMode::Create { buffer, cursor: buf_cur, insert } => {
                let base = flat_subs.get(picker_cursor)
                    .map_or(0, |e| e.depth.saturating_sub(head_depth));
                let d = if insert.is_child() { base + 1 } else { base };
                let (left, hi, right) = cursor_split(buffer, *buf_cur);
                Some(Line::from(vec![
                    // Line the input row up under the names above it.
                    Span::raw(format!("   \u{2502}{}", " ".repeat(d * 2 + 3))),
                    Span::raw(left), Span::styled(hi, rev), Span::raw(right),
                ]))
            }
            _ => None,
        };

        for (i, e) in flat_subs.iter().enumerate().skip(start).take(visible) {
            if Some(i) == create_before {
                if let Some(l) = create_row.clone() { cat_lines.push(l); }
            }
            let assigned = item_vals.contains_key(&e.id);
            let is_cond  = cond_cats.contains(&e.id);
            let marker   = match (assigned, is_cond) {
                (true,  true)  => "*c",
                (true,  false) => "* ",
                (false, _)     => "  ",
            };
            let note_ind = cat_note_indicator(&app.categories, e.id);
            // Indent relative to the column head (head = 0, children = 1, etc.).
            let rel_depth = e.depth.saturating_sub(head_depth);
            let highlighted = i == picker_cursor;
            let pfx = Span::raw(format!(" {}\u{2502}{}", marker,
                catmgr::picker_prefix(rel_depth, e.kind, note_ind)));
            if highlighted {
                match &app.cat_state.mode {
                    CatMode::Edit { buffer, cursor: buf_cur } => {
                        let (left, hi, right) = cursor_split(buffer, *buf_cur);
                        cat_lines.push(Line::from(vec![
                            pfx,
                            Span::raw(left), Span::styled(hi, rev), Span::raw(right),
                        ]));
                    }
                    // Shown plain; the input row is pushed by create_before or
                    // create_after, which know where the category is going.
                    CatMode::Create { .. } => {
                        cat_lines.push(Line::from(vec![pfx, Span::raw(e.name.clone())]));
                    }
                    _ => {
                        cat_lines.push(Line::from(vec![pfx, Span::styled(e.name.clone(), rev)]));
                    }
                }
            } else {
                cat_lines.push(Line::from(vec![pfx, Span::raw(e.name.clone())]));
            }
            if Some(i) == create_after {
                if let Some(l) = create_row.clone() { cat_lines.push(l); }
            }
        }
        // The spare row the floor above reserved, when the head has no children
        // yet and so has nothing for the create row to borrow.  Saying what the
        // row is for beats leaving it blank.
        if !in_create && flat_subs.len() < rows {
            cat_lines.push(Line::from(Span::styled(
                " (no sub-categories \u{2014} press INS to add one)",
                Style::default().add_modifier(Modifier::DIM),
            )));
        }

        frame.render_widget(Paragraph::new(cat_lines).style(app.theme.dialog), inner);

        catmgr::render_cat_overlays(frame, app, area);
    }

    // ── Item Properties modal ─────────────────────────────────────────────────
    if let Mode::ItemProps { gi, cursor, edit_buf } = &app.mode {
        let gi       = *gi;
        let cursor   = *cursor;
        let edit_buf = edit_buf.clone();
        let rev = app.theme.item_selected_field;
        let dim = app.theme.dim;

        let item = match app.items.get(gi) { Some(it) => it, None => return };

        // Build sorted assigned list.
        let assigned = app.item_props_assigned(gi);

        // Note field value: first line of note text (or placeholder if empty).
        let note_text = item.note.clone();
        let note_display = {
            let first_line = note_text.lines().next().unwrap_or("");
            if first_line.is_empty() { "...".to_string() } else { first_line.to_string() }
        };

        // Modal size: fixed rows + assigned list rows (min 1).
        let n = assigned.len();
        let max_inner = area.height.saturating_sub(4) as usize;
        let list_h    = n.max(1).min(max_inner.saturating_sub(9));
        let modal_h   = (2 + 7 + list_h) as u16;
        let modal_w   = 58u16;
        let modal_rect = centered_rect(modal_w, modal_h, area);
        frame.render_widget(Clear, modal_rect);

        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Double)
            .title(" Item Properties ")
            .title_bottom(
                super::box_footer(app, true, "ENTER when done, ESC to cancel", modal_rect.width)
                    .alignment(Alignment::Center),
            )
            .style(app.theme.dialog_border);
        frame.render_widget(block.clone(), modal_rect);
        let inner = block.inner(modal_rect);
        let iw = inner.width as usize;

        // Field value width: iw minus label width (longest label = "  Item statistics:   " = 21).
        // We right-pad each value to fill the remaining width when active.
        let fval = |label: &str, val: &str, active: bool| -> Line<'static> {
            let label_len = label.chars().count();
            let val_w = iw.saturating_sub(label_len);
            let displayed: String = val.chars().take(val_w).collect();
            let padded = format!("{:<width$}", displayed, width = val_w);
            Line::from(vec![
                Span::raw(label.to_string()),
                if active { Span::styled(padded, rev) } else { Span::raw(displayed) },
            ])
        };

        // Scroll offset for the assigned list (only once the cursor is in it).
        let fixed = crate::app::ITEM_PROPS_FIXED_FIELDS;
        let list_cursor = cursor.saturating_sub(fixed);
        let list_offset = if cursor >= fixed && list_cursor >= list_h {
            list_cursor - list_h + 1
        } else { 0 };
        // The window a page steps by is every row the cursor can be on at
        // once: the four fixed fields above the list, plus the list itself.
        app.list_view.publish(fixed + list_h, list_offset);

        // Helper: compact date format MM/DD/YY H:MMam/pm from stored YYYY-MM-DD HH:MM:SS.
        let fmt_date = |stored: &str| -> String {
            if let Some((y, mo, d, h, mi, _)) = crate::app::parse_datetime(stored) {
                let yy  = y % 100;
                let (h12, ampm) = if h == 0 { (12u32, "am") }
                                  else if h < 12 { (h, "am") }
                                  else if h == 12 { (12u32, "pm") }
                                  else { (h - 12, "pm") };
                format!("{:02}/{:02}/{:02} {}:{:02}{}", mo, d, yy, h12, mi, ampm)
            } else {
                stored.to_string()
            }
        };

        // Build Item text row — shows editing cursor when edit_buf is active.
        let item_text_line = if let Some((buf, cur, scroll)) = &edit_buf {
            let label = "  Item text:   ";
            let val_w = iw.saturating_sub(label.chars().count());
            let mut spans = vec![Span::raw(label.to_string())];
            spans.extend(super::text_field_spans(buf, *cur, *scroll, val_w, Style::default(), rev));
            Line::from(spans)
        } else {
            fval("  Item text:   ", &item.text, cursor == 0)
        };

        let mut lines: Vec<Line> = vec![
            Line::from(""),
            item_text_line,
            fval("  Note:        ", &note_display,     cursor == 1),
            fval("  Note file:   ", &item.note_file,  cursor == 2),
            fval("  Item statistics:   ", "...",      cursor == 3),
            Line::from(Span::raw("  Assigned to:")),
        ];

        if n == 0 {
            lines.push(Line::from(Span::styled("    (none)", dim)));
        } else {
            for (i, (_, name, kind, val)) in assigned.iter().enumerate().skip(list_offset).take(list_h) {
                let entry = if *kind == CategoryKind::Date && !val.is_empty() {
                    format!("  {}({})", name, fmt_date(val))
                } else {
                    format!("  {}", name)
                };
                let highlighted = cursor >= fixed && i == list_cursor;
                let entry: String = entry.chars().take(iw.saturating_sub(2)).collect();
                lines.push(Line::from(vec![
                    Span::raw("  "),
                    if highlighted { Span::styled(entry, rev) } else { Span::raw(entry) },
                ]));
            }
        }

        frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);
    }

    // ── Remove-item confirmation modal ────────────────────────────────────────
    if let Mode::ConfirmDeleteItem { yes } = &app.mode {
        let rev      = app.theme.item_selected_field;
        let dlabel_sel = app.theme.dialog_label_sel;
        let dlabel   = app.theme.dialog_label;
        let dlg_rect = centered_rect(55, 6, area);
        frame.render_widget(Clear, dlg_rect);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Plain)
            .title_bottom(
                super::box_footer(app, true, "ENTER to accept, ESC to cancel", dlg_rect.width)
                    .alignment(Alignment::Center),
            )
            .style(app.theme.dialog_border);
        frame.render_widget(block.clone(), dlg_rect);
        let inner = block.inner(dlg_rect);

        let val_str = if *yes { "Yes" } else { "No" };
        frame.render_widget(Paragraph::new(vec![
            Line::from(""),
            Line::from(vec![
                Span::styled(" Remove this item from the section?  ", dlabel_sel),
                Span::styled(val_str, rev),
            ]),
            Line::from(Span::styled("   (Use Shift+Del to discard the item completely.)", dlabel)),
            Line::from(""),
        ]).style(app.theme.dialog), inner);
    }

    // ── Discard-item confirmation modal ───────────────────────────────────────
    if let Mode::ConfirmDiscardItem { yes } = &app.mode {
        let rev        = app.theme.item_selected_field;
        let dlabel_sel = app.theme.dialog_label_sel;
        let dlg_rect   = centered_rect(46, 5, area);
        frame.render_widget(Clear, dlg_rect);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Plain)
            .title_bottom(
                super::box_footer(app, true, "ENTER to accept, ESC to cancel", dlg_rect.width)
                    .alignment(Alignment::Center),
            )
            .style(app.theme.dialog_border);
        frame.render_widget(block.clone(), dlg_rect);
        let inner = block.inner(dlg_rect);

        let val_str = if *yes { "Yes" } else { "No" };
        frame.render_widget(Paragraph::new(vec![
            Line::from(""),
            Line::from(vec![
                Span::styled(" Discard this item completely?  ", dlabel_sel),
                Span::styled(val_str, rev),
            ]),
            Line::from(""),
        ]).style(app.theme.dialog), inner);
    }

    // ── Remove-column confirmation modal ──────────────────────────────────────
    if let ColMode::ConfirmRemove { yes } = &app.col_mode {
        let rev = app.theme.item_selected_field;
        let dlg_rect = centered_rect(38, 7, area);
        frame.render_widget(Clear, dlg_rect);
        let block = Block::default().borders(Borders::ALL)
            .border_type(BorderType::Plain)
            .title(" Remove Column ").style(app.theme.dialog_border);
        frame.render_widget(block.clone(), dlg_rect);
        let inner = block.inner(dlg_rect);
        let iw = inner.width as usize;

        let msg = "Remove this column from the view?";
        let mpad = (iw.saturating_sub(msg.chars().count())) / 2;
        let msg_line = Line::from(Span::raw(format!("{}{}", " ".repeat(mpad), msg)));
        let btn_line = super::yes_no_line(iw, *yes, rev);

        frame.render_widget(Paragraph::new(vec![
            Line::from(""),
            msg_line,
            Line::from(""),
            btn_line,
            Line::from(""),
        ]).style(app.theme.dialog), inner);
    }

    // ── Remove-section confirmation modal ─────────────────────────────────────
    if let SectionMode::ConfirmRemove { yes } = &app.sec_mode {
        let rev = app.theme.item_selected_field;
        let dlg_rect = centered_rect(44, 7, area);
        frame.render_widget(Clear, dlg_rect);
        let block = Block::default().borders(Borders::ALL)
            .border_type(BorderType::Plain)
            .title(" Remove Section ").style(app.theme.dialog_border);
        frame.render_widget(block.clone(), dlg_rect);
        let inner = block.inner(dlg_rect);
        let iw = inner.width as usize;

        let msg = "Remove this section from the view?";
        let mpad = (iw.saturating_sub(msg.chars().count())) / 2;
        let msg_line = Line::from(Span::raw(format!("{}{}", " ".repeat(mpad), msg)));
        let btn_line = super::yes_no_line(iw, *yes, rev);

        frame.render_widget(Paragraph::new(vec![
            Line::from(""),
            msg_line,
            Line::from(""),
            btn_line,
            Line::from(""),
        ]).style(app.theme.dialog), inner);
    }

    // ── Section auto-remove error modal ───────────────────────────────────────
    if matches!(app.sec_mode, SectionMode::AutoRemoveError) {
        let dlg_rect = centered_rect(60, 7, area);
        frame.render_widget(Clear, dlg_rect);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Plain)
            .title(" Cannot Remove Section ")
            .title_bottom(Line::from(" Press any key to continue ").alignment(Alignment::Center))
            .style(app.theme.dialog_border);
        frame.render_widget(block.clone(), dlg_rect);
        let inner = block.inner(dlg_rect);
        frame.render_widget(Paragraph::new(vec![
            Line::from(""),
            Line::from("  This section cannot be removed. It is automatically"),
            Line::from("  generated because a parent category has 'S' or 'A'"),
            Line::from("  set. Change View Properties to disable this rule."),
            Line::from(""),
        ]).style(app.theme.dialog), inner);
    }

    // ── Assignment Profile modal ──────────────────────────────────────────────
    if let AssignMode::Profile { gi, cursor: prof_cursor, scroll: prof_scroll } = &app.assign_mode {
        const VIS: usize = 16;
        let (gi, prof_cur, stored_scroll) = (*gi, *prof_cursor, *prof_scroll);
        let cats    = flatten_cats(&app.categories);
        let rev     = app.theme.item_selected_field;
        let bold    = Style::default().add_modifier(Modifier::BOLD);
        let dim     = Style::default().add_modifier(Modifier::DIM);

        let empty_vals  = std::collections::HashMap::new();
        let empty_conds = std::collections::HashSet::new();
        let item        = app.items.get(gi);
        let item_vals   = item.map(|it| &it.values).unwrap_or(&empty_vals);
        let cond_cats   = item.map(|it| &it.cond_cats).unwrap_or(&empty_conds);

        let in_create = matches!(app.cat_state.mode, CatMode::Create { .. });

        // Build visual rows: one per category, plus a date-sub row for each Date category
        // that has an assigned value. Scroll and cursor are visual-row indices.
        let rows = App::assign_visual_rows(&app.categories, &app.items, gi);
        let total_rows = rows.len();
        // Box height: up to VIS rows + 2 borders + 1 title, +1 if create row active.
        let extra  = if in_create { 1 } else { 0 };
        let box_h  = (VIS + 3 + extra) as u16;
        let box_w  = 50u16;
        let dlg_rect = centered_rect(box_w, box_h, area);
        frame.render_widget(Clear, dlg_rect);
        // The F2 here was written into the border and stayed there with a
        // search open, where the bar says PrevSel and NextSel and F2 does
        // nothing.  It comes from `box_footer` now, like every other box, and
        // the keys this box owns outright follow it.
        let block = Block::default().borders(Borders::ALL)
            .title(" Assignment Profile ")
            .title_bottom(
                super::box_footer(app, true, "Space=assign  Ins=add  Del=discard", dlg_rect.width)
                    .alignment(Alignment::Center),
            )
            .style(app.theme.dialog_border);
        frame.render_widget(block.clone(), dlg_rect);
        let inner = block.inner(dlg_rect);
        // centered_rect clamps to the terminal, so the real window can be shorter
        // than VIS; derive it from the box we actually got and publish that.
        let vis   = (inner.height as usize).saturating_sub(1 + extra).max(1);

        // Where the inline create row goes, as in the Category Manager and the
        // Select Category picker: O before the cursor row, a child straight
        // after it, o after the last row of the cursor's own subtree.  A date
        // sub-row carries its category's index, so it travels with it.
        let cur_cat = rows.get(prof_cur).map(|&(c, _)| c);
        let (create_before, create_after) = match (&app.cat_state.mode, cur_cat) {
            (CatMode::Create { insert: CatInsert::Above, .. }, Some(_)) =>
                (Some(prof_cur), None),
            (CatMode::Create { insert, .. }, Some(_)) if insert.is_child() =>
                (None, Some(prof_cur)),
            (CatMode::Create { .. }, Some(c)) => {
                let path = cats[c].path.clone();
                (None, Some(rows.iter().enumerate().rev()
                    .find(|&(_, &(ci, _))| cats[ci].path.starts_with(&path))
                    .map_or(prof_cur, |(i, _)| i)))
            }
            _ => (None, None),
        };
        let anchor = create_after.unwrap_or(prof_cur).max(prof_cur);
        let start = stored_scroll_start(stored_scroll, anchor, vis);
        app.list_view.publish(vis, start);

        // Title line: "Search for: ..." during search, else "Profile for ..."
        let item_text = item.map(|it| it.text.as_str()).unwrap_or("");
        let title_text = if let Some(buf) = &app.cat_search {
            format!(" Search for: {}", buf)
        } else {
            format!(" Profile for \"{}\"", item_text)
        };
        let title_line = Line::from(Span::styled(title_text, bold));

        // The input row, built once, indented by the depth the category will
        // land at: O or o on a root makes a first child, one level in.
        let create_row: Option<Line<'static>> = match &app.cat_state.mode {
            CatMode::Create { buffer, cursor: buf_cur, insert } => {
                let base = cur_cat.map_or(0, |c| cats[c].depth);
                let d = if insert.is_child() { base + 1 } else { base };
                let (left, hi, right) = cursor_split(buffer, *buf_cur);
                Some(Line::from(vec![
                    Span::raw(format!("   \u{2502}  {}", "  ".repeat(d))),
                    Span::raw(left), Span::styled(hi, rev), Span::raw(right),
                ]))
            }
            _ => None,
        };

        let mut cat_lines: Vec<Line<'static>> = vec![title_line];
        for (vis_idx, &(cat_idx, is_sub)) in rows.iter().enumerate().skip(start).take(vis) {
            let e = &cats[cat_idx];
            let highlighted = vis_idx == prof_cur;
            if Some(vis_idx) == create_before {
                if let Some(l) = create_row.clone() { cat_lines.push(l); }
            }
            if is_sub {
                let val = item_vals.get(&e.id).map(|v| v.as_str()).unwrap_or("");
                let indent = "  ".repeat(e.depth);
                let val_span = if highlighted {
                    Span::styled(val.to_string(), rev)
                } else {
                    Span::styled(val.to_string(), dim)
                };
                cat_lines.push(Line::from(vec![
                    Span::raw(format!("   \u{2502}    {}", indent)),
                    val_span,
                ]));
            } else {
                let assigned = item_vals.contains_key(&e.id);
                let is_cond  = cond_cats.contains(&e.id);
                let marker   = match (assigned, is_cond) {
                    (true,  true)  => "*c",
                    (true,  false) => "* ",
                    (false, _)     => "  ",
                };
                let note_ind  = cat_note_indicator(&app.categories, e.id);
                let type_ind  = catmgr::kind_indicator(e.kind, note_ind);
                let indent = "  ".repeat(e.depth);
                let pfx = Span::raw(format!(" {}\u{2502} {}{} ", marker, indent, type_ind));
                if highlighted {
                    match &app.cat_state.mode {
                        CatMode::Edit { buffer, cursor: buf_cur } => {
                            let (left, hi, right) = cursor_split(buffer, *buf_cur);
                            cat_lines.push(Line::from(vec![
                                pfx,
                                Span::raw(left), Span::styled(hi, rev), Span::raw(right),
                            ]));
                        }
                        // Shown plain; the input row is pushed by
                        // create_before or create_after.
                        CatMode::Create { .. } => {
                            cat_lines.push(Line::from(vec![pfx, Span::raw(e.name.clone())]));
                        }
                        _ => {
                            cat_lines.push(Line::from(vec![pfx, Span::styled(e.name.clone(), rev)]));
                        }
                    }
                } else {
                    cat_lines.push(Line::from(vec![pfx, Span::raw(e.name.clone())]));
                }
            }
            if Some(vis_idx) == create_after {
                if let Some(l) = create_row.clone() { cat_lines.push(l); }
            }
        }
        let _ = total_rows;

        frame.render_widget(Paragraph::new(cat_lines).style(app.theme.dialog), inner);

        catmgr::render_cat_overlays(frame, app, area);
    }

    // ── Section Add modal ─────────────────────────────────────────────────────
    // (picker_cursor, picker_scroll, confirm_delete)
    let sec_add_state = match &app.sec_mode {
        SectionMode::Add { cat_idx, insert, active_field } =>
            Some((*cat_idx, *insert, *active_field, None::<(usize, usize, bool)>, false)),
        SectionMode::Choices { cat_idx, insert, active_field, picker_cursor, picker_scroll,
                               confirm_delete, quick } =>
            Some((*cat_idx, *insert, *active_field,
                  Some((*picker_cursor, *picker_scroll, *confirm_delete)), *quick)),
        SectionMode::Normal | SectionMode::AutoRemoveError | SectionMode::ConfirmRemove { .. } | SectionMode::Props { .. } => None,
    };
    if let Some((cat_idx, insert, active_field, picker_cursor, quick)) = sec_add_state {
        let cats       = flatten_cats(&app.categories);
        let rev        = app.theme.item_selected_field;
        let dlabel     = app.theme.dialog_label;
        let dlabel_sel = app.theme.dialog_label_sel;
        let dlg_rect   = centered_rect(52, 9, area);
        if !quick { frame.render_widget(Clear, dlg_rect); }
        let block = Block::default().borders(Borders::ALL)
            .border_type(BorderType::Double)
            .title(" Section Add ")
            .title_bottom(
                // Was " F3=choose category   Enter=confirm   Esc=cancel ",
                // written out by hand: the only border left wording its own
                // keys, and in a style no other box used.  F3 is bound on
                // every field of this box, so the text was true -- it just had
                // nothing keeping it true.
                super::box_footer(app, true, "ENTER when done, ESC to cancel",
                                  dlg_rect.width)
                    .alignment(Alignment::Center),
            )
            .style(app.theme.dialog_border);
        if !quick { frame.render_widget(block.clone(), dlg_rect); }
        let inner = block.inner(dlg_rect);
        let iw = inner.width as usize;

        // Category field
        let cat_name: String = cat_idx
            .and_then(|i| cats.get(i))
            .map(|e| e.name.clone())
            .unwrap_or_default();
        let label_w = "  Category:  ".chars().count();
        let field_w = iw.saturating_sub(label_w + 2);
        let cat_disp: String = cat_name.chars().take(field_w).collect();
        let cat_padded = format!("{:<width$}", cat_disp, width = field_w);
        let cat_active = active_field == SectionFormField::Category;
        let cat_style = if cat_active { rev } else { app.theme.dialog };
        let cat_line = Line::from(vec![
            Span::styled("  Category:  ", if cat_active { dlabel_sel } else { dlabel }),
            Span::styled(cat_padded, cat_style),
        ]);

        // Insert field
        let ins_str = match insert {
            SectionInsert::Below => "Below",
            SectionInsert::Above => "Above",
        };
        let ins_active = active_field == SectionFormField::Insert;
        let ins_style = if ins_active { rev } else { app.theme.dialog };
        let ins_line = Line::from(vec![
            Span::styled("  Insert:    ", if ins_active { dlabel_sel } else { dlabel }),
            Span::styled(format!("{:<8}", ins_str), ins_style),
            Span::raw("  (Space or Left/Right)"),
        ]);

        // Columns: informational
        // The cursor's section: the box prints what the user is looking at.
        let col_names: Vec<&str> = app.cur_cols().iter().map(|c| c.name.as_str()).collect();
        let cols_str = if col_names.is_empty() {
            "(none)".to_string()
        } else {
            col_names.join("  ")
        };
        let cols_line = Line::from(Span::raw(format!("  Columns:   {}", cols_str)));

        let lines = vec![
            Line::from(""),
            cat_line,
            Line::from(""),
            ins_line,
            Line::from(""),
            cols_line,
            Line::from(""),
        ];

        if !quick {
            frame.render_widget(Paragraph::new(lines.clone()).style(app.theme.dialog), inner);
        }

        // Choices picker overlay
        if let Some((picker_cur, scroll_stored, confirm_delete)) = picker_cursor {
            let in_edit_create = matches!(app.cat_state.mode, CatMode::Create { .. } | CatMode::Edit { .. });
            let visible = 10usize;
            let extra = if in_edit_create { 1 } else { 0 };
            // The quick add names the direction in its title and carries a
            // header line, the way the column quick add does.
            let head = if quick { 1 } else { 0 };
            let picker_h = (visible.min(cats.len().max(1)) + extra + head + 2) as u16;
            let picker_rect = centered_rect(44, picker_h, area);
            frame.render_widget(Clear, picker_rect);
            let pb_title = if quick {
                match insert {
                    SectionInsert::Below => " Add Section Below ",
                    SectionInsert::Above => " Add Section Above ",
                }
            } else {
                " Choose Category "
            };
            let pb = Block::default().borders(Borders::ALL)
                .title(pb_title).style(app.theme.dialog_border);
            frame.render_widget(pb.clone(), picker_rect);
            let pi = pb.inner(picker_rect);
            let vis = (pi.height as usize).saturating_sub(head);
            let bottom = if in_edit_create { picker_cur + 1 } else { picker_cur };
            let start = scroll_stored.min(picker_cur).max(bottom.saturating_sub(vis.saturating_sub(1)));
            app.list_view.publish(vis, start);
            let mut pick_lines: Vec<Line<'static>> = Vec::new();
            if cats.is_empty() {
                if let CatMode::Create { buffer, cursor: buf_cur, .. } = &app.cat_state.mode {
                    let (left, hi, right) = cursor_split(buffer, *buf_cur);
                    pick_lines.push(Line::from(vec![
                        Span::raw(left), Span::styled(hi, rev), Span::raw(right),
                    ]));
                }
            } else {
                for (i, e) in cats.iter().enumerate().skip(start) {
                    if pick_lines.len() >= vis { break; }
                    let note_ind = cat_note_indicator(&app.categories, e.id);
                    let indent = catmgr::picker_prefix(e.depth, e.kind, note_ind);
                    let label  = format!("{}{}", indent, e.name);
                    let is_cur = i == picker_cur;
                    match &app.cat_state.mode {
                        CatMode::Edit { buffer, cursor: buf_cur } if is_cur => {
                            let (left, hi, right) = cursor_split(buffer, *buf_cur);
                            pick_lines.push(Line::from(vec![
                                Span::raw(indent),
                                Span::raw(left), Span::styled(hi, rev), Span::raw(right),
                            ]));
                        }
                        _ => {
                            let style = if is_cur { rev } else { Style::default() };
                            pick_lines.push(Line::from(Span::styled(label, style)));
                            if is_cur {
                                if let CatMode::Create { buffer, cursor: buf_cur, insert, .. } = &app.cat_state.mode {
                                    if pick_lines.len() < vis {
                                        let d = if insert.is_child() { e.depth + 1 } else { e.depth };
                                        let cr_indent = " ".repeat(d * 2 + 3);
                                        let (left, hi, right) = cursor_split(buffer, *buf_cur);
                                        pick_lines.push(Line::from(vec![
                                            Span::raw(cr_indent),
                                            Span::raw(left), Span::styled(hi, rev), Span::raw(right),
                                        ]));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let pick_lines = if quick {
                let mut with_head = vec![Line::from(Span::raw(" Select category for section"))];
                with_head.extend(pick_lines);
                with_head
            } else {
                pick_lines
            };
            frame.render_widget(Paragraph::new(pick_lines).style(app.theme.dialog), pi);

            // Delete confirmation overlay
            if confirm_delete {
                let cat_name = cats.get(picker_cur).map(|e| e.name.as_str()).unwrap_or("?");
                let msg = format!("Discard \"{}\"?", cat_name);
                let dlg_w = (msg.chars().count() + 4).max(30).min(area.width as usize) as u16;
                let dlg_rect = centered_rect(dlg_w, 5, area);
                frame.render_widget(Clear, dlg_rect);
                let dlg_block = Block::default().borders(Borders::ALL)
                    .border_type(BorderType::Plain)
                    .title(" Discard Category? ").style(app.theme.dialog_border);
                frame.render_widget(dlg_block.clone(), dlg_rect);
                let dlg_inner = dlg_block.inner(dlg_rect);
                let iw = dlg_inner.width as usize;
                let mpad = (iw.saturating_sub(msg.chars().count())) / 2;
                let yes_label = " Yes ";
                let no_label  = " No  ";
                let gap  = iw.saturating_sub(yes_label.chars().count() + no_label.chars().count() + 2);
                let lpad = gap / 2;
                frame.render_widget(Paragraph::new(vec![
                    Line::from(""),
                    Line::from(Span::raw(format!("{}{}", " ".repeat(mpad), msg))),
                    Line::from(vec![
                        Span::raw(" ".repeat(lpad)),
                        Span::styled(yes_label, rev),
                        Span::raw("  "),
                        Span::raw(no_label),
                    ]),
                ]).style(app.theme.dialog), dlg_inner);
            }
        }

    }

}

/// Given wrap starts and cursor char position, return `(line_idx, col_within_line)`.
fn find_cursor_in_wrapped(starts: &[usize], lines: &[String], cursor: usize) -> (usize, usize) {
    let line_idx = starts.partition_point(|&s| s <= cursor).saturating_sub(1).min(lines.len().saturating_sub(1));
    let col = cursor.saturating_sub(starts[line_idx]).min(lines[line_idx].chars().count());
    (line_idx, col)
}

/// Returns the cell edit state (buffer, cursor) if the active column header is being edited.
/// `active_col` is 0-based into the section's own column list.
fn head_cell_edit<'a>(active_col: Option<usize>, mode: &'a Mode) -> Option<(&'a str, usize)> {
    match mode {
        Mode::Edit { col, buffer, cursor, .. } if *col > 0 => {
            if active_col == Some(col - 1) {
                Some((buffer.as_str(), *cursor))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Append `· cell` for each column in `columns`.
/// `values` must have the same length as `columns`.
/// `active_col` (0-indexed within `columns`) highlights that cell.
/// `cell_edit` supplies (buffer, cursor) to show an edit cursor in the active cell.
/// `autocomplete_hint` is a dim suffix shown after the cursor in the active edit cell.
/// A column header's text: its name, or the name behind the Reposition mark
/// while this is the column in flight.
///
/// `idx` is the column's position in its section's list, which `col_cursor` numbers
/// from one.  `col_cells` runs the result through `pad_or_trunc`, so a column
/// too narrow for both shows the mark and as much of the name as will fit.
fn head_name(app: &App, idx: usize, col: &Column) -> String {
    if matches!(app.col_mode, ColMode::Move) && app.col_cursor == idx + 1 {
        format!("{}{}", COL_MOVE_MARK, col.name)
    } else {
        col.name.clone()
    }
}

/// Takes borrowed columns rather than a slice of them: a section's list is
/// gathered by reference, and copying a `Column` per section per frame to
/// satisfy a signature would be the wrong way round.
fn col_cells(
    columns: &[&Column],
    values: &[String],
    active_col: Option<usize>,
    cell_edit: Option<(&str, usize)>,
    autocomplete_hint: Option<&str>,
    prefix: &'static str,
    text_style: Style,
    selected_style: Style,
) -> Vec<Span<'static>> {
    let prefix_w = prefix.chars().count();
    let mut spans = Vec::new();
    for (i, (col, val)) in columns.iter().zip(values.iter()).enumerate() {
        let display_val = if let Some(ref fmt) = col.date_fmt {
            format_date_value(val, fmt)
        } else {
            val.clone()
        };
        let editing = active_col == Some(i) && cell_edit.is_some();
        // Show the prefix dot only when there is actual content or the cell is being edited.
        let show_prefix = !prefix.is_empty() && (!display_val.is_empty() || editing);
        let text_w = if show_prefix {
            col.width.saturating_sub(prefix_w)
        } else {
            col.width
        };
        if show_prefix {
            spans.push(Span::styled(prefix, text_style));
        }
        if active_col == Some(i) {
            if let Some((buf, cur)) = cell_edit {
                let hint = if cell_edit.is_some() { autocomplete_hint } else { None };
                spans.extend(cell_edit_spans(buf, cur, text_w, hint, text_style, selected_style));
            } else {
                let cell = pad_or_trunc(&display_val, text_w);
                spans.push(Span::styled(cell, selected_style));
            }
        } else {
            let cell = pad_or_trunc(&display_val, text_w);
            spans.push(Span::styled(cell, text_style));
        }
        spans.push(Span::styled(" ", text_style));
    }
    spans
}

/// Spans for a column cell in edit mode: scrolling window + cursor-highlighted char.
/// `hint` is an optional dim autocomplete suffix shown after typed text.
pub fn cell_edit_spans(buffer: &str, cursor: usize, width: usize, hint: Option<&str>, text_style: Style, cursor_style: Style) -> Vec<Span<'static>> {
    let chars: Vec<char> = buffer.chars().collect();
    let cur   = cursor.min(chars.len());
    // Scroll the window left so the cursor is always visible.
    let start = if cur + 1 > width { cur + 1 - width } else { 0 };
    let visible: String = chars[start..].iter().take(width).collect();
    let cur_in_win = cur - start;
    let (left, hi, right) = cursor_split(&visible, cur_in_win);
    let buf_used = left.chars().count() + 1 + right.chars().count();
    let mut spans = vec![
        Span::styled(left,  text_style),
        Span::styled(hi,    cursor_style),
        Span::styled(right, text_style),
    ];
    if let Some(hint_str) = hint.filter(|s| !s.is_empty()) {
        let remaining = width.saturating_sub(buf_used);
        if remaining > 0 {
            let shown: String = hint_str.chars().take(remaining).collect();
            let hint_len = shown.chars().count();
            spans.push(Span::styled(shown, Style::default().add_modifier(Modifier::DIM)));
            let pad = remaining.saturating_sub(hint_len);
            if pad > 0 { spans.push(Span::raw(" ".repeat(pad))); }
        }
    } else {
        let pad = width.saturating_sub(buf_used);
        if pad > 0 { spans.push(Span::raw(" ".repeat(pad))); }
    }
    spans
}

/// Spans for a new-item input row: prefix + buffer text with cursor-highlighted char.
fn input_row_spans(buffer: &str, cursor: usize, text_style: Style, cursor_style: Style) -> Vec<Span<'static>> {
    let (left, hi, right) = cursor_split(buffer, cursor);
    vec![
        Span::styled(ITEM_PREFIX, text_style),
        Span::styled(left,        text_style),
        Span::styled(hi,          cursor_style),
        Span::styled(right,       text_style),
    ]
}

// ── Calendar helpers ──────────────────────────────────────────────────────────

/// The Calendar modal, shared by the column date picker and the Date Filter
/// dialog's Start/End fields. `time` adds the Time row; date-only callers pass None.
pub fn render_calendar(
    frame: &mut Frame, app: &App, area: Rect,
    cal_year: i32, cal_month: u32, cal_day: u32, time: Option<(u32, u32, u32)>,
) {
    // The same today the rest of the app uses; this had its own copy of the
    // epoch arithmetic, which read UTC, so the day the calendar marked as today
    // was tomorrow for the last hours of the day in any zone behind UTC.
    let (today_y, today_m, today_d) = today();
    let dim   = cal_days_in_month(cal_year, cal_month);
    let start = cal_first_dow(cal_year, cal_month) as usize;
    let mname = CAL_MONTH_NAMES[(cal_month as usize).saturating_sub(1)];

    // Box: 24 wide (22 inner); 11 tall with the Time row, 10 without.
    let cal_rect = centered_rect(24, if time.is_some() { 11 } else { 10 }, area);
    frame.render_widget(Clear, cal_rect);
    // Twenty-four wide, so the border takes what fits and no more: the
    // column calendar has F6 behind it and says so, while the date
    // filter's calendar binds no F-key and has room for the way out.
    // `box_footer` picks between them by what `labels_for` answers.
    let block = Block::default().borders(Borders::ALL)
        .title(" Calendar ")
        .title_bottom(super::box_footer(
                app, !matches!(app.col_mode, ColMode::SetTime { .. }),
                "ESC to cancel", cal_rect.width)
            .alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), cal_rect);
    let inner = block.inner(cal_rect);
    let iw = inner.width as usize;

    let rev  = app.theme.item_selected_field;
    let bold = Style::default().add_modifier(Modifier::BOLD);

    // Title: center "Month YYYY" in iw chars
    let title_str = format!("{} {}", mname, cal_year);
    let tpad = (iw.saturating_sub(title_str.chars().count())) / 2;
    let title_line = Line::from(Span::raw(format!("{}{}", " ".repeat(tpad), title_str)));

    // Day-of-week header
    let header_line = Line::from(Span::raw(" Su Mo Tu We Th Fr Sa"));

    let mut cal_lines: Vec<Line<'static>> = vec![title_line, header_line];

    // 6 week rows: each cell is 2 chars, separated by 1 space, with 1 leading space
    for row in 0..6usize {
        let mut spans: Vec<Span<'static>> = vec![Span::raw(" ")];
        for col in 0..7usize {
            if col > 0 { spans.push(Span::raw(" ")); }
            let cell = row * 7 + col;
            if cell < start || cell >= start + dim as usize {
                spans.push(Span::raw("  "));
            } else {
                let d = (cell - start + 1) as u32;
                let s = format!("{:2}", d);
                let style = if d == cal_day {
                    rev
                } else if cal_year == today_y && cal_month == today_m && d == today_d {
                    bold
                } else {
                    Style::default()
                };
                spans.push(Span::styled(s, style));
            }
        }
        cal_lines.push(Line::from(spans));
    }

    if let Some((h, m, s)) = time {
        cal_lines.push(Line::from(Span::raw(format!(" Time: {:02}:{:02}:{:02}", h, m, s))));
    }

    // No hint line: < / > no longer step the year, so there is nothing left
    // for it to name.  Navigation is h/j/k/l and the arrows, with Ctrl.
    frame.render_widget(Paragraph::new(cal_lines).style(app.theme.dialog), inner);
}

static CAL_MONTH_NAMES: [&str; 12] = [
    "January", "February", "March", "April", "May", "June",
    "July", "August", "September", "October", "November", "December",
];

fn cal_days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11               => 30,
        2 => if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) { 29 } else { 28 },
        _ => 30,
    }
}

/// Day of week for the 1st of `month`/`year`. 0 = Sunday … 6 = Saturday.
fn cal_first_dow(year: i32, month: u32) -> u32 {
    static T: [i64; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year as i64 - 1 } else { year as i64 };
    ((y + y / 4 - y / 100 + y / 400 + T[month as usize - 1] + 1).rem_euclid(7)) as u32
}

// ── Ask-save dialog ───────────────────────────────────────────────────────────

pub fn render_ask_save_dialog(frame: &mut Frame, app: &App, area: Rect) {
    let SaveState::AskOnQuit { choice } = &app.save_state else { return };

    let dlg = centered_rect(48, 5, area);
    frame.render_widget(Clear, dlg);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .title(" Save Changes? ")
        .title_bottom(
            super::box_footer(app, true, "ENTER to accept, ESC to cancel", dlg.width)
                .alignment(ratatui::layout::Alignment::Center),
        )
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);

    let rev = app.theme.item_selected_field;
    let yes = *choice == AskChoice::Yes;
    let val_span = if yes { Span::styled("Yes", rev) } else { Span::styled("No", rev) };

    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::raw("  Save changes before quitting?  "),
            val_span,
        ]),
        Line::from(""),
    ];

    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);
}

// ── Password-entry dialog ─────────────────────────────────────────────────────

// ── Section Properties dialog ─────────────────────────────────────────────────

pub fn render_sec_props_dialog(frame: &mut Frame, app: &App, area: Rect) {
    let (sec_idx, head_buf, head_cur, head_scroll, active_field, sort_state, filter_state, filter_scroll, filter_cursor, editing) = match &app.sec_mode {
        SectionMode::Props { sec_idx, head_buf, head_cur, head_scroll, active_field, sort_state, filter_state, filter_scroll, filter_cursor, editing, .. } =>
            (*sec_idx, head_buf.as_str(), *head_cur, *head_scroll, *active_field, sort_state, filter_state, *filter_scroll, *filter_cursor, *editing),
        _ => return,
    };

    // Four boxes draw over this one -- the filter picker, the date filter, the
    // sort dialog and the category list -- and only the innermost names keys.
    let sec_props_focused = matches!(filter_state, FilterState::Closed)
        && matches!(sort_state, SortState::Closed)
        && matches!(app.sec_mode, SectionMode::Props { head_pick: None, .. });

    let dlg = centered_rect(64, 11, area);
    frame.render_widget(Clear, dlg);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title_top(Line::from(" Section Properties ").alignment(Alignment::Center))
        .title_bottom(super::box_footer(app, sec_props_focused, "ENTER when done, ESC to cancel", dlg.width).alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);

    let rev        = app.theme.item_selected_field;
    let dim        = app.theme.dim;
    let dlabel     = app.theme.dialog_label;
    let dlabel_sel = app.theme.dialog_label_sel;
    let iw  = inner.width as usize;

    // Left column width (labels + field): ~36 chars. Right column: Columns list.
    let left_w  = 38usize;
    let right_x = left_w;

    // ── Section head field ──
    let head_label = "Section head:  ";
    let field_w    = left_w.saturating_sub(head_label.len()).min(22);
    let head_field: Line = if active_field == SecPropsField::Head {
        let mut spans = vec![Span::styled(head_label, dlabel_sel)];
        spans.extend(super::setting_value_spans(head_buf, head_cur, head_scroll, field_w, editing, rev));
        Line::from(spans)
    } else {
        let displayed: String = head_buf.chars().take(field_w).collect();
        let pad = field_w.saturating_sub(displayed.chars().count());
        Line::from(format!("{}{}{}", head_label, displayed, " ".repeat(pad)))
    };

    // ── Item sorting field ──
    let sort_label = "Item sorting:       ";
    let sort_val   = if sec_idx < app.view.sections.len() {
        let sec = &app.view.sections[sec_idx];
        if sec.primary_on == SortOn::None && sec.secondary_on == SortOn::None {
            "..."
        } else {
            sec.primary_on.label()
        }
    } else { "..." };

    // ── Columns list (right side) ──
    let col_header = "Columns:";
    let mut col_names: Vec<String> = vec!["<Items>".to_string()];
    col_names.extend(app.cur_cols().iter().map(|c| c.name.clone()));

    // Build lines: merge left and right.
    // Row 0: blank
    // Row 1: head field | "Columns:"
    // Row 2..col_end: blank (left) | col names
    // Row after cols: sort field
    // Row: stats (dim)
    // blank
    // Row: filter label (dim)
    // blank

    let pad_to = |s: &str, w: usize| -> String {
        let n = s.chars().count();
        if n < w { format!("{}{}", s, " ".repeat(w - n)) } else { s.chars().take(w).collect() }
    };

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from("")); // row 0 blank

    // Row 1: head + "Columns:"
    {
        let left_str = head_field;
        // We'll overlay; use a combined line approach
        // Actually build merged spans
        let right_str = if 0 < col_names.len() { col_header } else { "" };
        // Pad left spans to left_w, then append right
        // Simplification: render left and right as separate paragraphs in sub-rects
        // For now build a single line with padding
        lines.push(Line::from(vec![
            Span::raw(""), // placeholder — we'll render with sub-rects below
        ]));
        let _ = right_str;
        let _ = left_str;
    }

    // We'll use a sub-rect approach instead. Let's just build a clean Paragraph.
    // Reset and use Layout splitting.
    let use_layout = true;
    let _ = use_layout;

    // Simpler: build each row as a padded String with both columns concatenated.
    let mut final_lines: Vec<Line> = Vec::new();
    final_lines.push(Line::from("")); // blank

    // Row 1: head | Columns:
    {
        let head_active = active_field == SecPropsField::Head;
        let left_part: Vec<Span> = if head_active {
            let mut spans = vec![Span::styled(head_label, dlabel_sel)];
            spans.extend(super::setting_value_spans(head_buf, head_cur, head_scroll, field_w, editing, rev));
            spans
        } else {
            let displayed: String = head_buf.chars().take(field_w).collect();
            let val_pad = left_w.saturating_sub(head_label.len() + displayed.chars().count());
            vec![
                Span::styled(head_label, dlabel),
                Span::raw(format!("{}{}", displayed, " ".repeat(val_pad))),
            ]
        };
        let mut spans = left_part;
        if !col_names.is_empty() {
            spans.push(Span::styled(col_header, dlabel));
        }
        final_lines.push(Line::from(spans));
    }

    // Rows for column names (starting from index 0 = "<Items>")
    for (ci, cname) in col_names.iter().enumerate() {
        let left_part = match ci {
            0 => pad_to("", left_w),
            1 => {
                // "Item sorting:" row — row 3
                let sort_str = format!("{}{}", sort_label, sort_val);
                if active_field == SecPropsField::ItemSorting {
                    // handled below as styled span
                    pad_to(&sort_str, left_w)
                } else {
                    pad_to(&sort_str, left_w)
                }
            }
            2 => pad_to("Section statistics: ...", left_w),
            _ => pad_to("", left_w),
        };
        let name_display: String = cname.chars().take(iw.saturating_sub(right_x + 2)).collect();

        if ci == 1 && active_field == SecPropsField::ItemSorting {
            // Sort field row with reverse styling
            let pad_needed = left_w.saturating_sub(sort_label.len() + sort_val.len());
            final_lines.push(Line::from(vec![
                Span::styled(sort_label, dlabel_sel),
                Span::styled(sort_val, rev),
                Span::raw(" ".repeat(pad_needed)),
                Span::raw(format!("  {}", name_display)),
            ]));
        } else if ci == 1 {
            // Sort field row — inactive
            let pad_needed = left_w.saturating_sub(sort_label.len() + sort_val.len());
            final_lines.push(Line::from(vec![
                Span::styled(sort_label, dlabel),
                Span::raw(sort_val),
                Span::raw(" ".repeat(pad_needed)),
                Span::raw(format!("  {}", name_display)),
            ]));
        } else if ci == 2 {
            final_lines.push(Line::from(vec![
                Span::styled(format!("{:<width$}", "Section statistics: ...", width = left_w), dim),
                Span::raw(format!("  {}", name_display)),
            ]));
        } else {
            let right_part = format!("  {}", name_display);
            final_lines.push(Line::from(format!("{}{}", left_part, right_part)));
        }
    }

    // If cols < 3, fill remaining left-side rows
    let col_rows_filled = col_names.len();
    if col_rows_filled <= 1 {
        // Item sorting row
        if active_field == SecPropsField::ItemSorting {
            final_lines.push(Line::from(vec![
                Span::styled(sort_label, dlabel_sel),
                Span::styled(sort_val, rev),
            ]));
        } else {
            final_lines.push(Line::from(vec![
                Span::styled(sort_label, dlabel),
                Span::raw(sort_val),
            ]));
        }
    }
    if col_rows_filled <= 2 {
        final_lines.push(Line::from(Span::styled("Section statistics: ...", dim)));
    }

    // ── Filter field — label (never highlighted), then up to 2 entry lines ──
    let filter_entry_w = left_w.saturating_sub(2); // 2 chars for "▲ " / "▼ " / "  "

    let filter_entries: Vec<String> = match app.view.sections.get(sec_idx) {
        Some(sec) => sec.filter.iter()
            .map(|f| app.filter_entry_label(f, sec.date_filter.as_ref()))
            .collect(),
        None => vec![],
    };

    let total = filter_entries.len();
    let start = filter_scroll.min(if total > 2 { total - 2 } else { 0 });
    let row1_raw = filter_entries.get(start    ).map(|s| s.as_str()).unwrap_or("");
    let row2_raw = filter_entries.get(start + 1).map(|s| s.as_str()).unwrap_or("");
    let row1_str: String = row1_raw.chars().take(filter_entry_w).collect();
    let row2_str: String = row2_raw.chars().take(filter_entry_w).collect();
    // An empty slot still needs one cell so the cursor stays visible when it lands
    // there; anything longer would highlight blanks out to the edge of the dialog.
    let row1_str = if row1_str.is_empty() { " ".to_string() } else { row1_str };
    let row2_str = if row2_str.is_empty() { " ".to_string() } else { row2_str };
    // Scroll arrows: ▲ on line 1 if entries exist above, ▼ on line 2 if entries exist below.
    let arrow1 = if start > 0              { "\u{25B2}" } else { " " }; // ▲
    let arrow2 = if start + 2 < total      { "\u{25BC}" } else { " " }; // ▼

    let is_active = active_field == SecPropsField::Filter;

    // Label line — highlighted when active.
    let filter_lbl_style = super::dlabel_style(is_active, dlabel, dlabel_sel);
    final_lines.push(Line::from(Span::styled("Filter:", filter_lbl_style)));
    // Entry line 1.
    let hi1 = is_active && filter_cursor == start;
    final_lines.push(Line::from(if hi1 {
        vec![
            Span::raw(format!("{} ", arrow1)),
            Span::styled(row1_str.clone(), rev),
        ]
    } else {
        vec![Span::raw(format!("{} {}", arrow1, row1_str))]
    }));
    // Entry line 2.
    let hi2 = is_active && filter_cursor == start + 1;
    final_lines.push(Line::from(if hi2 {
        vec![
            Span::raw(format!("{} ", arrow2)),
            Span::styled(row2_str.clone(), rev),
        ]
    } else {
        vec![Span::raw(format!("{} {}", arrow2, row2_str))]
    }));

    frame.render_widget(Paragraph::new(final_lines).style(app.theme.dialog), inner);
    let _ = lines; // unused above

    // ── Filter picker overlay ─────────────────────────────────────────────────
    if let FilterState::Open { cursor, scroll, entries } = filter_state {
        let cursor = *cursor;
        let stored_scroll = *scroll;
        let all_cats = flatten_cats(&app.categories);
        let max_vis  = 20usize;
        let visible  = all_cats.len().min(max_vis);
        let start    = stored_scroll_start(stored_scroll, cursor, visible);
        app.list_view.publish(visible, start);

        let box_h = (visible + 2) as u16;
        let box_w = 62u16;
        let dlg_rect = centered_rect(box_w, box_h, area);
        frame.render_widget(Clear, dlg_rect);
        let block = Block::default()
            .borders(Borders::ALL)
            .title_top(Line::from(" Filter ").alignment(Alignment::Center))
            .title_bottom(super::box_footer(app, true, "ENTER to accept", dlg_rect.width).alignment(Alignment::Center))
            .style(app.theme.dialog_border);
        frame.render_widget(block.clone(), dlg_rect);
        let inner = block.inner(dlg_rect);

        let inner_w = inner.width as usize;
        let mut cat_lines: Vec<Line> = Vec::new();
        for (i, cat) in all_cats.iter().enumerate().skip(start).take(visible) {
            // Date categories carry their state in the date filter, not `entries`;
            // "Assigned" reads as + and "Not assigned" as -, same as ordinary cats.
            let marker = match entries.get(&cat.id).copied() {
                Some(FilterOp::Include) => '+',
                Some(FilterOp::Exclude) => '-',
                None => match app.view.sections.get(sec_idx)
                    .and_then(|s| s.date_filter.as_ref())
                    .filter(|df| df.cat_id == cat.id)
                {
                    Some(df) if df.assigned => '+',
                    Some(_)                 => '-',
                    None                    => ' ',
                },
            };
            let note_ind = cat_note_indicator(&app.categories, cat.id);
            // chars(), not len(): the unindexed indicator is three bytes.
            let prefix  = catmgr::picker_prefix(cat.depth, cat.kind, note_ind);
            let name_w  = inner_w.saturating_sub(4 + prefix.chars().count());
            let name: String = cat.name.chars().take(name_w).collect();
            let row_text = format!(" {} \u{2502}{}{}", marker, prefix, name);
            if i == cursor {
                cat_lines.push(Line::from(Span::styled(row_text, rev)));
            } else {
                cat_lines.push(Line::from(row_text));
            }
        }
        frame.render_widget(Paragraph::new(cat_lines).style(app.theme.dialog), inner);
    }

    // ── Date filter sub-dialog ────────────────────────────────────────────────
    if let FilterState::DateFilter {
        cat_id, show, start_buf, start_cur, end_buf, end_cur, range, active_field, cal, err_flash, help, fmt_code, editing, ..
    } = filter_state {
        let cat_name = flatten_cats(&app.categories).iter()
            .find(|c| c.id == *cat_id).map(|c| c.name.clone()).unwrap_or_default();
        super::viewmgr::render_date_filter_dialog(
            frame, app, area, &cat_name,
            *show, start_buf, *start_cur, end_buf, *end_cur,
            *range, *active_field, *err_flash, *editing,
        );
        // F1 help is the topmost layer.
        if *help {
            super::viewmgr::render_date_help(frame, app, area, fmt_code);
        }
        // F3 calendar sits on top of the dialog.
        if let Some((y, m, d)) = cal {
            render_calendar(frame, app, area, *y, *m, *d, None);
        }
    }

    // ── Sort dialog overlay ───────────────────────────────────────────────────
    if let SortState::Dialog {
        sort_new, primary_on, primary_order, primary_na, primary_cat_id, primary_seq,
        secondary_on, secondary_order, secondary_na, secondary_cat_id, secondary_seq,
        active_field: sf, picker,
    } = sort_state {
        render_sort_dialog(
            frame, app, area,
            " Item Sorting ",
            *sort_new,
            *primary_on, *primary_order, *primary_na, *primary_cat_id, *primary_seq,
            *secondary_on, *secondary_order, *secondary_na, *secondary_cat_id, *secondary_seq,
            *sf, picker.as_ref(),
        );
    }
}

pub fn render_sort_dialog(
    frame:            &mut Frame,
    app:              &App,
    area:             Rect,
    title:            &str,
    sort_new:         SortNewItems,
    primary_on:       SortOn,
    primary_order:    SortOrder,
    primary_na:       crate::model::SortNa,
    primary_cat_id:   Option<usize>,
    primary_seq:      SortSeq,
    secondary_on:     SortOn,
    secondary_order:  SortOrder,
    secondary_na:     crate::model::SortNa,
    secondary_cat_id: Option<usize>,
    secondary_seq:    SortSeq,
    active_field:     SortField,
    picker:           Option<&crate::app::SortPicker>,
) {
    let flat_cats = flatten_cats(&app.categories);
    let cat_name = |id: usize| -> &str {
        flat_cats.iter().find(|e| e.id == id).map(|e| e.name.as_str()).unwrap_or("?")
    };

    let dlg = centered_rect(64, 20, area);
    frame.render_widget(Clear, dlg);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title_top(Line::from(title.to_string()).alignment(Alignment::Center))
        .title_bottom(super::box_footer(app, true, "ENTER when done, ESC to cancel", dlg.width).alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);

    let rev        = app.theme.item_selected_field;
    let dlabel     = app.theme.dialog_label;
    let dlabel_sel = app.theme.dialog_label_sel;
    // Value style: rev when active, plain (inherit dialog) when inactive.
    let fval = |active: bool| if active { rev } else { Style::default() };
    // Label style: dlabel_sel when active, dlabel when inactive.
    let flbl = |active: bool| if active { dlabel_sel } else { dlabel };

    let sort_new_label = "Sort new items:  ";
    let sort_on_label  = "  Sort on:       ";
    let order_label    = "  Order:         ";
    let na_label       = "  Sort n/a's:    ";
    let cat_label      = "  Category:      ";
    let seq_label      = "  Sequence:      ";
    let vd             = " (View default)";

    let mut rows: Vec<Line> = Vec::new();
    rows.push(Line::from(""));
    {
        let a = active_field == SortField::SortNewItems;
        rows.push(Line::from(vec![
            Span::styled(sort_new_label, flbl(a)),
            Span::styled(sort_new.label(), fval(a)),
        ]));
    }
    rows.push(Line::from(""));
    rows.push(Line::from(Span::styled(format!("Primary sort key{}", vd), dlabel)));
    {
        let a = active_field == SortField::PrimaryOn;
        rows.push(Line::from(vec![
            Span::styled(sort_on_label, flbl(a)),
            Span::styled(primary_on.label(), fval(a)),
        ]));
    }
    if primary_on != SortOn::None {
        let a = active_field == SortField::PrimaryOrder;
        rows.push(Line::from(vec![
            Span::styled(order_label, flbl(a)),
            Span::styled(primary_order.label(), fval(a)),
        ]));
        let a = active_field == SortField::PrimaryNa;
        rows.push(Line::from(vec![
            Span::styled(na_label, flbl(a)),
            Span::styled(primary_na.label(), fval(a)),
        ]));
    }
    if primary_on == SortOn::Category {
        let display = primary_cat_id.map(cat_name).unwrap_or("(choose)");
        let a = active_field == SortField::PrimaryCategory;
        rows.push(Line::from(vec![
            Span::styled(cat_label, flbl(a)),
            Span::styled(display, fval(a)),
        ]));
        if primary_cat_id.is_some() && !cat_is_date(&app.categories, primary_cat_id) {
            let a = active_field == SortField::PrimarySequence;
            rows.push(Line::from(vec![
                Span::styled(seq_label, flbl(a)),
                Span::styled(primary_seq.label(), fval(a)),
            ]));
        }
    }
    rows.push(Line::from(""));
    rows.push(Line::from(Span::styled(format!("Secondary sort key{}", vd), dlabel)));
    {
        let a = active_field == SortField::SecondaryOn;
        rows.push(Line::from(vec![
            Span::styled(sort_on_label, flbl(a)),
            Span::styled(secondary_on.label(), fval(a)),
        ]));
    }
    if secondary_on != SortOn::None {
        let a = active_field == SortField::SecondaryOrder;
        rows.push(Line::from(vec![
            Span::styled(order_label, flbl(a)),
            Span::styled(secondary_order.label(), fval(a)),
        ]));
        let a = active_field == SortField::SecondaryNa;
        rows.push(Line::from(vec![
            Span::styled(na_label, flbl(a)),
            Span::styled(secondary_na.label(), fval(a)),
        ]));
    }
    if secondary_on == SortOn::Category {
        let display = secondary_cat_id.map(cat_name).unwrap_or("(choose)");
        let a = active_field == SortField::SecondaryCategory;
        rows.push(Line::from(vec![
            Span::styled(cat_label, flbl(a)),
            Span::styled(display, fval(a)),
        ]));
        if secondary_cat_id.is_some() && !cat_is_date(&app.categories, secondary_cat_id) {
            let a = active_field == SortField::SecondarySequence;
            rows.push(Line::from(vec![
                Span::styled(seq_label, flbl(a)),
                Span::styled(secondary_seq.label(), fval(a)),
            ]));
        }
    }

    frame.render_widget(Paragraph::new(rows).style(app.theme.dialog), inner);

    // ── Sort picker overlay ───────────────────────────────────────────────────
    if let Some(p) = picker {
        match p.target {
            SortField::PrimaryCategory | SortField::SecondaryCategory => {
                // Category picker — scrollable flat list
                let visible = 10usize;
                let h = (visible.min(flat_cats.len()) + 2) as u16;
                let w = 44u16;
                let pick_rect = centered_rect(w, h, area);
                frame.render_widget(Clear, pick_rect);
                let pick_block = Block::default().borders(Borders::ALL)
                    .title(" Choose Category ").style(app.theme.dialog_border);
                frame.render_widget(pick_block.clone(), pick_rect);
                let pick_inner = pick_block.inner(pick_rect);
                let vis = pick_inner.height as usize;
                let start = p.scroll.min(p.cursor).max(p.cursor.saturating_sub(vis - 1));
                app.list_view.publish(vis, start);
                let pick_lines: Vec<Line> = flat_cats.iter().enumerate()
                    .skip(start).take(vis)
                    .map(|(i, e)| {
                        let note_ind = cat_note_indicator(&app.categories, e.id);
                        let label = format!("{}{}",
                            catmgr::picker_prefix(e.depth, e.kind, note_ind), e.name);
                        let style  = if i == p.cursor { rev } else { Style::default() };
                        Line::from(Span::styled(label, style))
                    })
                    .collect();
                frame.render_widget(Paragraph::new(pick_lines).style(app.theme.dialog), pick_inner);
            }
            _ => {
                // Simple choices list
                let choices: &[&str] = match p.target {
                    SortField::SortNewItems => &[SortNewItems::OnDemand.label(), SortNewItems::WhenEntered.label(), SortNewItems::OnLeavingSection.label()],
                    SortField::PrimaryOn | SortField::SecondaryOn => &["None", "Item text", "Category", "Category note"],
                    SortField::PrimaryOrder | SortField::SecondaryOrder => &["Ascending", "Descending"],
                    SortField::PrimaryNa | SortField::SecondaryNa => &["Bottom of section", "Top of section"],
                    SortField::PrimarySequence | SortField::SecondarySequence =>
                        &["Category hierarchy", "Alphabetic", "Numeric", "Date"],
                    _ => &[],
                };
                let h = (choices.len() as u16) + 2;
                let w = choices.iter().map(|s| s.len()).max().unwrap_or(10) as u16 + 4;
                let pick_rect = centered_rect(w, h, area);
                frame.render_widget(Clear, pick_rect);
                let pick_block = Block::default().borders(Borders::ALL)
                    .title(" Choices ").style(app.theme.dialog_border);
                frame.render_widget(pick_block.clone(), pick_rect);
                let pick_inner = pick_block.inner(pick_rect);
                let pick_lines: Vec<Line> = choices.iter().enumerate()
                    .map(|(i, label)| {
                        let style = if i == p.cursor { rev } else { Style::default() };
                        Line::from(Span::styled(*label, style))
                    })
                    .collect();
                frame.render_widget(Paragraph::new(pick_lines).style(app.theme.dialog), pick_inner);
            }
        }
    }
}

// ── File Properties dialog ────────────────────────────────────────────────────

pub fn render_file_props_dialog(frame: &mut Frame, app: &App, area: Rect) {
    let SaveState::FileProps { desc_buf, desc_cursor, desc_editing, active_field,
                               password_sub, dates_sub, .. } = &app.save_state
    else { return };

    let dlg = centered_rect(62, 9, area);
    frame.render_widget(Clear, dlg);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title_top(Line::from(" File Properties ").alignment(Alignment::Center))
        .title_bottom(super::box_footer(app, true, "ENTER when done, ESC to cancel", dlg.width).alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);

    let dlabel     = app.theme.dialog_label;
    let dlabel_sel = app.theme.dialog_label_sel;
    let rev        = app.theme.item_selected_field;

    let label_w: usize = 22;
    let field_w = (inner.width as usize).saturating_sub(label_w + 1);

    // Description field
    let desc_active = *active_field == FilePropsField::Description;
    let desc_label = Span::styled(format!("{:<w$}", "  File description:", w = label_w), if desc_active { dlabel_sel } else { dlabel });
    let desc_spans: Vec<Span> = if desc_active && *desc_editing {
        let mut spans = vec![desc_label];
        spans.extend(cell_edit_spans(desc_buf, *desc_cursor, field_w, None, app.theme.view_item, app.theme.item_selected_field));
        spans
    } else if desc_active {
        // Selected but not editing — highlight the text without a cursor.
        let displayed: String = desc_buf.chars().take(field_w).collect();
        let pad = field_w.saturating_sub(displayed.chars().count());
        vec![desc_label, Span::styled(displayed, rev), Span::raw(" ".repeat(pad))]
    } else {
        let field = format!("{:<width$}", pad_or_trunc(desc_buf, field_w), width = field_w);
        vec![desc_label, Span::styled(field, app.theme.view_item)]
    };
    let desc_line = Line::from(desc_spans);

    // Password field — shows "..." as a non-editable indicator
    let pw_active = *active_field == FilePropsField::Password;
    let pw_indicator = if app.session_password.is_some() { "***" } else { "..." };
    let pw_line = Line::from(vec![
        Span::styled(format!("{:<w$}", "  Set file password:", w = label_w), if pw_active { dlabel_sel } else { dlabel }),
        Span::raw(" "),
        Span::styled(pw_indicator, if pw_active { rev } else { Style::default() }),
    ]);

    // Global date settings -- a door to another box, like the password
    // above it.  These are the settings a Date column's `(Global defaults)`
    // is measured against.
    let gd_active = *active_field == FilePropsField::GlobalDates;
    let gd_line = Line::from(vec![
        Span::styled(format!("{:<w$}", "  Global date settings:", w = label_w),
                     if gd_active { dlabel_sel } else { dlabel }),
        Span::raw(" "),
        Span::styled("...", if gd_active { rev } else { Style::default() }),
    ]);

    let lines = vec![
        Line::from(""),
        desc_line,
        Line::from(""),
        pw_line,
        Line::from(""),
        gd_line,
        Line::from(""),
    ];
    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);

    // Overlay password sub-window if open
    if let Some(sub) = password_sub {
        render_file_props_password_sub(frame, app, area, sub);
    }
    if let Some(b) = dates_sub {
        render_global_dates(frame, app, area, b);
    }
}

/// Agenda's Global Date Settings box.
///
/// Fifteen rows, two of which are doors to boxes of their own: Display
/// format, holding the seven settings a Date column also carries, and
/// Input format.  Two more appear only when another setting asks for them,
/// the way `Show am/pm` does on the column box.
fn render_global_dates(frame: &mut Frame, app: &App, area: Rect, b: &DatesBox) {
    let dlg = centered_rect(66, 22, area);
    frame.render_widget(Clear, dlg);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title_top(Line::from(" Global Date Settings ").alignment(Alignment::Center))
        .title_bottom(super::box_footer(app, true, "ENTER when done, ESC to cancel", dlg.width)
                          .alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);
    let inner_w = inner.width as usize;

    let rev        = app.theme.item_selected_field;
    let dlabel     = app.theme.dialog_label;
    let dlabel_sel = app.theme.dialog_label_sel;
    const LVAL: usize = 28;

    let rows = app.file_props_dates_rows();
    let row_for = |f: DatesField| -> Line<'static> {
        let on  = b.active_field == f;
        let lab = pad_label(&format!(" {}", dates_label(f)), LVAL);
        let mut spans = vec![Span::styled(lab, if on { dlabel_sel } else { dlabel })];
        if on && b.editing && dates_is_typed(f) {
            let w = inner_w.saturating_sub(LVAL + 1);
            spans.extend(super::setting_value_spans(&b.text_buf, b.text_cur, 0, w, true, rev));
        } else {
            let val = dates_value(f, &b.globals);
            if on { spans.push(Span::styled(val, rev)) } else { spans.push(Span::raw(val)) }
        }
        Line::from(spans)
    };
    // A row that is not on show leaves its line blank rather than closing
    // up, so the box keeps one height and nothing moves under the cursor.
    let slot = |f: DatesField| -> Line<'static> {
        if rows.contains(&f) { row_for(f) } else { Line::from("") }
    };

    let lines = vec![
        Line::from(""),
        row_for(DatesField::DisplayFormat),
        row_for(DatesField::InputFormat),
        Line::from(""),
        row_for(DatesField::Morning),
        row_for(DatesField::Afternoon),
        row_for(DatesField::Evening),
        Line::from(""),
        row_for(DatesField::WeekBegin),
        row_for(DatesField::WeekEnd),
        row_for(DatesField::FirstQuarter),
        row_for(DatesField::YearBegin),
        row_for(DatesField::YearEnd),
        Line::from(""),
        row_for(DatesField::MonthAlone),
        slot(DatesField::MonthDay),
        Line::from(""),
        row_for(DatesField::DoneAction),
        slot(DatesField::DoneWhen),
        row_for(DatesField::DoneFile),
    ];
    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);

    if let Some(p) = b.set_pick {
        render_dates_choices(frame, app, area, p);
    }
    if let Some(i) = &b.input_sub {
        render_input_format(frame, app, area, i);
    }
    if let Some(d) = &b.display_sub {
        render_display_format_sub(frame, app, area, d);
    }
}

/// A Choices list over one of the Global Date Settings rows.
fn render_dates_choices(frame: &mut Frame, app: &App, area: Rect, p: DatesPick) {
    let entries = dates_choice_list(p.field);
    if entries.is_empty() { return }
    let w = entries.iter().map(|e| e.chars().count()).max().unwrap_or(4).max(12) + 4;
    let h = entries.len() as u16 + 2;
    let dlg = centered_rect(w as u16, h, area);
    frame.render_widget(Clear, dlg);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title_top(Line::from(format!(" {} ", dates_label(p.field).trim_end_matches(':')))
                       .alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);
    let lines: Vec<Line> = entries.iter().enumerate().map(|(i, e)| {
        let txt = format!(" {:<w$}", e, w = inner.width as usize - 1);
        if i == p.cursor { Line::from(Span::styled(txt, app.theme.item_selected_field)) }
        else { Line::from(Span::raw(txt)) }
    }).collect();
    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);
}

/// Agenda's Input Format box: how a typed date is read back.
///
/// Kept apart from the display format on purpose, as Agenda keeps it: how
/// a date is written down and how it is read are two questions.
fn render_input_format(frame: &mut Frame, app: &App, area: Rect, i: &InputBox) {
    let dlg = centered_rect(56, 7, area);
    frame.render_widget(Clear, dlg);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title_top(Line::from(" Input Format ").alignment(Alignment::Center))
        .title_bottom(super::box_footer(app, true, "ENTER when done, ESC to cancel", dlg.width)
                          .alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);

    let rev        = app.theme.item_selected_field;
    let dlabel     = app.theme.dialog_label;
    let dlabel_sel = app.theme.dialog_label_sel;
    const LVAL: usize = 26;

    let row = |f: InputField| -> Line<'static> {
        let on  = i.active_field == f;
        let lab = pad_label(&format!(" {}", input_label(f)), LVAL);
        let val = input_value(f, &i.fmt);
        Line::from(vec![
            Span::styled(lab, if on { dlabel_sel } else { dlabel }),
            if on { Span::styled(val, rev) } else { Span::raw(val) },
        ])
    };
    let lines = vec![
        Line::from(""),
        row(InputField::Order),
        row(InputField::Sep),
        row(InputField::Clock),
        Line::from(""),
    ];
    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);

    if let Some(cur) = i.set_pick {
        let entries = input_choice_list(i.active_field);
        let w = entries.iter().map(|e| e.chars().count()).max().unwrap_or(4).max(10) + 4;
        let h = entries.len() as u16 + 2;
        let sub = centered_rect(w as u16, h, area);
        frame.render_widget(Clear, sub);
        let sb = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Double)
            .title_top(Line::from(format!(" {} ", input_label(i.active_field).trim_end_matches(':')))
                           .alignment(Alignment::Center))
            .style(app.theme.dialog_border);
        frame.render_widget(sb.clone(), sub);
        let si = sb.inner(sub);
        let ls: Vec<Line> = entries.iter().enumerate().map(|(n, e)| {
            let txt = format!(" {:<w$}", e, w = si.width as usize - 1);
            if n == cur { Line::from(Span::styled(txt, app.theme.item_selected_field)) }
            else { Line::from(Span::raw(txt)) }
        }).collect();
        frame.render_widget(Paragraph::new(ls).style(app.theme.dialog), si);
    }
}

/// The Global Date Settings box: the file's own date settings.
///
/// The same seven a Date column has, drawn the same way and off the same
/// tables, because they are the same settings -- these are the ones a
/// column's are measured against.
///
/// Agenda keeps these one box further in, behind a Display format row, but
/// the other seven rows that box holds are not here, so the box standing
/// between would have held one row reading "press ENTER again".
fn render_display_format_sub(frame: &mut Frame, app: &App, area: Rect, d: &DisplayFormatSub) {
    let dlg = centered_rect(66, 12, area);
    frame.render_widget(Clear, dlg);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title_top(Line::from(" Display Format ").alignment(Alignment::Center))
        .title_bottom(super::box_footer(app, true, "ENTER when done, ESC to cancel", dlg.width)
                          .alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);
    let inner_w = inner.width as usize;

    let rev        = app.theme.item_selected_field;
    let dlabel     = app.theme.dialog_label;
    let dlabel_sel = app.theme.dialog_label_sel;
    const LVAL: usize = 28;
    const RLAB: usize = 38;
    let rval = inner_w.saturating_sub(9);

    let fs = |label: String, val: String, target: PropsField| -> Vec<Span<'static>> {
        if d.active_field == target {
            vec![Span::styled(label, dlabel_sel), Span::styled(val, rev)]
        } else {
            vec![Span::styled(label, dlabel), Span::raw(val)]
        }
    };
    let left  = |l: &str| pad_label(l, LVAL);
    let right = |l: &str| pad_label(l, rval.saturating_sub(RLAB));
    let f = &d.fmt;

    let disp_label = match &f.display {
        DateDisplay::Custom(_) => "Custom".to_string(),
        x => DISPLAYS.iter().find(|(_, y)| y == x)
                     .map_or("?".to_string(), |(l, _)| l.to_string()),
    };
    let mut lines = vec![
        Line::from(""),
        Line::from(fs(left(" Display date and/or time:"), disp_label, PropsField::DateDisplay)),
    ];

    if matches!(f.display, DateDisplay::Custom(_)) {
        let on = d.active_field == PropsField::Pattern;
        let mut spans = vec![Span::styled(pad_label(" Pattern:", LVAL),
                                          if on { dlabel_sel } else { dlabel })];
        let w = inner_w.saturating_sub(LVAL + 1);
        if on {
            spans.extend(super::setting_value_spans(&d.pattern_buf, d.pattern_cur, 0, w,
                                                    d.editing, rev));
        } else {
            spans.push(Span::raw(d.pattern_buf.clone()));
        }
        lines.push(Line::from(spans));
        for _ in 0..3 { lines.push(Line::from("")); }
    } else {
        let ampm_shown = f.clock == Clock::Hr12;
        let dow   = if f.show_dow  { "Yes" } else { "No" };
        let ampm  = if f.show_ampm { "Yes" } else { "No" };
        let clock = TIME_SEPS.iter(); let _ = clock;
        for (llab, lval, ltgt, rcell) in [
            (" Show day of week:", dow.to_string(), PropsField::ShowDow,
             Some(("Clock:", match f.clock { Clock::Hr24 => "24 hr", Clock::Hr12 => "12 hr" }.to_string(),
                   PropsField::Clock))),
            (" Date format:", date_code_label(&f.code), PropsField::DateFmtCode,
             ampm_shown.then(|| ("Show am/pm:", ampm.to_string(), PropsField::ShowAmPm))),
            (" Date separator:",
             DATE_SEPS.iter().find(|(_, c)| *c == f.date_sep).map_or("?", |(l, _)| *l).to_string(),
             PropsField::DateSep,
             Some(("Time separator:",
                   TIME_SEPS.iter().find(|(_, t)| *t == f.time_sep).map_or("?", |(l, _)| *l).to_string(),
                   PropsField::TimeSep))),
        ] {
            let mut spans = fs(left(llab), lval, ltgt);
            if let Some((rlab, rvl, rtgt)) = rcell {
                pad_spans_to(&mut spans, RLAB);
                spans.extend(fs(right(rlab), rvl, rtgt));
            }
            lines.push(Line::from(spans));
        }
        lines.push(Line::from(""));
    }

    let live = DateFmt {
        display: match &f.display {
            DateDisplay::Custom(_) => DateDisplay::Custom(d.pattern_buf.clone()),
            x => x.clone(),
        },
        ..f.clone()
    };
    lines.push(Line::from(""));
    lines.push(centred("Formatted Sample", inner_w));
    lines.push(centred(&format_date_value("2026-03-04 15:16:00", &live), inner_w));
    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);

    if let Some(p) = d.set_pick {
        render_choices_list(frame, app, area, p, Some(&d.fmt));
    }
}

fn render_file_props_password_sub(frame: &mut Frame, app: &App, area: Rect, sub: &FilePropsPasswordSub) {
    let dlg = centered_rect(52, 7, area);
    frame.render_widget(Clear, dlg);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title_top(Line::from(" Set File Password ").alignment(Alignment::Center))
        .title_bottom(super::box_footer(app, true, "ENTER to confirm, ESC to cancel", dlg.width).alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);

    let dlabel     = app.theme.dialog_label;
    let dlabel_sel = app.theme.dialog_label_sel;
    let rev        = app.theme.item_selected_field;
    let label_w = 22usize;
    let fw = (inner.width as usize).saturating_sub(label_w + 1);

    let cur_active  = sub.has_current && sub.active == 0;
    let pw_active   = (!sub.has_current && sub.active == 0) || (sub.has_current && sub.active == 1);
    let pw2_active  = (!sub.has_current && sub.active == 1) || (sub.has_current && sub.active == 2);

    let stars = |s: &str| "*".repeat(s.chars().count());
    let field = |s: &str| format!("{:<width$}", stars(s), width = fw);

    let err_line = || -> Line<'static> {
        if let Some(err) = &sub.error {
            Line::from(Span::styled(format!("  {err}"), Style::default().add_modifier(Modifier::BOLD)))
        } else {
            Line::from("")
        }
    };

    // 5 inner lines:
    //   no current password: blank | pw | pw2 | blank | error
    //   has current password: blank | cur | pw  | pw2  | error
    let pw_label = if sub.has_current { "  New password:" } else { "  Password:" };
    let mut lines: Vec<Line> = vec![Line::from("")];
    if sub.has_current {
        lines.push(Line::from(vec![
            Span::styled(format!("{:<w$}", "  Current password:", w = label_w), if cur_active { dlabel_sel } else { dlabel }),
            Span::styled(field(&sub.cur_buf), if cur_active { rev } else { Style::default() }),
        ]));
    }
    lines.push(Line::from(vec![
        Span::styled(format!("{:<w$}", pw_label, w = label_w), if pw_active { dlabel_sel } else { dlabel }),
        Span::styled(field(&sub.pw_buf), if pw_active { rev } else { Style::default() }),
    ]));
    lines.push(Line::from(vec![
        Span::styled(format!("{:<w$}", "  Re-enter password:", w = label_w), if pw2_active { dlabel_sel } else { dlabel }),
        Span::styled(field(&sub.pw2_buf), if pw2_active { rev } else { Style::default() }),
    ]));
    if !sub.has_current {
        lines.push(Line::from(""));
    }
    lines.push(err_line());

    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);
}

// ── Head-field category picker ───────────────────────────────────────────────
//
// F3 on the Head setting of Column Properties or Section Properties.  Drawn
// from `render.rs` after every box, because it is an overlay on a box that
// stays open: `view::render` draws the column's box and `render_sec_props_dialog`
// the section's, so anything drawn earlier would be painted over.
//
// Not the `cat_picker` overlay above, which belongs to the Column *Add* form:
// that one also carries an inline category create row, a delete confirmation
// and the search header, none of which this list answers to.  The rows are
// built with the same prefix helper, so the two read as the same list.
pub fn render_head_pick(frame: &mut Frame, app: &App, area: Rect) {
    let (cursor, scroll, what) = match (&app.col_mode, &app.sec_mode) {
        (ColMode::Props { head_pick: Some(p), .. }, _) => (p.cursor, p.scroll, "column"),
        (_, SectionMode::Props { head_pick: Some(p), .. }) => (p.cursor, p.scroll, "section"),
        _ => return,
    };

    let rev  = app.theme.item_selected_field;
    let dim  = Style::default().add_modifier(Modifier::DIM);
    let flat = flatten_cats(&app.categories);

    let mut rows: Vec<Line<'static>> = Vec::new();
    if flat.is_empty() {
        rows.push(Line::from(Span::styled(" (no categories)", dim)));
    } else {
        for (i, cat) in flat.iter().enumerate() {
            let note_ind = cat_note_indicator(&app.categories, cat.id);
            rows.push(Line::from(vec![
                Span::raw(catmgr::picker_prefix(cat.depth, cat.kind, note_ind)),
                if i == cursor { Span::styled(cat.name.clone(), rev) }
                else           { Span::raw(cat.name.clone()) },
            ]));
        }
    }

    const MAX_ROWS: usize = 20;
    let n = rows.len();
    let h = (n.min(MAX_ROWS) as u16 + 3).min(area.height.saturating_sub(4)).max(5);
    let rect = centered_rect(44, h, area);
    frame.render_widget(Clear, rect);

    let block = Block::default().borders(Borders::ALL)
        .title(" Choices ").style(app.theme.dialog_border);
    frame.render_widget(block.clone(), rect);
    let inner = block.inner(rect);

    let list_h = inner.height.saturating_sub(1) as usize;
    let offset = scroll.min(cursor)
        .max(cursor.saturating_sub(list_h.saturating_sub(1)))
        .min(n.saturating_sub(list_h));
    app.list_view.publish(list_h, offset);

    let mut lines = vec![Line::from(Span::raw(format!(" Select category for {} head", what)))];
    lines.extend(rows.into_iter().skip(offset).take(list_h));
    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);
}

/// F3's Choices list for an enumerated setting in Column Properties.
///
/// The head's picker next door lists categories; this lists the values a
/// setting can take.  Agenda offers one on every setting in that box, so the
/// list is short and the box is sized to it rather than to a fixed height.
pub fn render_props_choices(frame: &mut Frame, app: &App, area: Rect) {
    let ColMode::Props { set_pick: Some(p), date_fmt, .. } = &app.col_mode else { return };
    render_choices_list(frame, app, area, *p, date_fmt.as_ref());
}

/// Draw a setting's Choices list.
///
/// Shared by the column's box and the file's Display Format box, which
/// offer the same lists for the same settings.
fn render_choices_list(frame: &mut Frame, app: &App, area: Rect,
                       p: SetPick, fmt: Option<&DateFmt>) {
    let entries = props_choice_list(p.field, fmt);
    if entries.is_empty() { return; }

    let rev = app.theme.item_selected_field;
    let label = match p.field {
        PropsField::Link        => "Link with other sections",
        PropsField::ShowDow     => "Show day of week",
        PropsField::Clock       => "Clock",
        PropsField::ShowAmPm    => "Show am/pm",
        PropsField::DateSep     => "Date separator",
        PropsField::DateDisplay => "Display date and/or time",
        PropsField::DateFmtCode => "Date format",
        PropsField::TimeSep     => "Time separator",
        _                       => "Setting",
    };

    let w = (entries.iter().map(|e| e.chars().count()).max().unwrap_or(0) + 4)
                .max(label.chars().count() + 10)
                .max(20) as u16;
    // Date format offers twenty-one, which will not fit a short terminal, so
    // the list scrolls rather than being drawn off the bottom of the screen.
    let h = ((entries.len() as u16 + 3).min(area.height.saturating_sub(2))).max(5);
    let rect = centered_rect(w, h, area);
    frame.render_widget(Clear, rect);

    let block = Block::default().borders(Borders::ALL)
        .title(" Choices ").style(app.theme.dialog_border);
    frame.render_widget(block.clone(), rect);
    let inner = block.inner(rect);

    let list_h = inner.height.saturating_sub(1) as usize;
    let offset = p.cursor.saturating_sub(list_h.saturating_sub(1))
                  .min(entries.len().saturating_sub(list_h));
    let mut lines = vec![Line::from(Span::raw(format!(" Select {}", label)))];
    for (i, e) in entries.iter().enumerate().skip(offset).take(list_h) {
        lines.push(Line::from(vec![
            Span::raw("  "),
            if i == p.cursor { Span::styled(e.clone(), rev) } else { Span::raw(e.clone()) },
        ]));
    }
    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);
}

/// How wide a row of spans is, in characters.
fn spans_width(spans: &[Span<'static>]) -> usize {
    spans.iter().map(|s| s.content.chars().count()).sum()
}

/// Pad a row of spans out to column `col`, so the next one starts there.
///
/// Dialog rows that put two settings side by side used to be spaced with
/// hand-counted runs of blanks, which lined up only by luck and stopped
/// lining up the moment a label or a value changed length.
fn pad_spans_to(spans: &mut Vec<Span<'static>>, col: usize) {
    let w = spans_width(spans);
    if col > w { spans.push(Span::raw(" ".repeat(col - w))); }
}

/// A label padded to `w`, so its value lands on a fixed column.
fn pad_label(label: &str, w: usize) -> String {
    let mut s = label.to_string();
    while s.chars().count() < w { s.push(' '); }
    s
}

/// A line with `text` centred across `width`.
fn centred(text: &str, width: usize) -> Line<'static> {
    let pad = width.saturating_sub(text.chars().count()) / 2;
    Line::from(format!("{}{}", " ".repeat(pad), text))
}
