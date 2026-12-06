use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, ModifierKeyCode};
use crate::app::{App, AppScreen, AskChoice, AssignMode, CalStep, ChoicesKind, PAGE_FULL, CatInsert, CatMode, CatPropsField, ColMode, ColFormField, ColPos, CursorPos, CustomizeSubMode, DateFilterField, FilePropsField, FilterState, FKeyMod, MenuState, Mode, PropsField, SaveState, SecPropsField, SectionInsert, SectionMode, SortState, ViewMgrMode, ViewPropsField};

// ── Keys with no chord held ──────────────────────────────────────────────────

/// A key event with nothing but Shift held.
///
/// A handler that takes a bare `KeyCode` cannot tell `Ctrl+j` from `j`, so an
/// unclaimed chord runs the bare-key verb -- which is how `Ctrl+x` once opened
/// the delete-view dialog in the View Manager. Handlers that have no use for a
/// chord take this instead, and the only way to build one is to have checked.
///
/// Shift passes through: it is part of the character (`O`, `X`) and of
/// `Shift+Tab`. Everything else is excluded, Super and Meta included, so a
/// chord no terminal convention covers cannot slip past either.
#[derive(Clone, Copy)]
pub struct BareKey(KeyCode);

impl BareKey {
    fn new(code: KeyCode, modifiers: KeyModifiers) -> Option<Self> {
        modifiers.difference(KeyModifiers::SHIFT).is_empty().then_some(BareKey(code))
    }

    fn code(self) -> KeyCode { self.0 }

    /// Hand the key to `f` only if no chord is held, and swallow it otherwise.
    /// Swallowing is the point: the caller has already decided this screen owns
    /// the key, so falling through to anything else would be worse.
    fn dispatch(code: KeyCode, modifiers: KeyModifiers, app: &mut App,
                f: fn(&mut App, BareKey)) {
        if let Some(key) = BareKey::new(code, modifiers) { f(app, key); }
    }
}

// ── Shared single-line text-field editor ─────────────────────────────────────

#[derive(PartialEq)]
enum LineEditResult { Handled, Confirm, Cancel, Unhandled }

/// Shared single-line text editor. Handles Ctrl+U/K/Y/A/E, Ctrl+Left/Right,
/// Left/Right, Home/End, Backspace, Delete, and printable char insertion.
/// Returns Confirm on Enter, Cancel on Esc, Unhandled for unrecognized keys,
/// and Handled for everything else — with buf/cursor/kill updated in place.
fn line_edit(
    code:      KeyCode,
    modifiers: KeyModifiers,
    buf:       &mut String,
    cursor:    &mut usize,
    kill:      &mut String,
) -> LineEditResult {
    let ctb = |s: &str, n: usize| -> usize {
        s.char_indices().nth(n).map(|(b, _)| b).unwrap_or(s.len())
    };
    let ctrl        = modifiers.contains(KeyModifiers::CONTROL);
    let no_ctrl_alt = !ctrl && !modifiers.contains(KeyModifiers::ALT);

    if ctrl {
        match code {
            KeyCode::Char('u') | KeyCode::Char('U') => {
                let bp  = ctb(buf, *cursor);
                *kill   = buf[..bp].to_string();
                *buf    = buf[bp..].to_string();
                *cursor = 0;
            }
            KeyCode::Char('k') | KeyCode::Char('K') => {
                let bp = ctb(buf, *cursor);
                *kill  = buf[bp..].to_string();
                buf.truncate(bp);
            }
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                let bp  = ctb(buf, *cursor);
                let ins = kill.clone();
                buf.insert_str(bp, &ins);
                *cursor += ins.chars().count();
            }
            KeyCode::Char('a') | KeyCode::Char('A') => *cursor = 0,
            KeyCode::Char('e') | KeyCode::Char('E') => *cursor = buf.chars().count(),
            KeyCode::Left  => *cursor = crate::app::buf_word_left(buf,  *cursor),
            KeyCode::Right => *cursor = crate::app::buf_word_right(buf, *cursor),
            _ => return LineEditResult::Unhandled,
        }
        return LineEditResult::Handled;
    }

    match code {
        KeyCode::Enter     => return LineEditResult::Confirm,
        KeyCode::Esc       => return LineEditResult::Cancel,
        KeyCode::Left      => { if *cursor > 0 { *cursor -= 1; } }
        KeyCode::Right     => { let n = buf.chars().count(); if *cursor < n { *cursor += 1; } }
        KeyCode::Home      => *cursor = 0,
        KeyCode::End       => *cursor = buf.chars().count(),
        KeyCode::Backspace => {
            if *cursor > 0 {
                *cursor -= 1;
                let bp = ctb(buf, *cursor);
                buf.remove(bp);
            }
        }
        KeyCode::Delete => {
            let n = buf.chars().count();
            if *cursor < n {
                let bp = ctb(buf, *cursor);
                buf.remove(bp);
            }
        }
        KeyCode::Char(ch) if no_ctrl_alt => {
            let bp = ctb(buf, *cursor);
            buf.insert(bp, ch);
            *cursor += 1;
        }
        _ => return LineEditResult::Unhandled,
    }
    LineEditResult::Handled
}

pub fn handle_event(app: &mut App, event: Event) {
    let Event::Key(KeyEvent { code, modifiers, kind, .. }) = event else { return };

    // ── Modifier-only key events (requires enhanced keyboard protocol) ────────
    if let KeyCode::Modifier(mk) = code {
        match kind {
            KeyEventKind::Press | KeyEventKind::Repeat => {
                app.fkey_mod = match mk {
                    ModifierKeyCode::LeftShift  | ModifierKeyCode::RightShift   => FKeyMod::Shift,
                    ModifierKeyCode::LeftControl | ModifierKeyCode::RightControl => FKeyMod::Ctrl,
                    ModifierKeyCode::LeftAlt    | ModifierKeyCode::RightAlt     => FKeyMod::Alt,
                    _ => app.fkey_mod,
                };
            }
            KeyEventKind::Release => {
                let released = match mk {
                    ModifierKeyCode::LeftShift  | ModifierKeyCode::RightShift   => Some(FKeyMod::Shift),
                    ModifierKeyCode::LeftControl | ModifierKeyCode::RightControl => Some(FKeyMod::Ctrl),
                    ModifierKeyCode::LeftAlt    | ModifierKeyCode::RightAlt     => Some(FKeyMod::Alt),
                    _ => None,
                };
                if released == Some(app.fkey_mod) {
                    app.fkey_mod = FKeyMod::Normal;
                }
            }
        }
        return;
    }

    // Ignore key releases for regular keys
    if !matches!(kind, KeyEventKind::Press | KeyEventKind::Repeat) {
        return;
    }

    // Any open list's scroll comes from what the renderer last drew, so movement
    // starts from the real window rather than a guessed one.
    app.sync_list_scroll();

    // Ctrl+Q quit, Ctrl+S save — the two whole-file commands, and the only
    // two keys handled above every dialog and every is_editing() gate.
    //
    // Both are XON/XOFF in a cooked terminal (0x11 and 0x13).  Raw mode
    // clears IXON, which is what lets either of them arrive at all.
    if modifiers.contains(KeyModifiers::CONTROL) && code == KeyCode::Char('q') {
        app.trigger_quit();
        return;
    }
    if modifiers.contains(KeyModifiers::CONTROL) && code == KeyCode::Char('s') {
        app.save_requested();
        return;
    }

    // Ask-save dialog takes priority
    if matches!(app.save_state, SaveState::AskOnQuit { .. }) {
        BareKey::dispatch(code, modifiers, app, handle_ask_save);
        return;
    }

    // File Properties dialog takes priority
    if matches!(app.save_state, SaveState::FileProps { .. }) {
        handle_file_props(app, code, modifiers);
        return;
    }

    // Menu takes priority over all other input
    if !matches!(app.menu, MenuState::Closed) {
        BareKey::dispatch(code, modifiers, app, handle_menu);
        return;
    }

    // Assignment Profile takes priority
    if matches!(app.assign_mode, AssignMode::Profile { .. }) {
        handle_assign_profile(app, code, modifiers);
        return;
    }

    // Section Properties dialog (and sort sub-dialogs) take priority
    if matches!(app.sec_mode, SectionMode::Props { .. }) {
        handle_sec_props(app, code, modifiers);
        return;
    }

    // Section auto-remove error (any key dismisses)
    if matches!(app.sec_mode, SectionMode::AutoRemoveError) {
        app.sec_close_auto_error();
        return;
    }

    // Section remove confirmation takes priority
    if matches!(app.sec_mode, SectionMode::ConfirmRemove { .. }) {
        BareKey::dispatch(code, modifiers, app, handle_sec_confirm_remove);
        return;
    }

    // Section Add choices picker takes priority
    if matches!(app.sec_mode, SectionMode::Choices { .. }) {
        handle_sec_choices(app, code, modifiers);
        return;
    }

    // Section Add form takes priority
    if matches!(app.sec_mode, SectionMode::Add { .. }) {
        BareKey::dispatch(code, modifiers, app, handle_sec_form);
        return;
    }

    // Calendar picker takes priority
    if matches!(app.col_mode, ColMode::Calendar { .. }) {
        handle_col_calendar(app, code, modifiers);
        return;
    }

    // SetTime modal takes priority
    if matches!(app.col_mode, ColMode::SetTime { .. }) {
        handle_col_set_time(app, code, modifiers);
        return;
    }

    // Sub-category picker (F3 on standard column) takes priority
    if matches!(app.col_mode, ColMode::SubPick { .. }) {
        handle_col_sub_pick(app, code, modifiers);
        return;
    }

    // Item search bar takes priority when active
    if app.item_search.is_some() {
        if modifiers.contains(KeyModifiers::CONTROL) {
            match code {
                KeyCode::Char('u') | KeyCode::Char('U') => { app.search_ctrl_u(); return; }
                KeyCode::Char('k') | KeyCode::Char('K') => { app.search_ctrl_k(); return; }
                KeyCode::Char('y') | KeyCode::Char('Y') => { app.search_ctrl_y(); return; }
                KeyCode::Char('a') | KeyCode::Char('A') => { app.search_ctrl_a(); return; }
                KeyCode::Char('e') | KeyCode::Char('E') => { app.search_ctrl_e(); return; }
                KeyCode::Left                           => { app.search_word_left();  return; }
                KeyCode::Right                          => { app.search_word_right(); return; }
                _ => {}
            }
        }
        match code {
            KeyCode::Enter     => app.search_confirm(),
            KeyCode::Esc       => app.search_cancel(),
            KeyCode::Backspace => app.search_backspace(),
            KeyCode::Left      => app.search_cursor_left(),
            KeyCode::Right     => app.search_cursor_right(),
            KeyCode::Home      => app.search_ctrl_a(),
            KeyCode::End       => app.search_ctrl_e(),
            KeyCode::Char(ch)  => app.search_char(ch),
            _ => {}
        }
        return;
    }

    // Item Properties modal takes priority
    if matches!(app.mode, Mode::ItemProps { .. }) {
        handle_item_props(app, code, modifiers);
        return;
    }

    // Remove-item confirmation takes priority
    if matches!(app.mode, Mode::ConfirmDeleteItem { .. }) {
        BareKey::dispatch(code, modifiers, app, handle_item_confirm_delete);
        return;
    }

    // Discard-item confirmation takes priority
    if matches!(app.mode, Mode::ConfirmDiscardItem { .. }) {
        BareKey::dispatch(code, modifiers, app, handle_item_confirm_discard);
        return;
    }

    // Remove-column confirmation takes priority
    if matches!(app.col_mode, ColMode::ConfirmRemove { .. }) {
        BareKey::dispatch(code, modifiers, app, handle_col_confirm_remove);
        return;
    }

    // Quick-add category picker takes priority
    if matches!(app.col_mode, ColMode::QuickAdd { .. }) {
        handle_col_quick_add(app, code, modifiers);
        return;
    }

    // Column Properties modal takes priority
    if matches!(app.col_mode, ColMode::Props { .. }) {
        handle_col_props(app, code, modifiers);
        return;
    }

    // Choices picker takes priority over form
    if matches!(app.col_mode, ColMode::Choices { .. }) {
        handle_col_choices(app, code, modifiers);
        return;
    }

    // Column form modal takes priority over view input
    if matches!(app.col_mode, ColMode::Form { .. }) {
        handle_col_form(app, code, modifiers);
        return;
    }

    // Column move mode
    if matches!(app.col_mode, ColMode::Move) {
        BareKey::dispatch(code, modifiers, app, handle_col_move);
        return;
    }

    // Undo / Redo — Ctrl+Z / Ctrl+Y (universal); also u / r
    // Ctrl+Y is only redo when NOT in an editing field (otherwise it yanks).
    // Ctrl+PgDn/PgUp — cycle through views (universal, not in edit fields).
    if modifiers.contains(KeyModifiers::CONTROL) {
        match code {
            KeyCode::Char('z') if !app.is_editing() => { app.undo(); return; }
            KeyCode::Char('y') if !app.is_editing() => { app.redo(); return; }
            KeyCode::Char('r') if !app.is_editing() => { app.redo(); return; }
            KeyCode::PageDown  if !app.is_editing() => { app.cycle_view_next(); return; }
            KeyCode::PageUp    if !app.is_editing() => { app.cycle_view_prev(); return; }
            _ => {}
        }
    }

    // Utilities Customize dialog takes priority
    if app.customize_state.is_some() {
        handle_customize(app, code, modifiers);
        return;
    }

    // View Properties dialog can appear over any screen
    if matches!(app.vmgr_state.mode, ViewMgrMode::Props { .. }) {
        handle_vmgr_props(app, code, modifiers);
        return;
    }

    // View Manager screen — handled here to avoid catch-all dirty marking for navigation
    if matches!(app.screen, AppScreen::ViewMgr) {
        handle_vmgr(app, code, modifiers);
        return;
    }

    // Determine which handler to call without holding a borrow on app
    match app.screen {
        AppScreen::View => {
            let in_normal  = matches!(app.mode, Mode::Normal);
            let in_create  = matches!(app.mode, Mode::Create { .. });
            let in_edit    = matches!(app.mode, Mode::Edit   { .. });
            if      in_normal { handle_view_normal(app, code, modifiers) }
            else if in_create { handle_view_input(app, code, modifiers) }
            else if in_edit   { handle_view_input(app, code, modifiers) }
        }
        AppScreen::CatMgr => {
            let in_warning = matches!(app.cat_state.mode, CatMode::ProtectedWarning { .. });
            let in_confirm = matches!(app.cat_state.mode, CatMode::ConfirmDelete { .. });
            let in_props   = matches!(app.cat_state.mode, CatMode::Props { .. });
            let in_move    = matches!(app.cat_state.mode, CatMode::Move);
            let in_normal  = matches!(app.cat_state.mode, CatMode::Normal);
            let in_edit    = matches!(app.cat_state.mode, CatMode::Edit   { .. });
            let in_create  = matches!(app.cat_state.mode, CatMode::Create { .. });
            if      in_warning { app.cat_close_protected_warning() }
            else if in_confirm { BareKey::dispatch(code, modifiers, app, handle_catmgr_confirm_delete) }
            else if in_props   { handle_catmgr_props(app, code, modifiers) }
            else if in_move    { BareKey::dispatch(code, modifiers, app, handle_catmgr_move) }
            else if in_normal  { handle_catmgr_normal(app, code, modifiers) }
            else if in_edit    { handle_catmgr_input(app, code, modifiers) }
            else if in_create  { handle_catmgr_input(app, code, modifiers) }
        }
        AppScreen::ViewMgr => {} // handled above as priority block
    }
}

// ── Ask-save dialog handler ───────────────────────────────────────────────────

fn handle_ask_save(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Char(' ')                      => app.ask_save_toggle(),
        KeyCode::Char('y') | KeyCode::Char('Y') => {
            app.ask_save_set_choice(AskChoice::Yes);
            app.ask_save_confirm();
        }
        KeyCode::Char('n') | KeyCode::Char('N') => {
            app.ask_save_set_choice(AskChoice::No);
            app.ask_save_no();
        }
        KeyCode::Esc => app.ask_save_cancel(),
        KeyCode::Enter => {
            let choice = if let SaveState::AskOnQuit { choice } = &app.save_state {
                *choice
            } else {
                return;
            };
            match choice {
                AskChoice::Yes => app.ask_save_confirm(),
                _              => app.ask_save_no(),
            }
        }
        _ => {}
    }
}

// ── View handlers ─────────────────────────────────────────────────────────────

fn handle_view_normal(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // Non-char keys can complete a pending two-key sequence.
    if let Some(pending) = app.vi_pending {
        match (pending, code) {
            ('z', KeyCode::Enter) => {
                app.vi_pending = None;
                app.scroll_to_top();
                return;
            }
            (_, KeyCode::Char(_)) => {
                // Char keys reach handle_view_normal_vi via the Char arm below — do nothing here.
            }
            _ => {
                // Unknown sequence: discard pending, fall through to process the key normally.
                app.vi_pending = None;
            }
        }
    }

    if modifiers.contains(KeyModifiers::CONTROL) {
        match code {
            KeyCode::Char('f') | KeyCode::Char('F') => {
                app.cursor_pgdn(app.body_height.get().max(1));
                return;
            }
            KeyCode::Char('b') | KeyCode::Char('B') => {
                app.cursor_pgup(app.body_height.get().max(1));
                return;
            }
            // Move the column under the cursor.  Alt+direction adds one instead.
            KeyCode::Char('h') | KeyCode::Left  => { app.col_move_left();  return; }
            KeyCode::Char('l') | KeyCode::Right => { app.col_move_right(); return; }
            _ => {}
        }
    }
    if modifiers.contains(KeyModifiers::ALT) {
        match code {
            // Alt+direction adds the structure on that side: a column to the
            // left or right, a section below or above.  Moving a column is
            // Ctrl+direction, handled further up.
            KeyCode::Char('h') | KeyCode::Left  => app.col_quick_add(ColPos::Left),
            KeyCode::Char('l') | KeyCode::Right => app.col_quick_add(ColPos::Right),
            KeyCode::Char('j') | KeyCode::Down  => app.sec_quick_add(SectionInsert::Below),
            KeyCode::Char('k') | KeyCode::Up    => app.sec_quick_add(SectionInsert::Above),
            // No Alt+s.  Sorting a section is a verb acting on the thing
            // under the cursor, which is the bare-key layer; Alt is for
            // adding structure.  It is bare s now, and S for every section.
            //
            // No Alt+F4.  It called item_remove directly -- the same thing x
            // and Delete do, but with the confirmation skipped -- and it was
            // documented nowhere.  Removing from a section asks; discarding
            // everywhere is Shift+Delete and asks too.
            _ => {}
        }
        return;
    }
    match code {
        KeyCode::Up       => app.cursor_up(),
        KeyCode::Down     => app.cursor_down(),
        KeyCode::PageUp   => app.cursor_pgup(app.body_height.get().max(1)),
        KeyCode::PageDown => app.cursor_pgdn(app.body_height.get().max(1)),
        KeyCode::Home if modifiers.contains(KeyModifiers::CONTROL) => app.cursor_first(),
        KeyCode::End  if modifiers.contains(KeyModifiers::CONTROL) => app.cursor_last(),
        KeyCode::Home if modifiers.contains(KeyModifiers::SHIFT)   => app.cursor_section_prev(),
        KeyCode::End  if modifiers.contains(KeyModifiers::SHIFT)   => app.cursor_section_next(),
        KeyCode::Home     => app.cursor_home(),
        KeyCode::End      => app.cursor_end(),
        KeyCode::Left  | KeyCode::BackTab => app.cursor_col_left(),
        KeyCode::Right | KeyCode::Tab    => app.cursor_col_right(),
        KeyCode::Enter if modifiers.contains(KeyModifiers::SHIFT) => app.cursor_up(),
        KeyCode::Enter  => app.cursor_down(),
        KeyCode::Char('/') => app.search_open(),
        KeyCode::Insert => app.begin_create_blank(),
        KeyCode::F(2)   => app.begin_edit(),
        KeyCode::F(4)   => app.item_mark_done(),
        KeyCode::F(3)   => {
            if app.col_cursor == 0 {
                app.assign_open();
            } else {
                let is_date = app.view.columns.get(app.col_cursor - 1)
                    .map(|c| c.date_fmt.is_some())
                    .unwrap_or(false);
                if is_date { app.col_open_calendar(); }
                else       { app.col_open_sub_pick(); }
            }
        }
        KeyCode::F(5)   => app.open_note(),
        KeyCode::F(6)   => {
            if app.col_cursor == 0 {
                match app.cursor {
                    CursorPos::SectionHead(_) => app.sec_open_props(),
                    CursorPos::Item { .. }    => app.item_open_props(),
                }
            } else {
                app.col_open_props();
            }
        }
        KeyCode::Delete => {
            if modifiers.contains(KeyModifiers::SHIFT) {
                if app.col_cursor == 0 {
                    if matches!(app.cursor, CursorPos::Item { .. }) {
                        app.item_open_confirm_discard();
                    }
                }
            } else if app.col_cursor == 0 {
                match app.cursor {
                    CursorPos::SectionHead(_) => app.sec_open_confirm_remove(),
                    CursorPos::Item { .. }    => app.item_open_confirm_delete(),
                }
            } else {
                match app.cursor {
                    // On the column head: remove the column. On an item: drop that
                    // item's assignment to the column's category.
                    CursorPos::SectionHead(_) => app.col_open_confirm_remove(),
                    CursorPos::Item { .. }    => app.col_clear_item_value(),
                }
            }
        }
        KeyCode::F(8)   => app.open_view_mgr(),
        KeyCode::F(9)   => app.toggle_catmgr(),
        KeyCode::F(10)  => app.open_menu(),
        KeyCode::Char(ch) if !modifiers.contains(KeyModifiers::CONTROL)
                          && !modifiers.contains(KeyModifiers::ALT) =>
            handle_view_normal_vi(app, shift_char(ch, modifiers)),
        _ => {}
    }
}

/// Fold SHIFT into the character itself.
///
/// Without the keyboard-enhancement protocol the terminal does the shifting and
/// sends 'O' outright.  With it, a terminal may instead send the base key plus a
/// SHIFT modifier, which would otherwise match the lower-case arm.
fn shift_char(ch: char, modifiers: KeyModifiers) -> char {
    if modifiers.contains(KeyModifiers::SHIFT) { ch.to_ascii_uppercase() } else { ch }
}

/// Vi-mode character handler for Normal mode.
/// Maps hjkl, i, o, O, zz; ignores all other printable keys.
fn handle_view_normal_vi(app: &mut App, ch: char) {
    // Resolve pending two-key sequences first.
    if let Some(pending) = app.vi_pending.take() {
        match (pending, ch) {
            ('z', 'z') | ('z', '.') => app.scroll_center(),
            ('z', '-')              => app.scroll_to_bottom(),
            ('g', 'g')              => app.cursor_first(),
            _ => handle_view_normal_vi(app, ch),  // discard first key, process second
        }
        return;
    }

    match ch {
        'j' => app.cursor_down(),
        'k' => app.cursor_up(),
        'h' => app.cursor_col_left(),
        'l' => app.cursor_col_right(),
        'H' => app.cursor_screen_top(),
        'M' => app.cursor_screen_middle(),
        'L' => app.cursor_screen_bottom(),
        '{' => app.cursor_home(),
        '}' => app.cursor_end(),
        'G' => app.cursor_last(),
        'i' => app.begin_edit(),
        'o' => app.begin_create_blank(),
        'O' => app.begin_create_above(),
        'g' => app.vi_pending = Some('g'),
        'z' => app.vi_pending = Some('z'),
        'x' => match app.cursor {
            CursorPos::SectionHead(_) => app.sec_open_confirm_remove(),
            CursorPos::Item { .. }    => app.item_open_confirm_delete(),
        },
        // Shift+Delete's vi twin.  x removes the item from this section's
        // category; X discards it from every category, the larger version of
        // the same verb, as O is of o and N of n.  It asks first, and
        // item_discard pushes undo.
        'X' => app.item_open_confirm_discard(),
        // Sort this section now, or every section.  Sections set to sort on
        // demand do nothing until one of these.
        's' => app.sec_sort_now(),
        'S' => app.sec_sort_all(),
        'n' => app.search_next(),
        'N' => app.search_prev(),
        '?' => app.search_open_backward(),
        'u' => app.undo(),
        _   => {}   // all other printable keys are no-ops in vi normal mode
    }
}

fn handle_view_input(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if modifiers.contains(KeyModifiers::CONTROL) {
        match code {
            KeyCode::Char('u') | KeyCode::Char('U') => { app.edit_ctrl_u(); return; }
            KeyCode::Char('k') | KeyCode::Char('K') => { app.edit_ctrl_k(); return; }
            KeyCode::Char('y') | KeyCode::Char('Y') => { app.edit_ctrl_y(); return; }
            KeyCode::Char('a') | KeyCode::Char('A') => { app.edit_cursor_home(); return; }
            KeyCode::Char('e') | KeyCode::Char('E') => { app.edit_cursor_end(); return; }
            KeyCode::Left                           => { app.edit_word_left();  return; }
            KeyCode::Right                          => { app.edit_word_right(); return; }
            _ => {}
        }
    }
    // For item text col=0 (Edit or Create), Up/Down navigate wrapped lines.
    let is_item_text = matches!(&app.mode,
        Mode::Edit   { col, .. } if *col == 0) ||
        matches!(&app.mode, Mode::Create { .. });
    match code {
        KeyCode::Enter     => app.confirm(),
        KeyCode::Esc       => app.cancel(),
        KeyCode::Backspace => app.input_backspace(),
        KeyCode::Delete    => app.input_delete(),
        KeyCode::Left      => app.edit_cursor_left(),
        KeyCode::Right     => app.edit_cursor_right(),
        KeyCode::Home      => app.edit_cursor_home(),
        KeyCode::End       => app.edit_cursor_end(),
        KeyCode::Up   if is_item_text => app.edit_cursor_line_up(),
        KeyCode::Down if is_item_text => app.edit_cursor_line_down(),
        // Tab / Shift+Tab: accept edit and move to adjacent column (if any).
        KeyCode::Tab if modifiers.contains(KeyModifiers::SHIFT) => { app.confirm(); app.cursor_col_left(); }
        KeyCode::BackTab => { app.confirm(); app.cursor_col_left(); }
        KeyCode::Tab     => { app.confirm(); app.cursor_col_right(); }
        KeyCode::Char(ch) if !modifiers.contains(KeyModifiers::CONTROL)
                          && !modifiers.contains(KeyModifiers::ALT) => app.input_char(ch),
        _ => {}
    }
}

// ── Vi list-navigation helper ─────────────────────────────────────────────────

/// Handles vi navigation keys (j/k/G/gg/H/M/L) for list-style pickers.
/// Returns `true` if `code` was consumed so the caller can return early.
/// Always clears `vi_pending` so stale state doesn't leak across handlers.
fn handle_vi_list(
    app:        &mut App,
    code:       KeyCode,
    modifiers:  KeyModifiers,
    down:       &dyn Fn(&mut App),
    up:         &dyn Fn(&mut App),
    list_end:   &dyn Fn(&mut App),   // G  — absolute last item
    list_home:  &dyn Fn(&mut App),   // gg — absolute first item
    screen_top: &dyn Fn(&mut App),   // H  — top of visible window
    screen_mid: &dyn Fn(&mut App),   // M  — middle of visible window
    screen_bot: &dyn Fn(&mut App),   // L  — bottom of visible window
) -> bool {
    let pending = app.vi_pending.take();   // always clear stale state
    if let Some('g') = pending {
        if code == KeyCode::Char('g') { list_home(app); return true; }
        // Unknown two-key sequence — fall through with pending cleared.
    }
    if modifiers.contains(KeyModifiers::CONTROL) {
        match code {
            KeyCode::Char('f') => { for _ in 0..10 { down(app); } return true; }
            KeyCode::Char('b') => { for _ in 0..10 { up(app);   } return true; }
            _ => return false,
        }
    }
    match code {
        KeyCode::Char('j') => { down(app);       true }
        KeyCode::Char('k') => { up(app);         true }
        KeyCode::Char('G') => { list_end(app);   true }
        KeyCode::Char('g') => { app.vi_pending = Some('g'); true }
        KeyCode::Char('H') => { screen_top(app); true }
        KeyCode::Char('M') => { screen_mid(app); true }
        KeyCode::Char('L') => { screen_bot(app); true }
        _ => false
    }
}

// ── CatMgr handlers ───────────────────────────────────────────────────────────

fn handle_catmgr_confirm_delete(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Enter                          => app.cat_confirm_delete_confirm(),
        KeyCode::Esc                            => app.cat_confirm_delete_cancel(),
        KeyCode::Char(' ')                      => app.cat_confirm_delete_toggle(),
        KeyCode::Char('y') | KeyCode::Char('Y') => {
            if let CatMode::ConfirmDelete { yes, .. } = &mut app.cat_state.mode { *yes = true; }
            app.cat_confirm_delete_confirm();
        }
        KeyCode::Char('n') | KeyCode::Char('N') => app.cat_confirm_delete_cancel(),
        _ => {}
    }
}

fn handle_catmgr_normal(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if modifiers.contains(KeyModifiers::ALT) {
        // Nothing here takes Alt.  Move mode used to be Alt+F10 and is now
        // Menu > Category > Move only.  Alt still swallows the chord so it
        // cannot fall through to the bare-key verbs.
        return;
    }
    if modifiers.contains(KeyModifiers::CONTROL) {
        match code {
            // Promote / demote — also bound to << and >> further down.
            KeyCode::Char('h') | KeyCode::Left  => { app.cat_promote();   return; }
            KeyCode::Char('l') | KeyCode::Right => { app.cat_demote();    return; }
            // Reorder among siblings.
            KeyCode::Char('k') | KeyCode::Up    => { app.cat_move_up();   return; }
            KeyCode::Char('j') | KeyCode::Down  => { app.cat_move_down(); return; }
            _ => {}
        }
    }
    // Search mode: search keys handled here; any other key clears search and falls through.
    if app.cat_search.is_some() {
        match code {
            KeyCode::Esc       => { app.cat_search_clear(); return; }
            KeyCode::Enter     => { app.cat_search_clear(); return; }
            KeyCode::Backspace => { app.cat_search_backspace(); return; }
            KeyCode::F(7)      => { app.cat_search_prev(); return; }
            KeyCode::F(8)      => { app.cat_search_next(); return; }
            KeyCode::Char(ch) if !modifiers.contains(KeyModifiers::CONTROL)
                              && !modifiers.contains(KeyModifiers::ALT) => {
                app.cat_search_char(ch);
                return;
            }
            _ => { app.cat_search_clear(); }  // navigation key: cancel search, then handle
        }
    }
    // vi >> / << — demote / promote, as in VimOutliner.  Must come before
    // handle_vi_list, which clears vi_pending to resolve its own gg.
    if !modifiers.contains(KeyModifiers::CONTROL) && !modifiers.contains(KeyModifiers::ALT) {
        match (app.vi_pending, code) {
            (Some('>'), KeyCode::Char('>')) => { app.vi_pending = None; app.cat_demote();  return; }
            (Some('<'), KeyCode::Char('<')) => { app.vi_pending = None; app.cat_promote(); return; }
            (_, KeyCode::Char('>')) => { app.vi_pending = Some('>'); return; }
            (_, KeyCode::Char('<')) => { app.vi_pending = Some('<'); return; }
            _ => {}
        }
    }
    if handle_vi_list(app, code, modifiers,
        &|a| a.cat_cursor_down(),   &|a| a.cat_cursor_up(),
        &|a| a.cat_cursor_end(),    &|a| a.cat_cursor_home(),
        &|a| a.cat_cursor_home(),   &|a| a.cat_cursor_middle(), &|a| a.cat_cursor_end()) { return; }
    match code {
        KeyCode::Up       => app.cat_cursor_up(),
        KeyCode::Down     => app.cat_cursor_down(),
        KeyCode::PageUp   => app.cat_cursor_pgup(app.cat_state.body_height.get().max(1)),
        KeyCode::PageDown => app.cat_cursor_pgdn(app.cat_state.body_height.get().max(1)),
        KeyCode::Home     => app.cat_cursor_home(),
        KeyCode::End      => app.cat_cursor_end(),
        KeyCode::Insert   => app.cat_begin_create(CatInsert::Below),
        KeyCode::F(2) | KeyCode::Enter => app.cat_begin_edit(),
        KeyCode::F(5)   => app.open_note(),
        KeyCode::F(6)   => app.cat_open_props(),
        KeyCode::Esc | KeyCode::F(9) => app.toggle_catmgr(),
        KeyCode::F(10)  => app.open_menu(),
        KeyCode::Delete => app.cat_open_confirm_delete(),
        KeyCode::Char(ch) if !modifiers.contains(KeyModifiers::CONTROL)
                          && !modifiers.contains(KeyModifiers::ALT) => {
            match shift_char(ch, modifiers) {
                'i' => app.cat_begin_edit(),
                'o' => app.cat_begin_create(CatInsert::Below),
                'O' => app.cat_begin_create(CatInsert::Above),
                '/' => app.cat_search_open(),
                'x' => app.cat_open_confirm_delete(),
                'u' => app.undo(),
                _   => {}
            }
        }
        _ => {}
    }
}

fn handle_catmgr_props(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // Extract active text-field buf/cursor (None for boolean / Note fields).
    let text_state = match &app.cat_state.mode {
        CatMode::Props { active_field, name_buf, name_cur, short_name_buf, short_name_cur,
                         also_match_buf, also_match_cur, note_file_buf, note_file_cur, .. } =>
            match active_field {
                CatPropsField::Name      => Some((name_buf.clone(),       *name_cur)),
                CatPropsField::ShortName => Some((short_name_buf.clone(), *short_name_cur)),
                CatPropsField::AlsoMatch => Some((also_match_buf.clone(), *also_match_cur)),
                CatPropsField::NoteFile  => Some((note_file_buf.clone(),  *note_file_cur)),
                _ => None,
            },
        _ => return,
    };
    if let Some((mut buf, mut cursor)) = text_state {
        let mut kill = app.kill_buffer.clone();
        match line_edit(code, modifiers, &mut buf, &mut cursor, &mut kill) {
            LineEditResult::Confirm => { app.cat_props_confirm(); return; }
            LineEditResult::Cancel  => { app.cat_props_cancel();  return; }
            LineEditResult::Handled => {
                if let CatMode::Props { active_field, name_buf, name_cur, short_name_buf, short_name_cur,
                                        also_match_buf, also_match_cur, note_file_buf, note_file_cur, .. }
                    = &mut app.cat_state.mode
                {
                    match active_field {
                        CatPropsField::Name      => { *name_buf = buf;       *name_cur = cursor; }
                        CatPropsField::ShortName => { *short_name_buf = buf; *short_name_cur = cursor; }
                        CatPropsField::AlsoMatch => { *also_match_buf = buf; *also_match_cur = cursor; }
                        CatPropsField::NoteFile  => { *note_file_buf = buf;  *note_file_cur = cursor; }
                        _ => {}
                    }
                }
                app.kill_buffer = kill;
                return;
            }
            LineEditResult::Unhandled => {}
        }
    }
    // Navigation and non-text field keys (also handles Tab/Up/Down for text fields via Unhandled fall-through).
    match code {
        KeyCode::Enter     => app.cat_props_confirm(),
        KeyCode::Esc       => app.cat_props_cancel(),
        KeyCode::F(2) | KeyCode::F(3) => app.cat_props_open_editor(),
        KeyCode::Tab if modifiers.contains(KeyModifiers::SHIFT) => app.cat_props_field_prev(),
        // j / k navigate only when no text field is live: a text field runs
        // line_edit above and returns Handled, so the letter never arrives.
        KeyCode::Tab     | KeyCode::Down | KeyCode::Char('j') => app.cat_props_field_next(),
        KeyCode::BackTab | KeyCode::Up   | KeyCode::Char('k') => app.cat_props_field_prev(),
        KeyCode::Left      => app.cat_props_cursor_left(),
        KeyCode::Right     => app.cat_props_cursor_right(),
        _ => {}
    }
}

fn handle_menu(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Left       => app.menu_left(),
        KeyCode::Right      => app.menu_right(),
        KeyCode::Enter      => app.menu_enter(),
        KeyCode::Esc        => app.menu_esc(),
        KeyCode::Char(ch)   => app.menu_char(ch),
        _ => {}
    }
}

fn handle_catmgr_input(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    let (mut buf, mut cursor) = match &app.cat_state.mode {
        CatMode::Edit   { buffer, cursor }     => (buffer.clone(), *cursor),
        CatMode::Create { buffer, cursor, .. } => (buffer.clone(), *cursor),
        _ => return,
    };
    let mut kill = app.kill_buffer.clone();
    match line_edit(code, modifiers, &mut buf, &mut cursor, &mut kill) {
        LineEditResult::Confirm   => { app.cat_confirm(); return; }
        LineEditResult::Cancel    => { app.cat_cancel();  return; }
        LineEditResult::Unhandled => return,
        LineEditResult::Handled   => {}
    }
    match &mut app.cat_state.mode {
        CatMode::Edit   { buffer, cursor: c }     => { *buffer = buf; *c = cursor; }
        CatMode::Create { buffer, cursor: c, .. } => { *buffer = buf; *c = cursor; }
        _ => {}
    }
    app.kill_buffer = kill;
}

fn handle_catmgr_move(app: &mut App, key: BareKey) {
    let code = key.code();
    app.vi_pending = None;   // clear any stale pending
    match code {
        // Both axes of moving: among siblings, and in and out of a level.
        KeyCode::Char('k') | KeyCode::Up    => app.cat_move_up(),
        KeyCode::Char('j') | KeyCode::Down  => app.cat_move_down(),
        KeyCode::Char('h') | KeyCode::Left  => app.cat_promote(),
        KeyCode::Char('l') | KeyCode::Right => app.cat_demote(),
        KeyCode::Enter | KeyCode::Esc | KeyCode::F(10) => app.cat_move_confirm(),
        _ => {}
    }
}

// ── Column form handler ───────────────────────────────────────────────────────

fn handle_col_form(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    let width_active = matches!(&app.col_mode, ColMode::Form { active_field: ColFormField::Width, .. });
    // A letter is not text in a digits-only field, so j / k skip the width
    // editor and reach the field navigation at the end, as on every other field.
    let vi_nav = matches!(code, KeyCode::Char('j') | KeyCode::Char('k'))
        && !modifiers.contains(KeyModifiers::CONTROL)
        && !modifiers.contains(KeyModifiers::ALT);
    if width_active && !vi_nav {
        // Width field only accepts ASCII digits; other printable keys are no-ops.
        if matches!(code, KeyCode::Char(ch) if !ch.is_ascii_digit())
            && !modifiers.contains(KeyModifiers::CONTROL)
            && !modifiers.contains(KeyModifiers::ALT)
        {
            return;
        }
        let (mut buf, mut cursor) = match &app.col_mode {
            ColMode::Form { width_buf, width_cur, .. } => (width_buf.clone(), *width_cur),
            _ => return,
        };
        let mut kill = app.kill_buffer.clone();
        match line_edit(code, modifiers, &mut buf, &mut cursor, &mut kill) {
            LineEditResult::Confirm   => { app.col_form_confirm(); return; }
            LineEditResult::Cancel    => { app.col_form_cancel();  return; }
            LineEditResult::Handled   => {
                if let ColMode::Form { width_buf, width_cur, .. } = &mut app.col_mode {
                    *width_buf = buf; *width_cur = cursor;
                }
                app.kill_buffer = kill;
                return;
            }
            LineEditResult::Unhandled => {}
        }
    }
    // Navigation and Head/Position field keys.
    match code {
        KeyCode::Enter => app.col_form_confirm(),
        KeyCode::Esc   => app.col_form_cancel(),
        KeyCode::Up   | KeyCode::Char('k') => app.col_form_field_prev(),
        KeyCode::Down | KeyCode::Char('j') => app.col_form_field_next(),
        KeyCode::F(3) if matches!(&app.col_mode,
            ColMode::Form { active_field: ColFormField::Head, .. } |
            ColMode::Form { active_field: ColFormField::Position, .. }) => app.col_open_choices(),
        // Space steps a fixed-option field to its next value, and opens the
        // picker where the options are the category tree.  Width takes digits
        // only and rejects Space before this match.
        KeyCode::Char(' ') => app.col_form_space(),
        _ => {}
    }
}

fn handle_col_choices(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // Delete confirmation takes priority.
    if matches!(&app.col_mode, ColMode::Choices { confirm_delete: true, .. }) {
        match code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => app.col_choices_delete_confirm(),
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc   => app.col_choices_delete_cancel(),
            _ => {}
        }
        return;
    }
    // Category properties modal opened from the picker with F6.
    if matches!(app.cat_state.mode, CatMode::Props { .. }) {
        handle_catmgr_props(app, code, modifiers);
        return;
    }
    // While a category create/rename buffer is active, typing goes there; once it
    // closes, follow the cursor to wherever the new category landed.
    if !matches!(app.cat_state.mode, CatMode::Normal) {
        handle_catmgr_input(app, code, modifiers);
        if matches!(app.cat_state.mode, CatMode::Normal) {
            let new_cur = app.cat_state.cursor;
            if let ColMode::Choices { picker_cursor, .. } = &mut app.col_mode {
                *picker_cursor = new_cur;
            }
        }
        return;
    }
    // The Position chooser is a fixed two-line list: movement and Enter/Esc only.
    let on_cats = matches!(&app.col_mode,
        ColMode::Choices { kind: ChoicesKind::Category, .. });
    // Search mode: search keys here; any other key clears search and falls through.
    if on_cats && app.cat_search.is_some() {
        match code {
            KeyCode::Esc | KeyCode::Enter => { app.cat_search_clear(); return; }
            KeyCode::Backspace => { app.cat_search_backspace(); return; }
            KeyCode::F(7)      => { app.cat_search_prev(); return; }
            KeyCode::F(8)      => { app.cat_search_next(); return; }
            KeyCode::Char(ch) if ch != ' ' => { app.cat_search_char(ch); return; }
            _ => { app.cat_search_clear(); }
        }
    }
    if handle_vi_list(app, code, modifiers,
        &|a| a.col_choices_down(),   &|a| a.col_choices_up(),
        &|a| a.col_choices_end(),    &|a| a.col_choices_home(),
        &|a| a.col_choices_screen_top(), &|a| a.col_choices_screen_mid(), &|a| a.col_choices_screen_bot()) { return; }
    match code {
        KeyCode::Up       => app.col_choices_up(),
        KeyCode::Down     => app.col_choices_down(),
        KeyCode::PageUp   => app.col_choices_pgup(PAGE_FULL),
        KeyCode::PageDown => app.col_choices_pgdn(PAGE_FULL),
        KeyCode::Home     => app.col_choices_home(),
        KeyCode::End      => app.col_choices_end(),
        KeyCode::Enter    => app.col_choices_confirm(),
        KeyCode::Esc      => app.col_choices_cancel(),
        _ if !on_cats     => {}
        KeyCode::Insert   => {
            // Sync cat_state.cursor so cat_confirm inserts at the picker position.
            if let ColMode::Choices { picker_cursor, .. } = &app.col_mode {
                app.cat_state.cursor = *picker_cursor;
            }
            app.cat_begin_create(CatInsert::Below);
        }
        KeyCode::Delete   => app.col_choices_begin_delete(),
        KeyCode::F(2)     => {
            if let ColMode::Choices { picker_cursor, .. } = &app.col_mode {
                app.cat_state.cursor = *picker_cursor;
            }
            app.cat_begin_edit();
        }
        KeyCode::F(6)     => {
            if let ColMode::Choices { picker_cursor, .. } = &app.col_mode {
                app.cat_state.cursor = *picker_cursor;
            }
            app.cat_open_props();
        }
        // Letters are reserved for movement, so search opens explicitly with /.
        KeyCode::Char('/') => app.cat_search_open(),
        KeyCode::Char(ch) if ch != ' ' => app.cat_search_char(ch),
        _ => {}
    }
}

// ── Column Properties handler ─────────────────────────────────────────────────

fn handle_col_props(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // Extract the active text-field buf/cursor, if the active field is Head or Width.
    let text_state = match &app.col_mode {
        ColMode::Props { active_field, head_buf, head_cur, width_buf, width_cur, .. } =>
            match active_field {
                PropsField::Head  => Some((false, head_buf.clone(),  *head_cur)),
                PropsField::Width => Some((true,  width_buf.clone(), *width_cur)),
                _ => None,
            },
        _ => return,
    };
    // A letter is not text in the digits-only Width field, so j / k leave the
    // editor alone and reach the field navigation at the end.  h / l stay out
    // of this: on Width they would move the text cursor, not a field.
    let text_state = match text_state {
        Some((true, _, _)) if matches!(code, KeyCode::Char('j') | KeyCode::Char('k'))
            && !modifiers.contains(KeyModifiers::CONTROL)
            && !modifiers.contains(KeyModifiers::ALT) => None,
        other => other,
    };
    if let Some((digits_only, mut buf, mut cursor)) = text_state {
        // Width field only accepts ASCII digits; non-digit printable keys are no-ops.
        if digits_only
            && matches!(code, KeyCode::Char(ch) if !ch.is_ascii_digit())
            && !modifiers.contains(KeyModifiers::CONTROL)
            && !modifiers.contains(KeyModifiers::ALT)
        {
            return;
        }
        let mut kill = app.kill_buffer.clone();
        match line_edit(code, modifiers, &mut buf, &mut cursor, &mut kill) {
            LineEditResult::Confirm => { app.col_props_confirm(); return; }
            LineEditResult::Cancel  => { app.col_props_cancel();  return; }
            LineEditResult::Handled => {
                if let ColMode::Props { active_field, head_buf, head_cur, width_buf, width_cur, .. } = &mut app.col_mode {
                    match active_field {
                        PropsField::Head  => { *head_buf  = buf; *head_cur  = cursor; }
                        PropsField::Width => { *width_buf = buf; *width_cur = cursor; }
                        _ => {}
                    }
                }
                app.kill_buffer = kill;
                return;
            }
            LineEditResult::Unhandled => {}
        }
    }
    // Navigation and non-text field keys (Left/Right/Space cycle format and
    // date values).
    match code {
        KeyCode::Enter => app.col_props_confirm(),
        KeyCode::Esc   => app.col_props_cancel(),
        KeyCode::Up    | KeyCode::Char('k') => app.col_props_field_prev(),
        KeyCode::Down  | KeyCode::Char('j') => app.col_props_field_next(),
        KeyCode::Left  | KeyCode::Char('h') => app.col_props_left(),
        // Space steps forward, the same as Right.  It can only land on a
        // fixed-option field: Head consumes it as text and Width, digits
        // only, rejects it before this match.
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(' ') => app.col_props_right(),
        _ => {}
    }
}

// ── Column move handler ───────────────────────────────────────────────────────

fn handle_col_move(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Left  | KeyCode::Char('h') => app.col_move_left(),
        KeyCode::Right | KeyCode::Char('l') => app.col_move_right(),
        KeyCode::Enter | KeyCode::Esc => { app.col_mode = ColMode::Normal; }
        _ => {}
    }
}

// ── Quick-add handler ─────────────────────────────────────────────────────────

fn handle_col_quick_add(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // Delete confirmation takes priority.
    if let ColMode::QuickAdd { confirm_delete, .. } = &app.col_mode {
        if *confirm_delete {
            match code {
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => app.col_quick_add_delete_confirm(),
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc   => app.col_quick_add_delete_cancel(),
                _ => {}
            }
            return;
        }
    }
    // Props modal active: route to its handler.
    if matches!(app.cat_state.mode, CatMode::Props { .. }) {
        handle_catmgr_props(app, code, KeyModifiers::NONE);
        return;
    }
    // While a create/edit buffer is active, route typing to the catmgr input handler.
    if !matches!(app.cat_state.mode, CatMode::Normal) {
        handle_catmgr_input(app, code, KeyModifiers::NONE);
        return;
    }
    // Search mode: search keys here; any other key clears search and falls through.
    if app.cat_search.is_some() {
        match code {
            KeyCode::Esc | KeyCode::Enter => { app.cat_search_clear(); return; }
            KeyCode::Backspace => { app.cat_search_backspace(); return; }
            KeyCode::F(7)      => { app.cat_search_prev(); return; }
            KeyCode::F(8)      => { app.cat_search_next(); return; }
            KeyCode::Char(ch) if ch != ' ' => { app.cat_search_char(ch); return; }
            _ => { app.cat_search_clear(); }
        }
    }
    if handle_vi_list(app, code, modifiers,
        &|a| a.col_quick_add_down(),   &|a| a.col_quick_add_up(),
        &|a| a.col_quick_add_end(),    &|a| a.col_quick_add_home(),
        &|a| a.col_quick_add_screen_top(), &|a| a.col_quick_add_screen_mid(), &|a| a.col_quick_add_screen_bot()) { return; }
    match code {
        KeyCode::Up       => app.col_quick_add_up(),
        KeyCode::Down     => app.col_quick_add_down(),
        KeyCode::PageUp   => app.col_quick_add_pgup(PAGE_FULL),
        KeyCode::PageDown => app.col_quick_add_pgdn(PAGE_FULL),
        KeyCode::Home     => app.col_quick_add_home(),
        KeyCode::End      => app.col_quick_add_end(),
        KeyCode::Enter    => app.col_quick_add_confirm(),
        KeyCode::Esc      => app.col_quick_add_cancel(),
        KeyCode::Insert   => {
            // Sync cat_state.cursor so cat_confirm inserts at picker position.
            if let ColMode::QuickAdd { picker_cursor, .. } = &app.col_mode {
                app.cat_state.cursor = *picker_cursor;
            }
            app.cat_begin_create(CatInsert::Below);
        }
        KeyCode::Delete   => app.col_quick_add_begin_delete(),
        KeyCode::F(2)     => {
            if let ColMode::QuickAdd { picker_cursor, .. } = &app.col_mode {
                app.cat_state.cursor = *picker_cursor;
            }
            app.cat_begin_edit();
        }
        KeyCode::F(6)     => {
            if let ColMode::QuickAdd { picker_cursor, .. } = &app.col_mode {
                app.cat_state.cursor = *picker_cursor;
            }
            app.cat_open_props();
        }
        // Letters are reserved for movement, so search opens explicitly with /.
        KeyCode::Char('/') => app.cat_search_open(),
        KeyCode::Char(ch) if ch != ' ' => app.cat_search_char(ch),
        _ => {}
    }
}


// ── Calendar handler ──────────────────────────────────────────────────────────

/// Calendar navigation keys, shared by the column date picker and the Date
/// Filter dialog's Start/End calendar. None for keys the calendar ignores.
fn cal_step_for(code: KeyCode, modifiers: KeyModifiers) -> Option<CalStep> {
    let ctrl = modifiers.contains(KeyModifiers::CONTROL);
    // Alt means nothing in the calendar.  Swallowing it here stops a stray
    // chord reaching the bare-key steps below.
    if modifiers.contains(KeyModifiers::ALT) { return None; }
    // The four units in ascending order across the four key pairs: a day, a
    // week, a month, a year.  Horizontal stays the smaller of each pair, so
    // "sideways is the shorter step" holds in the Ctrl tier as well as the
    // bare one.  The arrows are twins of the letters throughout.
    //
    // This is the whole table.  PgUp/PgDn and < / > used to spell month and
    // year a second time; one spelling each is enough, and dropping them took
    // the box's hint line with them.  Ctrl+PgUp/PgDn was never reachable: the
    // global block above this dispatch claims it for view cycling.
    //
    // Safe in the Date Filter dialogs because this overlay is tested before
    // the Start/End line editor, so a bare letter here is navigation, never
    // input.
    Some(match code {
        KeyCode::Left  | KeyCode::Char('h') if ctrl => CalStep::PrevMonth,
        KeyCode::Right | KeyCode::Char('l') if ctrl => CalStep::NextMonth,
        KeyCode::Left  | KeyCode::Char('h')         => CalStep::PrevDay,
        KeyCode::Right | KeyCode::Char('l')         => CalStep::NextDay,
        KeyCode::Up    | KeyCode::Char('k') if ctrl => CalStep::PrevYear,
        KeyCode::Down  | KeyCode::Char('j') if ctrl => CalStep::NextYear,
        KeyCode::Up    | KeyCode::Char('k')         => CalStep::PrevWeek,
        KeyCode::Down  | KeyCode::Char('j')         => CalStep::NextWeek,
        _ => return None,
    })
}

fn handle_col_calendar(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if let Some(step) = cal_step_for(code, modifiers) {
        app.col_calendar_step(step);
        return;
    }
    match code {
        KeyCode::Enter => app.col_calendar_confirm(),
        KeyCode::Esc   => app.col_calendar_cancel(),
        KeyCode::F(6)  => app.col_open_set_time(),
        _ => {}
    }
}

// ── SetTime handler ───────────────────────────────────────────────────────────

fn handle_col_set_time(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    match code {
        KeyCode::Enter     => app.col_set_time_confirm(),
        KeyCode::Esc       => app.col_set_time_cancel(),
        KeyCode::Left      => app.col_set_time_left(),
        KeyCode::Right     => app.col_set_time_right(),
        KeyCode::Backspace => app.col_set_time_backspace(),
        KeyCode::Char(ch) if !modifiers.contains(KeyModifiers::CONTROL)
                          && !modifiers.contains(KeyModifiers::ALT) => app.col_set_time_input_char(ch),
        _ => {}
    }
}

// ── Item Properties modal handler ────────────────────────────────────────────

fn handle_item_props(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // When in-place text editing is active, route to text-edit sub-handler.
    let editing = matches!(&app.mode, Mode::ItemProps { edit_buf: Some(_), .. });
    if editing {
        if modifiers.contains(KeyModifiers::CONTROL) {
            match code {
                KeyCode::Char('u') | KeyCode::Char('U') => { app.item_props_text_ctrl_u(); return; }
                KeyCode::Char('k') | KeyCode::Char('K') => { app.item_props_text_ctrl_k(); return; }
                KeyCode::Char('y') | KeyCode::Char('Y') => { app.item_props_text_ctrl_y(); return; }
                KeyCode::Char('a') | KeyCode::Char('A') => { app.item_props_text_ctrl_a(); return; }
                KeyCode::Char('e') | KeyCode::Char('E') => { app.item_props_text_ctrl_e(); return; }
                KeyCode::Left                           => { app.item_props_text_word_left();  return; }
                KeyCode::Right                          => { app.item_props_text_word_right(); return; }
                _ => {}
            }
        }
        match code {
            KeyCode::Enter                  => app.item_props_text_confirm(),
            KeyCode::Esc                    => app.item_props_cancel(),
            KeyCode::Left                   => app.item_props_text_cursor_left(),
            KeyCode::Right                  => app.item_props_text_cursor_right(),
            KeyCode::Home                   => app.item_props_text_ctrl_a(),
            KeyCode::End                    => app.item_props_text_ctrl_e(),
            KeyCode::Backspace              => app.item_props_text_backspace(),
            KeyCode::Delete                 => app.item_props_text_delete(),
            KeyCode::Char(ch) if !modifiers.contains(KeyModifiers::CONTROL)
                              && !modifiers.contains(KeyModifiers::ALT) => app.item_props_text_input_char(ch),
            _ => {}
        }
        return;
    }
    if handle_vi_list(app, code, modifiers,
        &|a| a.item_props_cursor_down(),   &|a| a.item_props_cursor_up(),
        &|a| a.item_props_cursor_end(),    &|a| a.item_props_cursor_home(),
        &|a| a.item_props_cursor_home(),   &|a| a.item_props_cursor_middle(), &|a| a.item_props_cursor_end()) { return; }
    match code {
        KeyCode::Esc                        => app.item_props_cancel(),
        KeyCode::Enter | KeyCode::F(2)      => app.item_props_edit(),
        KeyCode::F(3)                       => app.item_props_choices(),
        KeyCode::Up                         => app.item_props_cursor_up(),
        KeyCode::Down                       => app.item_props_cursor_down(),
        KeyCode::Home                       => app.item_props_cursor_home(),
        KeyCode::End                        => app.item_props_cursor_end(),
        KeyCode::PageUp                     => app.item_props_cursor_pgup(10),
        KeyCode::PageDown                   => app.item_props_cursor_pgdn(10),
        KeyCode::Delete                     => app.item_props_remove(),
        KeyCode::Char('i') => app.item_props_edit(),
        KeyCode::Char('x') => app.item_props_remove(),
        _ => {}
    }
}

// ── Remove-item confirmation handler ─────────────────────────────────────────

fn handle_item_confirm_delete(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Enter                  => app.item_confirm_delete_confirm(),
        KeyCode::Esc                    => app.item_confirm_delete_cancel(),
        KeyCode::Char(' ')              => app.item_confirm_delete_toggle(),
        KeyCode::Char('y') | KeyCode::Char('Y') => {
            if let Mode::ConfirmDeleteItem { yes } = &mut app.mode { *yes = true; }
            app.item_confirm_delete_confirm();
        }
        KeyCode::Char('n') | KeyCode::Char('N') => app.item_confirm_delete_cancel(),
        _ => {}
    }
}

fn handle_item_confirm_discard(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Enter                 => app.item_confirm_discard_confirm(),
        KeyCode::Esc                   => app.item_confirm_discard_cancel(),
        KeyCode::Char(' ')              => app.item_confirm_discard_toggle(),
        KeyCode::Char('y') | KeyCode::Char('Y') => {
            if let Mode::ConfirmDiscardItem { yes } = &mut app.mode { *yes = true; }
            app.item_confirm_discard_confirm();
        }
        KeyCode::Char('n') | KeyCode::Char('N') => app.item_confirm_discard_cancel(),
        _ => {}
    }
}

// ── Sub-category picker handler ───────────────────────────────────────────────

fn handle_col_sub_pick(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // If a cat inline edit/create is in progress, route text input there.
    if matches!(app.cat_state.mode, CatMode::Edit { .. } | CatMode::Create { .. }) {
        handle_catmgr_input(app, code, modifiers);
        return;
    }
    // If cat props dialog is open, route to its handler.
    if matches!(app.cat_state.mode, CatMode::Props { .. }) {
        handle_catmgr_props(app, code, modifiers);
        return;
    }
    // If delete confirmation is active, route to its handler.
    if matches!(app.cat_state.mode, CatMode::ConfirmDelete { .. }) {
        BareKey::dispatch(code, modifiers, app, handle_catmgr_confirm_delete);
        return;
    }
    // If protected-category warning is showing, any key closes it.
    if matches!(app.cat_state.mode, CatMode::ProtectedWarning { .. }) {
        app.cat_close_protected_warning();
        return;
    }
    // Search bar owns typing while it is active.
    if app.cat_search.is_some() {
        match code {
            KeyCode::Esc | KeyCode::Enter => { app.cat_search_clear(); return; }
            KeyCode::Backspace => { app.cat_search_backspace(); return; }
            KeyCode::F(7)      => { app.cat_search_prev(); return; }
            KeyCode::F(8)      => { app.cat_search_next(); return; }
            KeyCode::Char(ch) if ch != ' ' => { app.cat_search_char(ch); return; }
            _ => { app.cat_search_clear(); }  // navigation key: cancel search, then handle
        }
    }
    if handle_vi_list(app, code, modifiers,
        &|a| a.col_sub_pick_down(),   &|a| a.col_sub_pick_up(),
        &|a| a.col_sub_pick_end(),    &|a| a.col_sub_pick_home(),
        &|a| a.col_sub_pick_screen_top(), &|a| a.col_sub_pick_screen_mid(), &|a| a.col_sub_pick_screen_bot()) { return; }
    match code {
        KeyCode::Up              => app.col_sub_pick_up(),
        KeyCode::Down            => app.col_sub_pick_down(),
        KeyCode::PageUp          => app.col_sub_pick_pgup(16),
        KeyCode::PageDown        => app.col_sub_pick_pgdn(16),
        KeyCode::Home            => app.col_sub_pick_home(),
        KeyCode::End             => app.col_sub_pick_end(),
        KeyCode::Char(' ')       => app.col_sub_pick_toggle(),
        KeyCode::F(2)            => app.col_sub_pick_begin_edit(),
        KeyCode::F(6)            => app.col_sub_pick_open_props(),
        KeyCode::Insert          => app.col_sub_pick_begin_create(),
        KeyCode::Delete          => app.col_sub_pick_open_confirm_delete(),
        KeyCode::Enter | KeyCode::Esc | KeyCode::F(3) => app.col_sub_pick_close(),
        KeyCode::F(7)            => app.cat_search_prev(),
        KeyCode::F(8)            => app.cat_search_next(),
        KeyCode::Backspace       => app.cat_search_backspace(),
        // Letters are reserved for movement, so search opens explicitly with /,
        // as in the Category Manager.
        KeyCode::Char('/') => app.cat_search_open(),
        KeyCode::Char(ch) if ch != ' ' => app.cat_search_char(ch),
        _ => {}
    }
}

// ── Remove-column confirmation handler ───────────────────────────────────────

fn handle_col_confirm_remove(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Enter                 => app.col_confirm_remove_confirm(),
        KeyCode::Esc                   => app.col_confirm_remove_cancel(),
        KeyCode::Left | KeyCode::Right
            | KeyCode::Char('h') | KeyCode::Char('l') => app.col_confirm_remove_toggle(),
        KeyCode::Char('y') | KeyCode::Char('Y') => {
            if let crate::app::ColMode::ConfirmRemove { yes } = &mut app.col_mode { *yes = true; }
            app.col_confirm_remove_confirm();
        }
        KeyCode::Char('n') | KeyCode::Char('N') => app.col_confirm_remove_cancel(),
        _ => {}
    }
}

// ── Section remove confirmation handler ────────────────────────────────────────

fn handle_sec_confirm_remove(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Left | KeyCode::Right
            | KeyCode::Char('h') | KeyCode::Char('l') => app.sec_confirm_remove_toggle(),
        KeyCode::Enter                 => app.sec_confirm_remove_confirm(),
        KeyCode::Esc                   => app.sec_confirm_remove_cancel(),
        _ => {}
    }
}

// ── Section Add form handler ───────────────────────────────────────────────────

fn handle_sec_form(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Enter => app.sec_form_confirm(),
        KeyCode::Esc   => app.sec_form_cancel(),
        KeyCode::Up    | KeyCode::Char('k') => app.sec_form_field_prev(),
        KeyCode::Down  | KeyCode::Char('j') => app.sec_form_field_next(),
        KeyCode::Left  | KeyCode::Char('h') => app.sec_form_left(),
        KeyCode::Right | KeyCode::Char('l') => app.sec_form_right(),
        KeyCode::F(3)  => app.sec_open_choices(),
        KeyCode::Char(' ') => app.sec_form_space(),
        _ => {}
    }
}

fn handle_sec_choices(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // Delete confirmation takes priority.
    let confirm_delete = matches!(&app.sec_mode, SectionMode::Choices { confirm_delete: true, .. });
    if confirm_delete {
        match code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => app.sec_choices_delete_confirm(),
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc   => app.sec_choices_delete_cancel(),
            _ => {}
        }
        return;
    }
    // While a cat create/edit is active, route to catmgr input.
    if !matches!(app.cat_state.mode, CatMode::Normal) {
        handle_catmgr_input(app, code, modifiers);
        // If done, sync picker_cursor to wherever cat_confirm placed the cursor.
        if matches!(app.cat_state.mode, CatMode::Normal) {
            let new_cur = app.cat_state.cursor;
            if let SectionMode::Choices { picker_cursor, .. } = &mut app.sec_mode {
                *picker_cursor = new_cur;
            }
        }
        return;
    }
    if handle_vi_list(app, code, modifiers,
        &|a| a.sec_choices_down(),   &|a| a.sec_choices_up(),
        &|a| a.sec_choices_end(),    &|a| a.sec_choices_home(),
        &|a| a.sec_choices_screen_top(), &|a| a.sec_choices_screen_mid(), &|a| a.sec_choices_screen_bot()) { return; }
    match code {
        KeyCode::Up       => app.sec_choices_up(),
        KeyCode::Down     => app.sec_choices_down(),
        KeyCode::PageUp   => app.sec_choices_pgup(12),
        KeyCode::PageDown => app.sec_choices_pgdn(12),
        KeyCode::Home     => app.sec_choices_home(),
        KeyCode::End      => app.sec_choices_end(),
        KeyCode::Enter    => app.sec_choices_confirm(),
        KeyCode::Esc      => app.sec_choices_cancel(),
        KeyCode::Insert   => {
            if let SectionMode::Choices { picker_cursor, .. } = &app.sec_mode {
                app.cat_state.cursor = *picker_cursor;
            }
            app.cat_begin_create(CatInsert::Below);
        }
        KeyCode::Delete => app.sec_choices_begin_delete(),
        KeyCode::F(2)   => {
            if let SectionMode::Choices { picker_cursor, .. } = &app.sec_mode {
                app.cat_state.cursor = *picker_cursor;
            }
            app.cat_begin_edit();
        }
        _ => {}
    }
}

// ── Assignment Profile handler ────────────────────────────────────────────────

fn handle_assign_profile(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // If cat inline edit/create is active, route input there.
    if matches!(app.cat_state.mode, CatMode::Edit { .. } | CatMode::Create { .. }) {
        handle_catmgr_input(app, code, modifiers);
        return;
    }
    // If delete confirmation is active, route to its handler.
    if matches!(app.cat_state.mode, CatMode::ConfirmDelete { .. }) {
        BareKey::dispatch(code, modifiers, app, handle_catmgr_confirm_delete);
        return;
    }
    // If protected-category warning is showing, any key closes it.
    if matches!(app.cat_state.mode, CatMode::ProtectedWarning { .. }) {
        app.cat_close_protected_warning();
        return;
    }
    // Search mode: search keys handled here; any other key clears search and falls through.
    if app.cat_search.is_some() {
        match code {
            KeyCode::Esc       => { app.cat_search_clear(); return; }
            KeyCode::Enter     => { app.cat_search_clear(); return; }
            KeyCode::Backspace => { app.cat_search_backspace(); return; }
            KeyCode::F(7)      => { app.cat_search_prev(); return; }
            KeyCode::F(8)      => { app.cat_search_next(); return; }
            KeyCode::Char(ch) if ch != ' ' => { app.cat_search_char(ch); return; }
            _ => { app.cat_search_clear(); }  // navigation key: cancel search, then handle
        }
    }
    if handle_vi_list(app, code, modifiers,
        &|a| a.assign_cursor_down(),   &|a| a.assign_cursor_up(),
        &|a| a.assign_cursor_end(),    &|a| a.assign_cursor_home(),
        &|a| a.assign_cursor_screen_top(), &|a| a.assign_cursor_screen_mid(), &|a| a.assign_cursor_screen_bot()) { return; }
    match code {
        KeyCode::Up       => app.assign_cursor_up(),
        KeyCode::Down     => app.assign_cursor_down(),
        KeyCode::PageUp   => app.assign_cursor_pgup(16),
        KeyCode::PageDown => app.assign_cursor_pgdn(16),
        KeyCode::Home     => app.assign_cursor_home(),
        KeyCode::End      => app.assign_cursor_end(),
        KeyCode::F(2)     => app.assign_begin_edit(),
        KeyCode::Insert   => app.assign_begin_create(),
        KeyCode::Delete   => app.assign_open_confirm_delete(),
        KeyCode::Char(' ')     => app.assign_toggle(),
        KeyCode::Enter | KeyCode::Esc | KeyCode::F(3) => app.assign_close(),
        KeyCode::F(7)     => app.cat_search_prev(),
        KeyCode::F(8)     => app.cat_search_next(),
        KeyCode::Backspace => app.cat_search_backspace(),
        KeyCode::Char(ch) if ch != ' ' => app.cat_search_char(ch),
        _ => {}
    }
}

// ── View Manager handlers ─────────────────────────────────────────────────────

fn handle_vmgr(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    match &app.vmgr_state.mode {
        ViewMgrMode::Rename { .. }        => handle_vmgr_rename(app, code, modifiers),
        ViewMgrMode::ConfirmDelete { .. } => BareKey::dispatch(code, modifiers, app, handle_vmgr_delete),
        ViewMgrMode::Props { .. }         => handle_vmgr_props(app, code, modifiers),
        ViewMgrMode::Normal               => handle_vmgr_normal(app, code, modifiers),
    }
}

fn handle_vmgr_normal(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if modifiers.contains(KeyModifiers::ALT) {
        // Alt reorders nothing here any more, but it still swallows the chord
        // so it cannot reach the bare-key verbs below.
        return;
    }
    if modifiers.contains(KeyModifiers::CONTROL) {
        match code {
            // Reorder the list, as Ctrl does in the Category Manager.
            KeyCode::Char('k') | KeyCode::Up   => { app.vmgr_move_up();   return; }
            KeyCode::Char('j') | KeyCode::Down => { app.vmgr_move_down(); return; }
            _ => {}
        }
    }
    if handle_vi_list(app, code, modifiers,
        &|a| a.vmgr_cursor_down(),   &|a| a.vmgr_cursor_up(),
        &|a| a.vmgr_cursor_end(),    &|a| a.vmgr_cursor_home(),
        &|a| a.vmgr_cursor_home(),   &|a| a.vmgr_cursor_middle(), &|a| a.vmgr_cursor_end()) { return; }
    match code {
        KeyCode::Up       => app.vmgr_cursor_up(),
        KeyCode::Down     => app.vmgr_cursor_down(),
        KeyCode::PageUp   => app.vmgr_cursor_pgup(10),
        KeyCode::PageDown => app.vmgr_cursor_pgdn(10),
        KeyCode::Home     => app.vmgr_cursor_home(),
        KeyCode::End      => app.vmgr_cursor_end(),
        KeyCode::Enter    => app.vmgr_select(),
        KeyCode::Insert   => app.view_add_open(),
        KeyCode::Delete   => app.vmgr_open_confirm_delete(),
        KeyCode::F(2)  => app.vmgr_begin_rename(),
        KeyCode::F(4)  => app.vmgr_open_confirm_delete(),
        KeyCode::F(6)  => app.vmgr_begin_props(),
        KeyCode::F(8) | KeyCode::Esc => app.close_view_mgr(),
        KeyCode::F(9)  => { app.close_view_mgr(); app.toggle_catmgr(); }
        KeyCode::F(10) => app.open_menu(),
        // Guarded: an unclaimed Ctrl chord reaches this match, and Ctrl+x
        // must not open the delete dialog.
        KeyCode::Char(ch) if !modifiers.contains(KeyModifiers::CONTROL) => match ch {
            'i' => app.vmgr_begin_rename(),
            'o' | 'O' => app.view_add_open(),
            'x' => app.vmgr_open_confirm_delete(),
            'u' => app.undo(),
            _   => {}
        },
        _ => {}
    }
}

fn handle_vmgr_rename(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    let (mut buf, mut cursor) = match &app.vmgr_state.mode {
        ViewMgrMode::Rename { buffer, cursor } => (buffer.clone(), *cursor),
        _ => return,
    };
    let mut kill = app.kill_buffer.clone();
    match line_edit(code, modifiers, &mut buf, &mut cursor, &mut kill) {
        LineEditResult::Confirm   => { app.vmgr_rename_confirm(); return; }
        LineEditResult::Cancel    => { app.vmgr_rename_cancel();  return; }
        LineEditResult::Unhandled => return,
        LineEditResult::Handled   => {}
    }
    if let ViewMgrMode::Rename { buffer, cursor: c } = &mut app.vmgr_state.mode {
        *buffer = buf; *c = cursor;
    }
    app.kill_buffer = kill;
}

fn handle_vmgr_delete(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => app.vmgr_delete_confirm(),
        KeyCode::Esc   | KeyCode::Char('n') | KeyCode::Char('N') => app.vmgr_delete_cancel(),
        _ => {}
    }
}

fn handle_vmgr_props(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // Name field text editing (when actively editing).
    let name_editing = matches!(&app.vmgr_state.mode, ViewMgrMode::Props { name_editing: true, .. });
    if name_editing {
        let (mut buf, mut cursor) = match &app.vmgr_state.mode {
            ViewMgrMode::Props { name_buf, name_cur, .. } => (name_buf.clone(), *name_cur),
            _ => unreachable!(),
        };
        let mut kill = app.kill_buffer.clone();
        match line_edit(code, modifiers, &mut buf, &mut cursor, &mut kill) {
            LineEditResult::Confirm => { app.vmgr_props_confirm(); return; }
            LineEditResult::Cancel  => { app.vmgr_props_cancel();  return; }
            LineEditResult::Handled => {
                if let ViewMgrMode::Props { name_buf, name_cur, .. } = &mut app.vmgr_state.mode {
                    *name_buf = buf; *name_cur = cursor;
                }
                app.kill_buffer = kill;
                return;
            }
            LineEditResult::Unhandled => {
                // Don't let Ctrl keys leak to the section-reorder block below.
                if modifiers.contains(KeyModifiers::CONTROL) { return; }
            }
        }
    }
    // Ctrl+k/j or Ctrl+Up/Down: reorder sections (only when not editing the name).
    if !name_editing && modifiers.contains(KeyModifiers::CONTROL) {
        match code {
            KeyCode::Char('k') | KeyCode::Up   => { app.vmgr_props_sec_move_up();   return; }
            KeyCode::Char('j') | KeyCode::Down => { app.vmgr_props_sec_move_down(); return; }
            _ => {}
        }
    }

    // View statistics popup: any key closes it.
    let has_stats_popup = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { view_stats_open: true, .. }
    );
    if has_stats_popup {
        app.vmgr_stats_close();
        return;
    }

    // Date filter sub-dialog (F3 on a Date category in the filter picker).
    let has_date_filter = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { filter_state: FilterState::DateFilter { .. }, .. }
    );
    if has_date_filter {
        handle_vmgr_date_filter(app, code, modifiers);
        return;
    }

    // Filter picker (F3 on Filter field).
    let has_filter_picker = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { filter_state: FilterState::Open { .. }, .. }
    );
    if has_filter_picker {
        handle_vmgr_filter_picker(app, code, modifiers);
        return;
    }

    // Section add picker (F3 on Sections field).
    let has_sec_add_picker = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { sec_add_picker: Some(_), .. }
    );
    if has_sec_add_picker {
        if handle_vi_list(app, code, modifiers,
            &|a| a.vmgr_sec_pick_down(),       &|a| a.vmgr_sec_pick_up(),
            &|a| a.vmgr_sec_pick_end(),        &|a| a.vmgr_sec_pick_home(),
            &|a| a.vmgr_sec_pick_screen_top(), &|a| a.vmgr_sec_pick_screen_mid(), &|a| a.vmgr_sec_pick_screen_bot()) { return; }
        match code {
            KeyCode::Enter    => app.vmgr_sec_pick_confirm(),
            KeyCode::Esc      => app.vmgr_sec_pick_cancel(),
            KeyCode::Up       => app.vmgr_sec_pick_up(),
            KeyCode::Down     => app.vmgr_sec_pick_down(),
            KeyCode::PageUp   => app.vmgr_sec_pick_pgup(PAGE_FULL),
            KeyCode::PageDown => app.vmgr_sec_pick_pgdn(PAGE_FULL),
            KeyCode::Home     => app.vmgr_sec_pick_home(),
            KeyCode::End      => app.vmgr_sec_pick_end(),
            KeyCode::Char(' ') => app.vmgr_sec_pick_toggle(),
            _ => {}
        }
        return;
    }

    // Section sort picker (choices popup for method or order).
    let has_sec_sort_picker = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { sec_sort_picker: Some(_), .. }
    );
    if has_sec_sort_picker { BareKey::dispatch(code, modifiers, app, handle_vmgr_sec_sort_picker); return; }

    // Item sort picker is the innermost layer of the sort dialog.
    let has_item_sort_picker = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { sort_state: SortState::Dialog { ref picker, .. }, .. }
        if picker.is_some()
    );
    let has_sort = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { sort_state: SortState::Dialog { .. }, .. }
    );
    if has_item_sort_picker { handle_vmgr_sort_picker(app, code, modifiers); return; }
    if has_sort             { BareKey::dispatch(code, modifiers, app, handle_vmgr_sort_dialog); return; }

    let is_name_inactive = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { active_field: ViewPropsField::Name, name_editing: false, .. }
    );
    let is_sections = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { active_field: ViewPropsField::Sections, .. }
    );
    let is_item_sorting = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { active_field: ViewPropsField::ItemSorting, .. }
    );
    let is_sec_sorting = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { active_field: ViewPropsField::SectionSorting, .. }
    );
    let is_sec_order = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { active_field: ViewPropsField::SectionSortOrder, .. }
    );
    let is_bool = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { active_field, .. }
        if active_field.is_bool()
    );
    let is_filter = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { active_field: ViewPropsField::Filter, .. }
    );
    let is_view_stats = matches!(
        app.vmgr_state.mode,
        ViewMgrMode::Props { active_field: ViewPropsField::ViewStatistics, .. }
    );
    match code {
        KeyCode::Enter                                               => app.vmgr_props_confirm(),
        KeyCode::Esc                                                 => app.vmgr_props_cancel(),
        KeyCode::F(2) if is_name_inactive                            => app.vmgr_props_name_begin_edit(),
        KeyCode::Char('i') if is_name_inactive                       => app.vmgr_props_name_begin_edit(),
        // h/j/k/l are twins of the four arrows.  A letter only reaches this
        // match when no text field is live -- the name field runs line_edit
        // above, and only after F2 or i -- so navigating never eats typing.
        KeyCode::Up   | KeyCode::Char('k') if is_sections             => app.vmgr_sec_up_nav(),
        KeyCode::Down | KeyCode::Char('j') if is_sections             => app.vmgr_sec_down_nav(),
        KeyCode::Up   | KeyCode::Char('k') if is_filter               => app.vmgr_filter_up_nav(),
        KeyCode::Down | KeyCode::Char('j') if is_filter               => app.vmgr_filter_down_nav(),
        KeyCode::Tab                                                 => app.vmgr_props_field_next(),
        KeyCode::Down | KeyCode::Char('j')                           => app.vmgr_props_field_next_left(),
        KeyCode::BackTab                                             => app.vmgr_props_field_prev(),
        KeyCode::Up   | KeyCode::Char('k')                           => app.vmgr_props_field_prev_left(),
        KeyCode::F(3) if is_sections                                 => app.vmgr_sec_pick_open(),
        KeyCode::F(3) | KeyCode::Char(' ') if is_item_sorting        => app.vmgr_open_item_sort(),
        KeyCode::F(3) if is_sec_sorting || is_sec_order              => app.vmgr_sec_sort_open_picker(),
        KeyCode::F(3) if is_filter                                   => app.vmgr_open_filter_picker(),
        KeyCode::F(3) | KeyCode::Char(' ') if is_view_stats          => app.vmgr_stats_open(),
        KeyCode::Char(' ') if is_sec_sorting                         => app.vmgr_sec_sort_cycle(),
        KeyCode::Char(' ') if is_sec_order                           => app.vmgr_sec_order_cycle(),
        KeyCode::Char(' ') if is_bool                                => app.vmgr_props_toggle(),
        KeyCode::Left  | KeyCode::Char('h')                          => app.vmgr_props_field_left(),
        KeyCode::Right | KeyCode::Char('l')                          => app.vmgr_props_field_right(),
        _ => {}
    }
}

fn handle_vmgr_filter_picker(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if handle_vi_list(app, code, modifiers,
        &|a| a.vmgr_filter_picker_down(),   &|a| a.vmgr_filter_picker_up(),
        &|a| a.vmgr_filter_picker_end(),    &|a| a.vmgr_filter_picker_home(),
        &|a| a.vmgr_filter_picker_screen_top(), &|a| a.vmgr_filter_picker_screen_mid(), &|a| a.vmgr_filter_picker_screen_bot()) { return; }
    match code {
        KeyCode::Up       => app.vmgr_filter_picker_up(),
        KeyCode::Down     => app.vmgr_filter_picker_down(),
        KeyCode::PageUp   => app.vmgr_filter_picker_pgup(20),
        KeyCode::PageDown => app.vmgr_filter_picker_pgdn(20),
        KeyCode::Home     => app.vmgr_filter_picker_home(),
        KeyCode::End      => app.vmgr_filter_picker_end(),
        KeyCode::Char(' ') => app.vmgr_filter_picker_toggle(),
        KeyCode::F(3)     => app.vmgr_filter_date_open(),
        KeyCode::Enter    => app.vmgr_filter_picker_confirm(),
        KeyCode::Esc      => app.vmgr_filter_picker_cancel(),
        _ => {}
    }
}

fn handle_vmgr_date_filter(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // Help popup is the outermost layer: any key dismisses it.
    if matches!(&app.vmgr_state.mode,
        ViewMgrMode::Props { filter_state: FilterState::DateFilter { help: true, .. }, .. })
    {
        app.vmgr_filter_date_help_close();
        return;
    }
    // Calendar over Start/End is the outermost layer.
    if matches!(&app.vmgr_state.mode,
        ViewMgrMode::Props { filter_state: FilterState::DateFilter { cal: Some(_), .. }, .. })
    {
        if let Some(step) = cal_step_for(code, modifiers) { app.vmgr_filter_date_cal_step(step); return; }
        match code {
            KeyCode::Enter => app.vmgr_filter_date_cal_confirm(),
            KeyCode::Esc   => app.vmgr_filter_date_cal_cancel(),
            _ => {}
        }
        return;
    }
    // Route text input to the active text field (Start or End).
    let active = match &app.vmgr_state.mode {
        ViewMgrMode::Props { filter_state: FilterState::DateFilter { active_field, .. }, .. } => *active_field,
        _ => return,
    };
    if matches!(active, DateFilterField::Start | DateFilterField::End) {
        let (mut buf, mut cursor) = match &app.vmgr_state.mode {
            ViewMgrMode::Props { filter_state: FilterState::DateFilter {
                start_buf, start_cur, end_buf, end_cur, active_field, ..
            }, .. } => if *active_field == DateFilterField::Start {
                (start_buf.clone(), *start_cur)
            } else {
                (end_buf.clone(), *end_cur)
            },
            _ => return,
        };
        let mut kill = app.kill_buffer.clone();
        match line_edit(code, modifiers, &mut buf, &mut cursor, &mut kill) {
            LineEditResult::Confirm => { app.vmgr_filter_date_confirm(); return; }
            LineEditResult::Cancel  => { app.vmgr_filter_date_cancel();  return; }
            LineEditResult::Handled => {
                if let ViewMgrMode::Props { filter_state: FilterState::DateFilter {
                    start_buf, start_cur, end_buf, end_cur, active_field, ..
                }, .. } = &mut app.vmgr_state.mode {
                    if *active_field == DateFilterField::Start {
                        *start_buf = buf; *start_cur = cursor;
                    } else {
                        *end_buf = buf; *end_cur = cursor;
                    }
                }
                app.kill_buffer = kill;
                return;
            }
            LineEditResult::Unhandled => {}
        }
    }
    match code {
        KeyCode::Enter              => app.vmgr_filter_date_confirm(),
        KeyCode::Esc                => app.vmgr_filter_date_cancel(),
        KeyCode::Tab | KeyCode::Down | KeyCode::Char('j')   => app.vmgr_filter_date_tab(),
        KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => app.vmgr_filter_date_tab_back(),
        KeyCode::Char(' ')          => app.vmgr_filter_date_toggle(),
        KeyCode::F(3)               => app.vmgr_filter_date_cal_open(),
        KeyCode::F(1)               => app.vmgr_filter_date_help_open(),
        _ => {}
    }
}

fn handle_vmgr_sec_sort_picker(app: &mut App, key: BareKey) {
    let code = key.code();
    app.vi_pending = None;
    match code {
        KeyCode::Char('j') => { app.vmgr_sec_sort_picker_down(); return; }
        KeyCode::Char('k') => { app.vmgr_sec_sort_picker_up();   return; }
        _ => {}
    }
    match code {
        KeyCode::Up    => app.vmgr_sec_sort_picker_up(),
        KeyCode::Down  => app.vmgr_sec_sort_picker_down(),
        KeyCode::Enter => app.vmgr_sec_sort_picker_confirm(),
        KeyCode::Esc   => app.vmgr_sec_sort_picker_cancel(),
        _ => {}
    }
}

fn handle_vmgr_sort_dialog(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Enter  => app.vmgr_sort_confirm(),
        KeyCode::Esc    => app.vmgr_sort_cancel(),
        KeyCode::Tab | KeyCode::Down | KeyCode::Char('j')   => app.vmgr_sort_tab(),
        KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => app.vmgr_sort_tab_back(),
        KeyCode::F(3) => app.vmgr_sort_open_picker(),
        KeyCode::Char(' ') => app.vmgr_sort_space(),
        _ => {}
    }
}

fn handle_vmgr_sort_picker(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if handle_vi_list(app, code, modifiers,
        &|a| a.vmgr_sort_picker_down(),   &|a| a.vmgr_sort_picker_up(),
        &|a| a.vmgr_sort_picker_end(),    &|a| a.vmgr_sort_picker_home(),
        &|a| a.vmgr_sort_picker_screen_top(), &|a| a.vmgr_sort_picker_screen_mid(), &|a| a.vmgr_sort_picker_screen_bot()) { return; }
    match code {
        KeyCode::Up       => app.vmgr_sort_picker_up(),
        KeyCode::Down     => app.vmgr_sort_picker_down(),
        KeyCode::PageUp   => app.vmgr_sort_picker_pgup(10),
        KeyCode::PageDown => app.vmgr_sort_picker_pgdn(10),
        KeyCode::Home     => app.vmgr_sort_picker_home(),
        KeyCode::End      => app.vmgr_sort_picker_end(),
        KeyCode::Enter    => app.vmgr_sort_picker_confirm(),
        KeyCode::Esc      => app.vmgr_sort_picker_cancel(),
        _ => {}
    }
}

// ── Section Properties handlers ───────────────────────────────────────────────

fn handle_sec_props(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // Date filter sub-dialog is outermost.
    let has_date_filter = matches!(
        app.sec_mode,
        SectionMode::Props { filter_state: FilterState::DateFilter { .. }, .. }
    );
    if has_date_filter { handle_sec_date_filter(app, code, modifiers); return; }

    // Filter picker.
    let has_filter = matches!(
        app.sec_mode,
        SectionMode::Props { filter_state: FilterState::Open { .. }, .. }
    );
    if has_filter { handle_sec_filter_picker(app, code, modifiers); return; }
    // Sort picker is the innermost layer of the sort dialog.
    let has_picker = matches!(
        app.sec_mode,
        SectionMode::Props { sort_state: SortState::Dialog { ref picker, .. }, .. }
        if picker.is_some()
    );
    let has_sort = matches!(
        app.sec_mode,
        SectionMode::Props { sort_state: SortState::Dialog { .. }, .. }
    );
    if has_picker { handle_sec_sort_picker(app, code, modifiers); return; }
    if has_sort   { BareKey::dispatch(code, modifiers, app, handle_sec_sort_dialog); return; }
    handle_sec_props_normal(app, code, modifiers);
}

fn handle_sec_props_normal(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    let is_head = matches!(
        app.sec_mode,
        SectionMode::Props { active_field: SecPropsField::Head, .. }
    );
    let is_sorting = matches!(
        app.sec_mode,
        SectionMode::Props { active_field: SecPropsField::ItemSorting, .. }
    );
    let is_filter = matches!(
        app.sec_mode,
        SectionMode::Props { active_field: SecPropsField::Filter, .. }
    );
    if is_head {
        let (mut buf, mut cursor) = match &app.sec_mode {
            SectionMode::Props { head_buf, head_cur, .. } => (head_buf.clone(), *head_cur),
            _ => unreachable!(),
        };
        let mut kill = app.kill_buffer.clone();
        match line_edit(code, modifiers, &mut buf, &mut cursor, &mut kill) {
            LineEditResult::Confirm => { app.sec_props_confirm(); return; }
            LineEditResult::Cancel  => { app.sec_props_cancel();  return; }
            LineEditResult::Handled => {
                if let SectionMode::Props { head_buf, head_cur, .. } = &mut app.sec_mode {
                    *head_buf = buf; *head_cur = cursor;
                }
                app.kill_buffer = kill;
                return;
            }
            LineEditResult::Unhandled => {}
        }
    }
    match code {
        KeyCode::Enter => app.sec_props_confirm(),
        KeyCode::Esc   => app.sec_props_cancel(),
        KeyCode::Up   if is_filter => app.sec_filter_list_up(),
        KeyCode::Down if is_filter => app.sec_filter_list_down(),
        KeyCode::Tab | KeyCode::Down   => app.sec_props_tab(),
        KeyCode::BackTab | KeyCode::Up => app.sec_props_tab(),
        KeyCode::F(3) | KeyCode::Char(' ') if is_sorting => app.sec_open_sort_dialog(),
        KeyCode::F(3) if is_filter => app.sec_open_filter_picker(),
        _ => {}
    }
}

fn handle_sec_filter_picker(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if handle_vi_list(app, code, modifiers,
        &|a| a.sec_filter_picker_down(),   &|a| a.sec_filter_picker_up(),
        &|a| a.sec_filter_picker_end(),    &|a| a.sec_filter_picker_home(),
        &|a| a.sec_filter_picker_screen_top(), &|a| a.sec_filter_picker_screen_mid(), &|a| a.sec_filter_picker_screen_bot()) { return; }
    match code {
        KeyCode::Up       => app.sec_filter_picker_up(),
        KeyCode::Down     => app.sec_filter_picker_down(),
        KeyCode::PageUp   => app.sec_filter_picker_pgup(20),
        KeyCode::PageDown => app.sec_filter_picker_pgdn(20),
        KeyCode::Home     => app.sec_filter_picker_home(),
        KeyCode::End      => app.sec_filter_picker_end(),
        KeyCode::Char(' ') => app.sec_filter_picker_toggle(),
        KeyCode::F(3)     => app.sec_filter_date_open(),
        KeyCode::Enter    => app.sec_filter_picker_confirm(),
        KeyCode::Esc      => app.sec_filter_picker_cancel(),
        _ => {}
    }
}

fn handle_sec_date_filter(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // Help popup is the outermost layer: any key dismisses it.
    if matches!(&app.sec_mode,
        SectionMode::Props { filter_state: FilterState::DateFilter { help: true, .. }, .. })
    {
        app.sec_filter_date_help_close();
        return;
    }
    // Calendar over Start/End is the outermost layer.
    if matches!(&app.sec_mode,
        SectionMode::Props { filter_state: FilterState::DateFilter { cal: Some(_), .. }, .. })
    {
        if let Some(step) = cal_step_for(code, modifiers) { app.sec_filter_date_cal_step(step); return; }
        match code {
            KeyCode::Enter => app.sec_filter_date_cal_confirm(),
            KeyCode::Esc   => app.sec_filter_date_cal_cancel(),
            _ => {}
        }
        return;
    }
    let active = match &app.sec_mode {
        SectionMode::Props { filter_state: FilterState::DateFilter { active_field, .. }, .. } => *active_field,
        _ => return,
    };
    if matches!(active, DateFilterField::Start | DateFilterField::End) {
        let (mut buf, mut cursor) = match &app.sec_mode {
            SectionMode::Props { filter_state: FilterState::DateFilter {
                start_buf, start_cur, end_buf, end_cur, active_field, ..
            }, .. } => if *active_field == DateFilterField::Start {
                (start_buf.clone(), *start_cur)
            } else {
                (end_buf.clone(), *end_cur)
            },
            _ => return,
        };
        let mut kill = app.kill_buffer.clone();
        match line_edit(code, modifiers, &mut buf, &mut cursor, &mut kill) {
            LineEditResult::Confirm => { app.sec_filter_date_confirm(); return; }
            LineEditResult::Cancel  => { app.sec_filter_date_cancel();  return; }
            LineEditResult::Handled => {
                if let SectionMode::Props { filter_state: FilterState::DateFilter {
                    start_buf, start_cur, end_buf, end_cur, active_field, ..
                }, .. } = &mut app.sec_mode {
                    if *active_field == DateFilterField::Start {
                        *start_buf = buf; *start_cur = cursor;
                    } else {
                        *end_buf = buf; *end_cur = cursor;
                    }
                }
                app.kill_buffer = kill;
                return;
            }
            LineEditResult::Unhandled => {}
        }
    }
    match code {
        KeyCode::Enter              => app.sec_filter_date_confirm(),
        KeyCode::Esc                => app.sec_filter_date_cancel(),
        KeyCode::Tab | KeyCode::Down | KeyCode::Char('j')   => app.sec_filter_date_tab(),
        KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => app.sec_filter_date_tab_back(),
        KeyCode::Char(' ')          => app.sec_filter_date_toggle(),
        KeyCode::F(3)               => app.sec_filter_date_cal_open(),
        KeyCode::F(1)               => app.sec_filter_date_help_open(),
        _ => {}
    }
}

fn handle_sec_sort_dialog(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Enter  => app.sec_sort_confirm(),
        KeyCode::Esc    => app.sec_sort_cancel(),
        KeyCode::Tab | KeyCode::Down | KeyCode::Char('j')   => app.sec_sort_tab(),
        KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => app.sec_sort_tab_back(),
        KeyCode::F(3) => app.sec_sort_open_picker(),
        KeyCode::Char(' ') => app.sec_sort_space(),
        _ => {}
    }
}

fn handle_sec_sort_picker(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if handle_vi_list(app, code, modifiers,
        &|a| a.sec_sort_picker_down(),   &|a| a.sec_sort_picker_up(),
        &|a| a.sec_sort_picker_end(),    &|a| a.sec_sort_picker_home(),
        &|a| a.sec_sort_picker_screen_top(), &|a| a.sec_sort_picker_screen_mid(), &|a| a.sec_sort_picker_screen_bot()) { return; }
    match code {
        KeyCode::Up       => app.sec_sort_picker_up(),
        KeyCode::Down     => app.sec_sort_picker_down(),
        KeyCode::PageUp   => app.sec_sort_picker_pgup(10),
        KeyCode::PageDown => app.sec_sort_picker_pgdn(10),
        KeyCode::Home     => app.sec_sort_picker_home(),
        KeyCode::End      => app.sec_sort_picker_end(),
        KeyCode::Enter    => app.sec_sort_picker_confirm(),
        KeyCode::Esc      => app.sec_sort_picker_cancel(),
        _ => {}
    }
}

// ── Utilities Customize handlers ──────────────────────────────────────────────

fn handle_customize(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    let sub = app.customize_state.as_ref().map(|s| {
        match &s.sub_mode {
            CustomizeSubMode::Normal    => 0u8,
            CustomizeSubMode::SchemePicker { .. } => 2,
            CustomizeSubMode::EditHex      { .. } => 3,
        }
    });
    match sub {
        Some(1) => BareKey::dispatch(code, modifiers, app, handle_customize_picker),
        Some(2) => BareKey::dispatch(code, modifiers, app, handle_customize_picker),
        Some(3) => handle_customize_hex(app, code, modifiers),
        _       => BareKey::dispatch(code, modifiers, app, handle_customize_normal),
    }
}

fn handle_customize_normal(app: &mut App, key: BareKey) {
    let code = key.code();
    use crate::app::{CUSTOMIZE_COLOR_COUNT, CUSTOMIZE_FIRST_COLOR};
    let cursor   = app.customize_state.as_ref().map(|s| s.cursor).unwrap_or(0);
    let on_color = cursor >= CUSTOMIZE_FIRST_COLOR
                && cursor <  CUSTOMIZE_FIRST_COLOR + CUSTOMIZE_COLOR_COUNT;

    // Vi navigation keys take priority over hex-edit character input. None of
    // hjkl is a hex digit, so no color value becomes unreachable.
    match code {
        KeyCode::Char('j') => { app.customize_col_down(); return; }
        KeyCode::Char('k') => { app.customize_col_up();   return; }
        KeyCode::Char('h') => {
            if cursor == 0 { app.customize_scheme_prev(); } else { app.customize_cursor_up(); }
            return;
        }
        KeyCode::Char('l') => {
            if cursor == 0 { app.customize_scheme_next(); } else { app.customize_cursor_down(); }
            return;
        }
        _ => {}
    }

    match code {
        KeyCode::Up   => app.customize_col_up(),
        KeyCode::Down => app.customize_col_down(),
        KeyCode::Left  if cursor == 0 => app.customize_scheme_prev(),
        KeyCode::Left                 => app.customize_cursor_up(),
        KeyCode::Right if cursor == 0 => app.customize_scheme_next(),
        KeyCode::Right                => app.customize_cursor_down(),
        KeyCode::Char(' ') if cursor == 0 => app.customize_scheme_next(),
        KeyCode::Char(' ') if on_color => {
            // Clear the color field to terminal default (None) for Custom scheme.
            // Auto-switches to Custom first if needed.
            app.customize_ensure_custom();
            let fi = crate::app::CURSOR_TO_FIELD[cursor - CUSTOMIZE_FIRST_COLOR];
            if let Some(ref mut st) = app.customize_state {
                crate::app::set_custom_field(&mut st.custom, fi, None);
            }
            app.customize_apply_live_theme_pub();
        }
        KeyCode::F(3) if cursor == 0 => app.customize_open_scheme_picker(),
        KeyCode::Enter => app.customize_confirm(),
        KeyCode::F(2) if on_color => app.customize_begin_edit_hex(),
        KeyCode::Char(ch) if on_color => {
            // Typing on a color field auto-starts hex editing (auto-switches to Custom)
            app.customize_begin_edit_hex();
            app.customize_hex_char(ch);
        }
        KeyCode::Esc => app.close_customize(),
        _ => {}
    }
}

fn handle_customize_picker(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Up   | KeyCode::Char('k') => app.customize_picker_up(),
        KeyCode::Down | KeyCode::Char('j') => app.customize_picker_down(),
        KeyCode::Enter => app.customize_picker_confirm(),
        KeyCode::Esc   => app.customize_picker_cancel(),
        _ => {}
    }
}

fn handle_customize_hex(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if modifiers.contains(KeyModifiers::CONTROL) {
        match code {
            KeyCode::Char('u') | KeyCode::Char('U') => { app.customize_hex_ctrl_u(); return; }
            KeyCode::Char('k') | KeyCode::Char('K') => { app.customize_hex_ctrl_k(); return; }
            KeyCode::Char('y') | KeyCode::Char('Y') => { app.customize_hex_ctrl_y(); return; }
            KeyCode::Char('a') | KeyCode::Char('A') => { app.customize_hex_ctrl_a(); return; }
            KeyCode::Char('e') | KeyCode::Char('E') => { app.customize_hex_ctrl_e(); return; }
            _ => {}
        }
    }
    match code {
        KeyCode::Enter     => app.customize_hex_confirm(),
        KeyCode::Esc       => app.customize_hex_cancel(),
        KeyCode::Left      => app.customize_hex_left(),
        KeyCode::Right     => app.customize_hex_right(),
        KeyCode::Home      => app.customize_hex_ctrl_a(),
        KeyCode::End       => app.customize_hex_ctrl_e(),
        KeyCode::Backspace => app.customize_hex_backspace(),
        KeyCode::Char(ch) if !modifiers.contains(KeyModifiers::CONTROL)
                          && !modifiers.contains(KeyModifiers::ALT) => app.customize_hex_char(ch),
        _ => {}
    }
}

fn handle_file_props(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    let has_pw_sub = matches!(&app.save_state, SaveState::FileProps { password_sub: Some(_), .. });

    if has_pw_sub {
        // Password sub-window is open — route all input to it
        match code {
            KeyCode::Esc   => app.file_props_cancel(),
            KeyCode::Enter => app.file_props_confirm(),
            KeyCode::Tab   => app.file_props_pw_tab(),
            KeyCode::BackTab => app.file_props_pw_tab(),
            KeyCode::Backspace => app.file_props_pw_backspace(),
            KeyCode::Char(c) if !modifiers.contains(KeyModifiers::CONTROL)
                             && !modifiers.contains(KeyModifiers::ALT) => app.file_props_pw_char(c),
            _ => {}
        }
        return;
    }

    let desc_active = matches!(&app.save_state,
        SaveState::FileProps { active_field: FilePropsField::Description, .. });
    let desc_editing = matches!(&app.save_state,
        SaveState::FileProps { active_field: FilePropsField::Description, desc_editing: true, .. });

    if desc_editing {
        let (mut buf, mut cursor) = match &app.save_state {
            SaveState::FileProps { desc_buf, desc_cursor, .. } => (desc_buf.clone(), *desc_cursor),
            _ => unreachable!(),
        };
        let mut kill = app.kill_buffer.clone();
        match line_edit(code, modifiers, &mut buf, &mut cursor, &mut kill) {
            LineEditResult::Confirm => { app.file_props_confirm(); return; }
            LineEditResult::Cancel  => { app.file_props_cancel();  return; }
            LineEditResult::Handled => {
                if let SaveState::FileProps { desc_buf, desc_cursor, .. } = &mut app.save_state {
                    *desc_buf = buf; *desc_cursor = cursor;
                }
                app.kill_buffer = kill;
                return;
            }
            LineEditResult::Unhandled => {}
        }
    }

    match code {
        KeyCode::Esc   => app.file_props_cancel(),
        KeyCode::Enter => app.file_props_confirm(),
        KeyCode::Tab | KeyCode::Up | KeyCode::Down
            | KeyCode::Char('j') | KeyCode::Char('k') => app.file_props_tab(),
        KeyCode::BackTab => app.file_props_tab(),
        KeyCode::F(2) if desc_active && !desc_editing => app.file_props_desc_begin_edit(),
        KeyCode::F(2) | KeyCode::F(3) => {
            if !desc_active { app.file_props_open_password(); }
        }
        KeyCode::Char('i') if desc_active && !desc_editing
                                                          => app.file_props_desc_begin_edit(),
        KeyCode::Char(' ') if !desc_active => app.file_props_open_password(),
        _ => {}
    }
}
