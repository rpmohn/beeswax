use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph},
};
use crate::app::{App, DateFilterField, DateFilterShow, FilterState, SortPicker, ViewMgrMode, ViewPropsField, flatten_cats, section_item_indices, cat_note_indicator, stored_scroll_start};
use crate::model::{DateFilterRange, DateFmtCode, FilterOp};
use crate::app::SortState;
use super::{catmgr, centered_rect, cursor_split};

pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();

    // Draw the View screen as background, which brings the menu bar with it --
    // Alt still opens the View menus from here.  The Ctrl hints this comment
    // used to point at the title bar for are on the popup's own border now.
    super::view::render(frame, app);

    // ── ViewMgr popup ─────────────────────────────────────────────────────────
    let view_count = 1 + app.inactive_views.len();
    let popup_h = ((view_count as u16) + 4).clamp(6, area.height.saturating_sub(4));
    let popup_w = 52u16.min(area.width.saturating_sub(4));
    let popup_rect = centered_rect(popup_w, popup_h, area);

    frame.render_widget(Clear, popup_rect);

    let block = Block::default()
        .borders(Borders::ALL)
        .style(app.theme.dialog_border)
        .title_top(Line::from(" View Manager ").alignment(Alignment::Center))
        .title_bottom(
            Line::from(" ^\u{2191}/^\u{2193} move \u{00B7} ENTER when done, ESC to cancel ")
                .alignment(Alignment::Center),
        );
    frame.render_widget(block.clone(), popup_rect);
    let inner = block.inner(popup_rect);

    // The window the paging keys step by. One padding line sits above the list,
    // and the list itself does not scroll: the popup grows to the view count and
    // is clamped only when that will not fit, so the offset is always 0.
    app.list_view.publish((inner.height as usize).saturating_sub(1), 0);

    // ── View list ─────────────────────────────────────────────────────────────
    let cursor = app.vmgr_state.cursor;
    let voi    = app.view_order_idx;
    let count  = 1 + app.inactive_views.len();
    let mut lines: Vec<Line> = Vec::new();

    lines.push(Line::from(""));  // top padding

    for i in 0..count {
        let view = if i == voi { &app.view }
                   else {
                       let ii = if i < voi { i } else { i - 1 };
                       &app.inactive_views[ii]
                   };
        let marker = if i == voi { ">" } else { " " };
        let cursor_here = i == cursor;

        let line = if cursor_here {
            match &app.vmgr_state.mode {
                ViewMgrMode::Rename { buffer, cursor: buf_cur } => {
                    let (left, hi, right) = cursor_split(buffer, *buf_cur);
                    Line::from(vec![
                        Span::raw(format!("{} ", marker)),
                        Span::raw(left),
                        Span::styled(hi, app.theme.item_selected_field),
                        Span::raw(right),
                    ])
                }
                _ => Line::from(vec![
                    Span::raw(format!("{} ", marker)),
                    Span::styled(view.name.clone(), app.theme.item_selected_field),
                ]),
            }
        } else {
            Line::from(vec![
                Span::raw(format!("{} ", marker)),
                Span::raw(view.name.clone()),
            ])
        };
        lines.push(line);
    }

    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);

    // ── ConfirmDelete overlay ─────────────────────────────────────────────────
    if let ViewMgrMode::ConfirmDelete { yes } = &app.vmgr_state.mode {
        let view_name = if cursor == voi {
            app.view.name.as_str()
        } else {
            let ii = if cursor < voi { cursor } else { cursor - 1 };
            app.inactive_views.get(ii).map(|v| v.name.as_str()).unwrap_or("")
        };

        let modal_rect = centered_rect(48, 7, area);
        frame.render_widget(Clear, modal_rect);
        let del_block = Block::default().borders(Borders::ALL)
            .border_type(BorderType::Plain)
            .title(" Delete View? ").style(app.theme.dialog_border);
        frame.render_widget(del_block.clone(), modal_rect);
        let del_inner = del_block.inner(modal_rect);

        let rev = app.theme.item_selected_field;
        let iw = del_inner.width as usize;
        let btn_line = super::yes_no_line(iw, *yes, rev);

        let del_rows = vec![
            Line::from(""),
            Line::from(Span::raw(format!("  \"{}\"", view_name))),
            Line::from(""),
            btn_line,
            Line::from(""),
        ];
        frame.render_widget(Paragraph::new(del_rows).style(app.theme.dialog), del_inner);
    }
}

/// Renders the View Properties / Add View dialog as a floating overlay over any screen.
pub fn render_view_props_overlay(frame: &mut Frame, app: &App, area: Rect) {
    let props = match &app.vmgr_state.mode {
        ViewMgrMode::Props { .. } => match &app.vmgr_state.mode { ViewMgrMode::Props {
            is_new,
            name_buf, name_cur, name_editing,
            sec_cursor,
            sort_state,
            sec_sort_method, sec_sort_order, sec_sort_picker,
            sec_add_picker,
            filter_state, filter_scroll, filter_cursor,
            hide_empty_sections, hide_done_items, hide_dependent_items,
            hide_inherited_items, hide_column_heads, section_separators, number_items,
            active_field, sec_scroll, name_scroll, view_stats_open, ..
        } => (*is_new, name_buf, *name_cur, *name_scroll, *name_editing, *sec_cursor, sort_state,
              *sec_sort_method, *sec_sort_order, sec_sort_picker, sec_add_picker,
              filter_state, *filter_scroll, *filter_cursor,
              *hide_empty_sections, *hide_done_items,
              *hide_dependent_items, *hide_inherited_items, *hide_column_heads,
              *section_separators, *number_items, *active_field, *sec_scroll, *view_stats_open),
        _ => return },
        _ => return,
    };
    let (is_new, name_buf, name_cur, name_scroll, name_editing, sec_cursor, sort_state,
         sec_sort_method, sec_sort_order, sec_sort_picker, sec_add_picker,
         filter_state, filter_scroll, filter_cursor,
         hes, hdi, hdep, hii, hch, ss, ni, active_field, sec_scroll, view_stats_open) = props;

    // The view being edited (for is_new this is the draft in inactive_views)
    let v_cursor = app.vmgr_state.cursor;
    let voi      = app.view_order_idx;
    let view_ref = if v_cursor == voi { &app.view }
                   else {
                       let ii = if v_cursor < voi { v_cursor } else { v_cursor - 1 };
                       app.inactive_views.get(ii).unwrap_or(&app.view)
                   };

    // Five boxes draw over this one; only the innermost names keys.
    let vprops_focused = matches!(&app.vmgr_state.mode, ViewMgrMode::Props {
        filter_state: FilterState::Closed, sort_state: SortState::Closed,
        sec_sort_picker: None, sec_add_picker: None, view_stats_open: false, .. });

    let dlg = centered_rect(66, 19, area);
    frame.render_widget(Clear, dlg);
    let title = if is_new { " Add View " } else { " View Properties " };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .style(app.theme.dialog_border)
        .title_top(Line::from(title).alignment(Alignment::Center))
        .title_bottom(super::box_footer(app, vprops_focused, "ENTER when done, ESC to cancel", dlg.width).alignment(Alignment::Center));
    frame.render_widget(block.clone(), dlg);
    let inner = block.inner(dlg);
    let content = inner;

    let rev       = app.theme.item_selected_field;
    let dlabel    = app.theme.dialog_label;
    let dlabel_sel = app.theme.dialog_label_sel;
    let iw  = content.width as usize;

    // Layout constants
    let left_w   = 36usize;   // left column width (labels + values)
    let right_x  = left_w;   // right column starts here

    let yn = |v: bool| if v { "Yes" } else { "No" };

    // Helper: build a Yes/No field line with separate label and value spans.
    let bool_line = |label: &str, val: bool, field: ViewPropsField, right: &str| -> Line<'static> {
        let val_str = yn(val);
        let val_w   = left_w.saturating_sub(label.chars().count());
        let is_active = active_field == field;
        let lbl_style = super::dlabel_style(is_active, dlabel, dlabel_sel);
        let mut spans: Vec<Span<'static>> = if is_active {
            let pad = val_w.saturating_sub(val_str.chars().count());
            vec![
                Span::styled(label.to_string(), lbl_style),
                Span::styled(val_str.to_string(), rev),
                Span::raw(" ".repeat(pad)),
            ]
        } else {
            vec![
                Span::styled(label.to_string(), lbl_style),
                Span::raw(format!("{:<w$}", val_str, w = val_w)),
            ]
        };
        if !right.is_empty() {
            spans.push(Span::raw(right.to_string()));
        }
        Line::from(spans)
    };

    // Sections list on right side (visible starting from sec_scroll).
    let sec_names: Vec<&str> = view_ref.sections.iter().map(|s| s.name.as_str()).collect();
    let right_avail = iw.saturating_sub(right_x);
    let is_secs_active   = active_field == ViewPropsField::Sections;
    let is_filter_active = active_field == ViewPropsField::Filter;
    let can_scroll_up   = sec_scroll > 0;
    let can_scroll_down = sec_scroll + 6 < sec_names.len();

    // Precompute filter entries for right-column display.
    let view_filter_entries: Vec<String> = view_ref.filter.iter()
        .map(|f| app.filter_entry_label(f, view_ref.date_filter.as_ref()))
        .collect();
    let filter_entry_w = right_avail.saturating_sub(2);
    let filter_total   = view_filter_entries.len();
    let filter_start   = filter_scroll.min(if filter_total > 2 { filter_total - 2 } else { 0 });

    // Returns (prefix, text, highlight, text_style) for each right-column slot.
    // prefix is unstyled; text_style applies when highlight=false (labels use dlabel/dlabel_sel).
    // slot 0 → blank, slot 1 → "Sections:" header, slots 2-7 → up to 6 section names,
    // slot 8 → "Filter:" label, slots 9-10 → filter entry lines.
    let right_slot = |slot: usize| -> (String, String, bool, Style) {
        match slot {
            0 => (String::new(), String::new(), false, Style::default()),
            1 => {
                let lbl_style = super::dlabel_style(is_secs_active, dlabel, dlabel_sel);
                (String::new(), "Sections:".chars().take(right_avail).collect(), false, lbl_style)
            }
            n if n >= 2 && n <= 7 => {
                let offset = n - 2;
                let idx = sec_scroll + offset;
                if let Some(name) = sec_names.get(idx) {
                    let arrow = if offset == 0 && can_scroll_up { "↑" }
                                else if offset == 5 && can_scroll_down { "↓" }
                                else { " " };
                    let prefix = format!("{} ", arrow);
                    let name_text: String = name.chars().take(25).collect();
                    let hi = is_secs_active && idx == sec_cursor;
                    (prefix, name_text, hi, Style::default())
                } else if n == 2 && is_secs_active && sec_names.is_empty() {
                    // No sections yet: show a highlighted blank so the cursor is visible.
                    (String::new(), " ".to_string(), true, Style::default())
                } else {
                    (String::new(), String::new(), false, Style::default())
                }
            }
            10 => {
                // Filter: label line (aligns with Number items row)
                let lbl_style = super::dlabel_style(is_filter_active, dlabel, dlabel_sel);
                ("".to_string(), "Filter:".chars().take(right_avail).collect(), false, lbl_style)
            }
            11 => {
                // Filter entry line 1 (aligns with blank row)
                let entry_idx = filter_start;
                let row_raw = view_filter_entries.get(entry_idx).map(|s| s.as_str()).unwrap_or("");
                let mut row_str: String = row_raw.chars().take(filter_entry_w).collect();
                let hi = is_filter_active && filter_cursor == entry_idx;
                // Highlight the entry only, not the rest of the row; an empty slot
                // still needs one cell so the cursor stays visible.
                if hi && row_str.is_empty() { row_str.push(' '); }
                let arrow = if filter_start > 0 { "\u{25B2}" } else { " " };
                (format!("{} ", arrow), row_str, hi, Style::default())
            }
            12 => {
                // Filter entry line 2 (aligns with View statistics row)
                let entry_idx = filter_start + 1;
                let row_raw = view_filter_entries.get(entry_idx).map(|s| s.as_str()).unwrap_or("");
                let mut row_str: String = row_raw.chars().take(filter_entry_w).collect();
                let hi = is_filter_active && filter_cursor == entry_idx;
                if hi && row_str.is_empty() { row_str.push(' '); }
                let arrow = if filter_start + 2 < filter_total { "\u{25BC}" } else { " " };
                (format!("{} ", arrow), row_str, hi, Style::default())
            }
            _ => (String::new(), String::new(), false, Style::default()),
        }
    };

    // Build a single Line from left text (already padded to left_w) and right slot.
    let row_with_right = |left_padded: String, slot: usize| -> Line<'static> {
        let (prefix, right_text, highlight, text_style) = right_slot(slot);
        if highlight {
            Line::from(vec![
                Span::raw(left_padded),
                Span::raw(prefix),
                Span::styled(right_text, rev),
            ])
        } else if right_text.is_empty() {
            Line::from(format!("{}{}", left_padded, prefix))
        } else {
            Line::from(vec![
                Span::raw(format!("{}{}", left_padded, prefix)),
                Span::styled(right_text, text_style),
            ])
        }
    };

    // View statistics: item count.
    let item_count = {
        let mut seen = std::collections::HashSet::new();
        for si in 0..view_ref.sections.len() {
            for gi in section_item_indices(&app.items, view_ref, si, &app.categories) {
                seen.insert(gi);
            }
        }
        seen.len()
    };

    // ── Build the dialog lines ─────────────────────────────────────────────────
    let name_field_w = left_w.saturating_sub("View name:   ".len()).min(20);

    // Row 0: blank
    let mut rows: Vec<Line<'static>> = vec![Line::from("")];

    // Row 1: View name | Sections:
    {
        let label = " View name:   ";
        let (_, right_text, _, _) = right_slot(0);
        let right_padded = format!("{:>width$}", right_text, width = right_avail);
        if active_field == ViewPropsField::Name && name_editing {
            let mut spans = vec![Span::styled(label.to_string(), dlabel_sel)];
            spans.extend(super::text_field_spans(name_buf, name_cur, name_scroll, name_field_w, Style::default(), rev));
            spans.push(Span::raw(right_padded));
            rows.push(Line::from(spans));
        } else if active_field == ViewPropsField::Name {
            // Selected but not editing — highlight only the text characters.
            let displayed: String = name_buf.chars().take(name_field_w).collect();
            let val_w = left_w.saturating_sub(label.chars().count());
            let pad = val_w.saturating_sub(displayed.chars().count());
            rows.push(Line::from(vec![
                Span::styled(label.to_string(), dlabel_sel),
                Span::styled(displayed, rev),
                Span::raw(" ".repeat(pad)),
                Span::raw(right_padded),
            ]));
        } else {
            let displayed: String = name_buf.chars().take(name_field_w).collect();
            let val_w = left_w.saturating_sub(label.chars().count());
            rows.push(Line::from(vec![
                Span::styled(label.to_string(), dlabel),
                Span::raw(format!("{:<w$}", displayed, w = val_w)),
                Span::raw(right_padded),
            ]));
        }
    }

    // Helper: build a single sorting-field line with separate label/value spans.
    let sort_line = |label: &'static str, val: &str, field: ViewPropsField, slot: usize| -> Line<'static> {
        let val_w = left_w.saturating_sub(label.chars().count());
        let (right_prefix, right_text, right_hi, text_style) = right_slot(slot);
        let right_spans: Vec<Span<'static>> = if right_hi {
            vec![Span::raw(right_prefix), Span::styled(right_text, rev)]
        } else if right_text.is_empty() {
            vec![Span::raw(right_prefix)]
        } else {
            vec![Span::raw(right_prefix), Span::styled(right_text, text_style)]
        };
        if active_field == field {
            let pad = val_w.saturating_sub(val.chars().count());
            let mut spans = vec![
                Span::styled(label, dlabel_sel),
                Span::styled(val.to_string(), rev),
                Span::raw(" ".repeat(pad)),
            ];
            spans.extend(right_spans);
            Line::from(spans)
        } else {
            let mut spans = vec![
                Span::styled(label, dlabel),
                Span::raw(format!("{:<w$}", val, w = val_w)),
            ];
            spans.extend(right_spans);
            Line::from(spans)
        }
    };

    // Row 2: Item sorting | sec[0]
    rows.push(sort_line(" Item sorting:      ", "...", ViewPropsField::ItemSorting, 1));

    // Row 3: Section sorting | sec[1]
    rows.push(sort_line(" Section sorting:   ", sec_sort_method.label(), ViewPropsField::SectionSorting, 2));

    // Row 4: "  Order:" if section sort != None, else blank | sec[2]
    if sec_sort_method != crate::model::SectionSortMethod::None {
        rows.push(sort_line("   Order:           ", sec_sort_order.label(), ViewPropsField::SectionSortOrder, 3));
    } else {
        rows.push(row_with_right(format!("{:<w$}", "", w = left_w), 3));
    }

    // Row 5-11: Yes/No fields, right column continues
    let bool_fields: &[(_, _, ViewPropsField)] = &[
        (" Hide empty sections:   ", hes,  ViewPropsField::HideEmptySections),
        (" Hide done items:       ", hdi,  ViewPropsField::HideDoneItems),
        (" Hide dependent items:  ", hdep, ViewPropsField::HideDependentItems),
        (" Hide inherited items:  ", hii,  ViewPropsField::HideInheritedItems),
        (" Hide column heads:     ", hch,  ViewPropsField::HideColumnHeads),
        (" Section separators:    ", ss,   ViewPropsField::SectionSeparators),
        (" Number items:          ", ni,   ViewPropsField::NumberItems),
    ];
    for (row_offset, (label, val, field)) in bool_fields.iter().enumerate() {
        let slot = 4 + row_offset;
        let (right_prefix, right_text, right_hi, text_style) = right_slot(slot);
        if active_field == *field {
            let val_str = yn(*val);
            let val_w   = left_w.saturating_sub(label.chars().count());
            let pad     = val_w.saturating_sub(val_str.chars().count());
            let right_spans: Vec<Span<'static>> = if right_hi {
                vec![Span::raw(right_prefix), Span::styled(right_text, rev)]
            } else if right_text.is_empty() {
                vec![Span::raw(right_prefix)]
            } else {
                vec![Span::raw(right_prefix), Span::styled(right_text, text_style)]
            };
            let mut spans = vec![
                Span::styled(label.to_string(), dlabel_sel),
                Span::styled(val_str.to_string(), rev),
                Span::raw(" ".repeat(pad)),
            ];
            spans.extend(right_spans);
            rows.push(Line::from(spans));
        } else if right_hi {
            let val_str = yn(*val);
            let val_w   = left_w.saturating_sub(label.chars().count());
            rows.push(Line::from(vec![
                Span::styled(label.to_string(), dlabel),
                Span::raw(format!("{:<w$}", val_str, w = val_w)),
                Span::raw(right_prefix),
                Span::styled(right_text, rev),
            ]));
        } else if right_text.is_empty() {
            rows.push(bool_line(label, *val, *field, ""));
        } else {
            // Non-highlighted right text with a style (label slot 10).
            let val_str = yn(*val);
            let val_w   = left_w.saturating_sub(label.chars().count());
            rows.push(Line::from(vec![
                Span::styled(label.to_string(), dlabel),
                Span::raw(format!("{:<w$}", val_str, w = val_w)),
                Span::raw(right_prefix),
                Span::styled(right_text, text_style),
            ]));
        }
    }

    // Row 12: blank | filter entry 1
    rows.push(row_with_right(format!("{:<w$}", "", w = left_w), 11));

    // Row 13: View statistics | filter entry 2
    rows.push(sort_line(" View statistics:   ", "...", ViewPropsField::ViewStatistics, 12));

    // Row 14: blank
    rows.push(Line::from(""));

    // Row 15: View protection
    {
        let label = " View protection:   ";
        let val   = "Global (No protection)";
        let val_w = left_w.saturating_sub(label.chars().count());
        if active_field == ViewPropsField::ViewProtection {
            rows.push(Line::from(vec![
                Span::styled(label, dlabel_sel),
                Span::styled(val, rev),
            ]));
        } else {
            rows.push(Line::from(vec![
                Span::styled(label, dlabel),
                Span::raw(format!("{:<w$}", val, w = val_w)),
            ]));
        }
    }

    // Row 16: blank
    rows.push(Line::from(""));

    frame.render_widget(Paragraph::new(rows).style(app.theme.dialog), content);

    // ── View Statistics popup (F3 on View statistics field) ───────────────────
    if view_stats_open {
        let sec_count  = view_ref.sections.len();
        let popup_w    = 36u16;
        let popup_h    = 6u16;
        let popup_rect = centered_rect(popup_w, popup_h, area);
        frame.render_widget(Clear, popup_rect);
        let popup_block = Block::default()
            .borders(Borders::ALL)
            .title_top(Line::from(" View Statistics ").alignment(Alignment::Center))
            .title_bottom(Line::from(" Press any key to continue ").alignment(Alignment::Center))
            .style(app.theme.dialog_border);
        frame.render_widget(popup_block.clone(), popup_rect);
        let popup_inner = popup_block.inner(popup_rect);
        let lines: Vec<Line<'static>> = vec![
            Line::from(""),
            Line::from(vec![
                Span::styled("  Sections in view:   ", app.theme.dialog_label),
                Span::raw(sec_count.to_string()),
            ]),
            Line::from(vec![
                Span::styled("  Items in view:      ", app.theme.dialog_label),
                Span::raw(item_count.to_string()),
            ]),
            Line::from(""),
        ];
        frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), popup_inner);
    }

    // ── Section sort picker popup ─────────────────────────────────────────────
    if let Some((target, cursor)) = sec_sort_picker {
        let (title, choices): (&str, Vec<&str>) = match target {
            crate::app::SecSortTarget::Method => (
                " Choices ",
                crate::model::SectionSortMethod::ALL.iter().map(|m| m.label()).collect(),
            ),
            crate::app::SecSortTarget::Order => (
                " Choices ",
                crate::model::SortOrder::ALL.iter().map(|o| o.label()).collect(),
            ),
        };
        let h = (choices.len() as u16 + 4).min(area.height.saturating_sub(4));
        let w = 30u16.min(area.width.saturating_sub(4));
        let pick_rect = centered_rect(w, h, area);
        frame.render_widget(Clear, pick_rect);
        let pick_block = Block::default()
            .borders(Borders::ALL)
            .title_top(Line::from(title).alignment(Alignment::Center))
            .style(app.theme.dialog_border);
        frame.render_widget(pick_block.clone(), pick_rect);
        let pick_inner = pick_block.inner(pick_rect);
        let mut pick_lines: Vec<Line<'static>> = vec![Line::from("")];
        for (i, label) in choices.iter().enumerate() {
            if i == *cursor {
                pick_lines.push(Line::from(Span::styled(
                    format!(" {}", label),
                    app.theme.item_selected_field,
                )));
            } else {
                pick_lines.push(Line::from(format!(" {}", label)));
            }
        }
        frame.render_widget(Paragraph::new(pick_lines).style(app.theme.dialog), pick_inner);
    }

    // ── Filter picker overlay (F3 on Filter field) ───────────────────────────
    if let FilterState::Open { cursor, scroll, entries } = filter_state {
        let cursor        = *cursor;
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
                None => match view_ref.date_filter.as_ref().filter(|df| df.cat_id == cat.id) {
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

    // ── Date Filter dialog (F3 on a Date category in the filter picker) ──────
    if let FilterState::DateFilter {
        cat_id, show, start_buf, start_cur, end_buf, end_cur,
        range, active_field, cal, err_flash, help, fmt_code, editing, ..
    } = filter_state {
        let cat_name = flatten_cats(&app.categories).iter()
            .find(|c| c.id == *cat_id).map(|c| c.name.clone()).unwrap_or_default();
        render_date_filter_dialog(
            frame, app, area, &cat_name,
            *show, start_buf, *start_cur, end_buf, *end_cur,
            *range, *active_field, *err_flash, *editing,
        );
        // F1 help is the topmost layer.
        if *help {
            render_date_help(frame, app, area, fmt_code);
        }
        // F3 calendar sits on top of the dialog.
        if let Some((y, m, d)) = cal {
            super::view::render_calendar(frame, app, area, *y, *m, *d, None);
        }
    }

    // ── Section Select picker (F3 on Sections field) ──────────────────────────
    if let Some((picker_cur, picker_scroll)) = sec_add_picker {
        let cats = flatten_cats(&app.categories);
        // Collect cat_ids already used as sections in this view
        let used_ids: std::collections::HashSet<usize> =
            view_ref.sections.iter().map(|s| s.cat_id).collect();

        const MAX_ROWS: usize = 16;
        let picker_h = (cats.len().min(MAX_ROWS) as u16 + 3).max(6).min(area.height.saturating_sub(4));
        let picker_w = 50u16.min(area.width.saturating_sub(4));
        let pick_rect = centered_rect(picker_w, picker_h, area);
        frame.render_widget(Clear, pick_rect);
        let pick_block = Block::default()
            .borders(Borders::ALL)
            .style(app.theme.dialog_border)
            .title_top(Line::from(" Section Select ").alignment(Alignment::Center))
            .title_bottom(super::box_footer(app, true, "ENTER to accept", pick_rect.width).alignment(Alignment::Center));
        frame.render_widget(pick_block.clone(), pick_rect);
        let pick_inner = pick_block.inner(pick_rect);

        let view_name = view_ref.name.as_str();
        let view_label = format!(" Current View: {}", view_name);
        let view_line = Line::from(Span::styled(view_label, app.theme.dialog_label));

        let visible = (pick_inner.height as usize).saturating_sub(1); // -1 for header line
        let start = stored_scroll_start(*picker_scroll, *picker_cur, visible);
        app.list_view.publish(visible, start);
        let rev = app.theme.item_selected_field;

        let mut pick_lines: Vec<Line<'static>> = vec![view_line];
        for (i, entry) in cats.iter().enumerate().skip(start).take(visible) {
            let in_all   = view_ref.sec_all.contains(&entry.id);
            let in_subs  = view_ref.sec_subs.contains(&entry.id);
            let is_sec   = used_ids.contains(&entry.id);
            let marker = if in_all { "A" } else if in_subs { "S" } else if is_sec { "*" } else { " " };
            let note_ind = cat_note_indicator(&app.categories, entry.id);
            let highlighted = i == *picker_cur;
            pick_lines.push(Line::from(vec![
                Span::raw(format!(" {}\u{2502}{}", marker,
                    catmgr::picker_prefix(entry.depth, entry.kind, note_ind))),
                if highlighted {
                    Span::styled(entry.name.clone(), rev)
                } else {
                    Span::raw(entry.name.clone())
                },
            ]));
        }
        frame.render_widget(Paragraph::new(pick_lines).style(app.theme.dialog), pick_inner);
    }

    // ── Sort dialog overlay (when F3 opens Item Sorting sub-dialog) ───────────
    if let SortState::Dialog {
        sort_new, primary_on, primary_order, primary_na, primary_cat_id, primary_seq,
        secondary_on, secondary_order, secondary_na, secondary_cat_id, secondary_seq,
        active_field: sf, picker,
    } = sort_state {
        let picker_ref: Option<&SortPicker> = picker.as_ref();
        super::view::render_sort_dialog(
            frame, app, area,
            " Item Sorting in All Sections ",
            *sort_new,
            *primary_on, *primary_order, *primary_na, *primary_cat_id, *primary_seq,
            *secondary_on, *secondary_order, *secondary_na, *secondary_cat_id, *secondary_seq,
            *sf, picker_ref,
        );
    }
}

#[allow(clippy::too_many_arguments)]
/// F1 over Start/End: what the field accepts. The numeric examples follow the
/// view's own date format, so they show the field order that actually applies.
pub fn render_date_help(
    frame: &mut ratatui::Frame, app: &App, area: ratatui::layout::Rect, fmt_code: &DateFmtCode,
) {
    let dlabel = app.theme.dialog_label;

    // What this hint is about is the order the fields are typed in, so the
    // twenty codes collapse to three.  The six that are not date layouts at
    // all -- the day and week numbers, and the relative pair -- have no field
    // order to show, and fall back to the default.
    let numeric = match fmt_code {
        DateFmtCode::DDMMYY | DateFmtCode::DDMMYYYY
        | DateFmtCode::DDMMM | DateFmtCode::DDMMMYY | DateFmtCode::DDMMMYYYY
                                        => "9/11    9/11/26    2026-11-09",
        DateFmtCode::YYMMDD | DateFmtCode::YYYYMMDD
        | DateFmtCode::YYDDMM | DateFmtCode::YYYYDDMM
                                        => "2026/11/9          2026-11-09",
        _                               => "11/9    11/9/26    2026-11-09",
    };

    // Nineteen rows of text, so twenty-one with the borders: the list below
    // gained a token line on each half, relative and fixed.  centered_rect
    // clamps to the area, so a short terminal loses the bottom of the box
    // rather than drawing outside it.
    let dlg_rect = centered_rect(62, 21, area);
    frame.render_widget(Clear, dlg_rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title(Line::from(" Start / End Date ").alignment(Alignment::Center))
        .title_bottom(Line::from(" Press any key to continue ").alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg_rect);
    let inner = block.inner(dlg_rect);

    let head = |s: &'static str| Line::from(Span::styled(s, dlabel));
    let body = |s: String|       Line::from(Span::raw(s));
    let item = |s: &str|         Line::from(Span::raw(format!("     {}", s)));

    let lines = vec![
        Line::from(""),
        body(" Leave a field blank for an open end: no Start date means".into()),
        body(" the earliest date in the file, no End date the latest.".into()),
        Line::from(""),
        head(" Relative — re-read from the system date every time:"),
        item("today      yesterday     tomorrow"),
        item("monday .. sunday   (this week, starting Monday)"),
        item("+7d  -3w  +1m  -1y   (sign, number, then d/w/m/y)"),
        item("t   t+1  w-2  m+5  y-1   (t, then a signed offset)"),
        Line::from(""),
        head(" Fixed — worked out once, when you type them:"),
        item("next friday        last tuesday"),
        item("3 days   -2 weeks   a month   1 yr"),
        item("mb  me  mb-1  me-1   (first / last of a month)"),
        item(numeric),
        Line::from(""),
        head(" Keys:"),
        item("F3   pick this date from a calendar"),
        Line::from(""),
    ];
    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);
}

pub fn render_date_filter_dialog(
    frame:      &mut ratatui::Frame,
    app:        &App,
    area:       ratatui::layout::Rect,
    cat_name:   &str,
    show:       DateFilterShow,
    start_buf:  &str,
    start_cur:  usize,
    end_buf:    &str,
    end_cur:    usize,
    range:      DateFilterRange,
    active:     DateFilterField,
    err_flash:  Option<std::time::Instant>,
    editing:    bool,
) {
    let rev      = app.theme.item_selected_field;
    let dlabel   = app.theme.dialog_label;
    let dlabel_s = app.theme.dialog_label_sel;

    // Indent and label column, matching Agenda's Date Filter box layout.
    const IND:     &str  = "   ";
    const LABEL_W: usize = 17;
    const VALUE_W: usize = 14;

    // Only "Assigned" has a date range to configure; the other choices blank the
    // lower fields out. The box keeps its size and every row keeps its position.
    let show_only = show != DateFilterShow::Assigned;

    let dlg_rect = centered_rect(60, 9, area);
    frame.render_widget(Clear, dlg_rect);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .title(Line::from(" Date Filter ").alignment(Alignment::Center))
        .title_bottom(super::box_footer(app, !app.date_filter_child_open(), "ENTER to accept, ESC to cancel", dlg_rect.width).alignment(Alignment::Center))
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), dlg_rect);
    let inner = block.inner(dlg_rect);
    let iw = inner.width as usize;

    let has_bounds = !start_buf.trim().is_empty() || !end_buf.trim().is_empty();

    let label_span = |text: &str, field: DateFilterField| -> Span<'static> {
        Span::styled(
            format!("{:<w$}", text, w = LABEL_W),
            if active == field { dlabel_s } else { dlabel },
        )
    };

    // "if they are <value>  to  <category>" — the value cycles in place.
    let show_line = {
        let val   = show.label();
        let vpad  = VALUE_W.saturating_sub(val.chars().count());
        let cat_w = iw.saturating_sub(IND.len() + LABEL_W + VALUE_W + 5);
        let cat: String = cat_name.chars().take(cat_w).collect();
        // "Clear filter" isn't a description of what to show, so it drops the
        // sentence lead-in — but keeps its column, so nothing shifts.
        let lead = if show == DateFilterShow::Clear {
            Span::raw(" ".repeat(LABEL_W))
        } else {
            label_span("if they are", DateFilterField::Show)
        };
        Line::from(vec![
            Span::raw(IND),
            lead,
            Span::styled(val, if active == DateFilterField::Show { rev } else { Style::default() }),
            Span::raw(" ".repeat(vpad)),
            Span::styled("to   ", dlabel),
            Span::raw(cat),
        ])
    };

    // A rejected exit inverts the offending field briefly — see DATE_FILTER_FLASH.
    let flashing = err_flash.is_some_and(|t| t.elapsed() < crate::app::DATE_FILTER_FLASH);

    // Editable date field (Start or End).
    let date_row = |label: &str, field: DateFilterField, buf: &str, cur: usize| -> Line<'static> {
        let field_w = iw.saturating_sub(IND.len() + LABEL_W);
        let mut spans = vec![Span::raw(IND), label_span(label, field)];
        if flashing && active == field {
            spans.push(Span::styled(buf.chars().take(field_w).collect::<String>(), rev));
        } else if active == field {
            // The whole date while the cursor is merely on it, a caret once F2
            // has opened it.  A caret used to sit at the end of the date in
            // both states, which read as an edit already under way in a box
            // that had not been asked for one -- and on an empty field it was
            // the only mark the row had, so a setting with no date in it
            // looked like one being typed.
            spans.extend(super::setting_value_spans(buf, cur, 0, field_w, editing, rev));
        } else {
            let shown: String = buf.chars().take(field_w).collect();
            spans.push(Span::raw(shown));
        }
        Line::from(spans)
    };

    let mut lines = vec![
        Line::from(""),
        if show == DateFilterShow::Clear { Line::from("") }
        else { Line::from(Span::styled(" Show items", dlabel)) },
        show_line,
    ];
    if show_only {
        // Same rows, no content: the box and every other line stay put.
        lines.extend([Line::from(""), Line::from(""), Line::from("")]);
    } else {
        lines.push(date_row("Start date:", DateFilterField::Start, start_buf, start_cur));
        lines.push(date_row("End date:",   DateFilterField::End,   end_buf,   end_cur));
        // With neither bound set there is no range to be inside or outside of,
        // so the row blanks out entirely and navigation skips it.
        lines.push(if has_bounds {
            Line::from(vec![
                Span::raw(IND),
                label_span("Items should be:", DateFilterField::Range),
                Span::styled(range.label(),
                    if active == DateFilterField::Range { rev } else { Style::default() }),
            ])
        } else {
            Line::from("")
        });
    }
    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);
}
