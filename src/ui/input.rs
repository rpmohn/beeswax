use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crate::app::{dates_is_door, dates_is_typed, DatesField, App, AppScreen, AskChoice, AssignMode, CalStep, ChoicesKind, CatInsert, CatMode, CatPropsField, ColMode, ColFormField, ColPos, CursorPos, CustomizeSubMode, PrintField, PrintMode, DateFilterField, FilePropsField, FilterState, MenuState, Mode, PropsField, SaveState, SecPropsField, SectionInsert, SectionMode, SortState, ViewMgrMode, ViewPropsField};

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

/// A live single-line text field: its buffer, its cursor, and the optional
/// horizontal scroll that has to be reset when the text changes.
struct TextField<'a> {
    buf:    &'a mut String,
    cursor: &'a mut usize,
    scroll: Option<&'a mut usize>,
}

impl<'a> TextField<'a> {
    fn new(buf: &'a mut String, cursor: &'a mut usize) -> Self {
        TextField { buf, cursor, scroll: None }
    }

    fn with_scroll(buf: &'a mut String, cursor: &'a mut usize, scroll: &'a mut usize) -> Self {
        TextField { buf, cursor, scroll: Some(scroll) }
    }
}

/// Picks out whichever field of a dialog is currently taking text, or `None`
/// when none is. Which field that is depends on the dialog, so each writes its
/// own; what happens to the field afterwards does not, which is the point.
type FieldResolver = for<'a> fn(&'a mut App) -> Option<TextField<'a>>;

/// Run `line_edit` over the field `resolve` picks out.
///
/// This is the half of text editing that is the same everywhere. It used to be
/// written out at each call site -- clone the buffer and cursor out of the
/// mode, clone the kill ring, call line_edit, then match the mode a second time
/// to write all three back -- which came to 253 lines across ten sites, and
/// three more handlers avoided the ritual by hand-writing the key table
/// instead and drifted away from it.
///
/// The kill ring is taken rather than borrowed because the field borrows `app`
/// and the ring is another of its fields; taking it is what lets both be held
/// at once, and it goes back unconditionally so a cancelled edit cannot lose
/// it.
fn edit_text_field(app: &mut App, code: KeyCode, modifiers: KeyModifiers,
                   resolve: FieldResolver) -> LineEditResult {
    let mut kill = std::mem::take(&mut app.kill_buffer);
    let result = match resolve(app) {
        Some(field) => {
            let r = line_edit(code, modifiers, field.buf, field.cursor, &mut kill);
            if r == LineEditResult::Handled {
                if let Some(scroll) = field.scroll { *scroll = 0; }
            }
            r
        }
        None => LineEditResult::Unhandled,
    };
    app.kill_buffer = kill;
    result
}

/// The Print box's File field, when that is the field it is on.
fn print_file_field(app: &mut App) -> Option<TextField<'_>> {
    match &mut app.print_mode {
        PrintMode::Final { field: PrintField::File, file_buf, file_cur,
                           file_editing: true, .. } =>
            Some(TextField::new(file_buf, file_cur)),
        _ => None,
    }
}

/// The Print box, and the message that reports what it did.
fn handle_print(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // The message is only a message: anything at all dismisses it.
    if matches!(app.print_mode, PrintMode::Done { .. }) {
        app.print_cancel();
        return;
    }
    // The File field takes text, so the shared editor sees the key first and
    // the verbs below are what it leaves: a space belongs in a filename, and
    // Left and Right move along it rather than changing a setting.
    if matches!(&app.print_mode, PrintMode::Final { field: PrintField::File, .. })
        && app.print_editing()
    {
        match edit_text_field(app, code, modifiers, print_file_field) {
            LineEditResult::Handled   => return,
            LineEditResult::Confirm   => { app.print_end_edit();    return; }
            LineEditResult::Cancel    => { app.print_cancel_edit(); return; }
            LineEditResult::Unhandled => {}
        }
    }
    BareKey::dispatch(code, modifiers, app, |app, key| match key.code() {
        KeyCode::Up | KeyCode::BackTab      => app.print_field_prev(),
        KeyCode::Home                       => app.print_field_home(),
        KeyCode::End                        => app.print_field_end(),
        KeyCode::Down | KeyCode::Tab        => app.print_field_next(),
        // SPACE steps a choice field, and + and - step the width; each key does
        // whatever the field it lands on has to offer, so the box needs no
        // separate instructions for its one number.
        KeyCode::Char(' ') | KeyCode::Right => app.print_step_field(true),
        // F2 (EDIT) or `i` opens the file name; j / k walk the settings, which
        // they could not do while the name took every letter as text.
        KeyCode::F(2) | KeyCode::Char('i') => app.print_begin_edit(),
        KeyCode::Delete => app.print_clear_field(),
        KeyCode::Char('j') => app.print_field_next(),
        KeyCode::Char('k') => app.print_field_prev(),
        KeyCode::Char('+') | KeyCode::Char('=') => app.print_step_field(true),
        KeyCode::Char('-') | KeyCode::Char('_') | KeyCode::Left => app.print_step_field(false),
        KeyCode::Char(c) if c.is_ascii_digit() => app.print_width_type(c),
        KeyCode::Backspace                  => app.print_width_backspace(),
        KeyCode::Enter                      => app.print_confirm(),
        KeyCode::Esc                        => app.print_cancel(),
        _ => {}
    });
}

fn item_search_field(app: &mut App) -> Option<TextField<'_>> {
    let (buf, cursor, _forward) = app.item_search.as_mut()?;
    Some(TextField::new(buf, cursor))
}

pub fn handle_event(app: &mut App, event: Event) {
    let Event::Key(KeyEvent { code, modifiers, kind, .. }) = event else { return };

    // A modifier pressed on its own arrives as a key under the enhanced
    // protocol. Nothing reads it now that the F-key bar is gone altogether,
    // but it still has to be dropped here: fall through and Ctrl held by
    // itself would be handled as though it were an ordinary key.
    if matches!(code, KeyCode::Modifier(_)) { return; }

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

    // The About box takes priority over every other dialog, being the only one
    // that can be opened over nothing and dismissed by anything.  Ctrl+Q and
    // Ctrl+S still outrank it, as they outrank everything.
    if app.about_open {
        app.about_close();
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

    // The printing dialogs take priority
    if !matches!(app.print_mode, PrintMode::Normal) {
        handle_print(app, code, modifiers);
        return;
    }

    // Menu takes priority over all other input
    if !matches!(app.menu, MenuState::Closed) {
        // Alt+letter re-aims at another root menu from inside an open one --
        // the same chord that opened this one, and the thing a menu bar is
        // expected to do.  It has to be caught here, above BareKey::dispatch,
        // because that swallows every chord: the bar was the one place in the
        // app where the Alt letters did nothing.
        //
        // `open_menu_at` replaces MenuState outright, so a nested panel left
        // open under the old menu goes with it rather than following the
        // cursor into the new one.  An unclaimed Alt chord is swallowed all
        // the same -- as it is in handle_catmgr_normal -- so that it cannot
        // reach handle_menu below and be read as a bare letter, where Alt+w
        // would choose Width.
        if modifiers.contains(KeyModifiers::ALT) {
            if let KeyCode::Char(ch) = code {
                app.open_menu_at(ch);
                return;
            }
        }
        BareKey::dispatch(code, modifiers, app, handle_menu);
        return;
    }

    // Alt+letter opens the bar from inside a dialog too.  The bar is drawn
    // along the top of all three screens and stays there with a box over them,
    // so a chord that worked on the bare screens and died in every dialog was
    // the bar saying it was not really there.
    //
    // Here, above each dialog's own handler, for the same reason the block
    // above sits where it does: every one of those handlers matches `Char(ch)`
    // with `&& !ALT` to keep the chord out of its text fields, so left to them
    // it is swallowed and nothing opens.  Below the four that return further up
    // -- About, ask-save, File Properties, printing -- which are questions
    // waiting on an answer rather than screens with a bar across them.
    //
    // `open_menu_at`'s answer is discarded and the key swallowed either way, as
    // in the open-menu block above: an Alt chord that names no menu must not
    // fall through to the dialog and be read there as a bare letter.  The
    // three screen handlers do use the answer -- that is how Alt+h still adds
    // a column rather than opening Help -- which is why this is gated on
    // `overlay_open` instead of catching every chord here.
    if app.overlay_open() && modifiers.contains(KeyModifiers::ALT) {
        if let KeyCode::Char(ch) = code {
            app.open_menu_at(ch);
            return;
        }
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
        match edit_text_field(app, code, modifiers, item_search_field) {
            LineEditResult::Confirm => app.search_confirm(),
            LineEditResult::Cancel  => app.search_cancel(),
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

    // Item move mode (Item > Reposition)
    if matches!(app.mode, Mode::ItemMove { .. }) {
        BareKey::dispatch(code, modifiers, app, handle_item_move);
        return;
    }

    // Tools Customize dialog takes priority
    if app.customize_state.is_some() {
        handle_customize(app, code, modifiers);
        return;
    }

    // View Properties dialog can appear over any screen
    if matches!(app.vmgr_state.mode, ViewMgrMode::Props { .. }) {
        handle_vmgr_props(app, code, modifiers);
        return;
    }

    // Ctrl+P — print.  The third of the File menu's keys, placed to reach the
    // same screens the File menu does: above the View Manager dispatch so that
    // it works from there too, and below every modal that returns earlier so
    // that each of those still refuses it by having gone first.
    //
    // The two modes dispatched further down rather than above here have to be
    // named, or the box would open on top of them: the View Manager's delete
    // confirmation and the Category Manager's move mode.  `is_editing()` covers
    // the rest, the View Manager's rename included.
    if modifiers.contains(KeyModifiers::CONTROL)
        && code == KeyCode::Char('p')
        && !app.is_editing()
        && !matches!(app.vmgr_state.mode, ViewMgrMode::ConfirmDelete { .. })
        && !matches!(app.cat_state.mode, CatMode::Move)
    {
        app.print_open_final();
        return;
    }

    // View Manager screen — handled here to avoid catch-all dirty marking for navigation
    if matches!(app.screen, AppScreen::ViewMgr) {
        handle_vmgr(app, code, modifiers);
        return;
    }

    // Undo / Redo — Ctrl+Z / Ctrl+Y / Ctrl+R; also bare u / r.
    // Ctrl+PgDn/PgUp — cycle through views.
    //
    // Last of the chain on purpose.  These five are screen-level commands,
    // not application-level ones like Ctrl+Q and Ctrl+S, so every dialog
    // above gets the chord first and swallows it by not matching it.  The
    // block used to sit higher up, which made the three branches below it
    // — Customize, View Properties, the View Manager — unable to refuse:
    // Ctrl+PgDn cycled the view behind an open modal, and Ctrl+Z restored a
    // snapshot under a dialog whose cursor then meant a different view.
    //
    // The is_editing() guards still earn their keep: Mode::Edit and
    // Mode::Create are dispatched below this, so without them Ctrl+Y would
    // redo instead of yanking inside the item editor.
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
            KeyCode::Char('f') | KeyCode::Char('F') => { app.cursor_pgdn(); return; }
            KeyCode::Char('b') | KeyCode::Char('B') => { app.cursor_pgup(); return; }
            // Move the column under the cursor.  Alt+direction adds one instead.
            KeyCode::Char('h') | KeyCode::Left  => { app.col_move_left();  return; }
            KeyCode::Char('l') | KeyCode::Right => { app.col_move_right(); return; }
            // Reorder the item under the cursor, the same job Ctrl does in the
            // Category Manager and the View Manager.  Item > Reposition is this
            // move again as a sticky mode.
            //
            // Ctrl+Up and Ctrl+Down were not free the way Ctrl+k and Ctrl+j
            // were: they fell through to the bare arms below, whose Up and Down
            // ignore modifiers, so holding Ctrl used to move the cursor a row.
            // They are swallowed off an item now, as Ctrl+h and Ctrl+l are off
            // a column.
            KeyCode::Char('k') | KeyCode::Up    => { app.item_nudge_up();   return; }
            KeyCode::Char('j') | KeyCode::Down  => { app.item_nudge_down(); return; }
            _ => {}
        }
    }
    if modifiers.contains(KeyModifiers::ALT) {
        // A letter that names a menu opens it.  None of the four quick-adds
        // below is a menu's initial, so the two never argue over a chord.
        if let KeyCode::Char(ch) = code {
            if app.open_menu_at(ch) {
                return;
            }
        }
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
        KeyCode::PageUp   => app.cursor_pgup(),
        KeyCode::PageDown => app.cursor_pgdn(),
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
        // Edit > Choices is this same verb; both go through one method.
        KeyCode::F(3)   => app.choices_open(),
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
            } else {
                app.delete_at_cursor();
            }
        }
        KeyCode::F(8)   => app.open_view_mgr(),
        KeyCode::F(9)   => app.toggle_catmgr(),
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
        'x' => app.delete_at_cursor(),
        // Shift+Delete's vi twin.  x removes the item from this section's
        // category; X discards it from every category, the larger version of
        // the same verb, as O is of o and N of n.  It asks first, and
        // item_discard pushes undo.
        //
        // x goes through the same dispatch Delete does.  It used to have a
        // shorter match of its own that never read col_cursor, so in a column
        // it reached the wrong object: on a column head it offered to remove
        // the section, and on a cell it did nothing.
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

/// Item text, and the only text editor in the app that is not single-line.
///
/// Deliberately not folded into `line_edit`. Item text wraps, so Home, End,
/// `Ctrl+A` and `Ctrl+E` are *visual-line* operations here -- `edit_cursor_end`
/// walks `wrap_lines_for_nav` to find the end of the displayed line and only
/// falls back to the end of the buffer when wrapping is off. `line_edit`'s
/// `Ctrl+E` is `*cursor = buf.chars().count()`. Sharing them would change what
/// those four keys do while editing an item, which is a regression, not a
/// cleanup. What it does share is the kill ring, through the same `kb_*`
/// primitives every other field uses.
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
/// What a scrolling list can do with a navigation key.
///
/// Named fields rather than nine positional closures, because the positional
/// form is what let the paging keys drift apart: `Ctrl+F` was implemented here
/// as ten calls to `down`, since a single-step closure was all this function
/// was ever handed, while `PgDn` stayed behind in each caller's own match and
/// stepped a measured window.  Ten rows, on every list, whatever its height.
///
/// Both keys now come through `pgdn`/`pgup`, so there is one answer per list to
/// what a page is, and no screen can answer it twice.
struct ListNav<'a> {
    down: &'a dyn Fn(&mut App),
    up:   &'a dyn Fn(&mut App),
    pgdn: &'a dyn Fn(&mut App),   // PgDn and Ctrl+F — one window
    pgup: &'a dyn Fn(&mut App),   // PgUp and Ctrl+B
    end:  &'a dyn Fn(&mut App),   // G  — absolute last item
    home: &'a dyn Fn(&mut App),   // gg — absolute first item
    top:  &'a dyn Fn(&mut App),   // H  — top of visible window
    mid:  &'a dyn Fn(&mut App),   // M  — middle of visible window
    bot:  &'a dyn Fn(&mut App),   // L  — bottom of visible window
}

fn handle_vi_list(app: &mut App, code: KeyCode, modifiers: KeyModifiers,
                  nav: &ListNav) -> bool {
    // Fold Shift into the letter, as the View screen and the Category Manager's
    // own match already do.  This was the one place matching an uppercase letter
    // with no lowercase twin, and it is the first handler every list key passes
    // through, so a terminal that reports the base key with a shift modifier --
    // CSI 103;2u for Shift+g -- turned G into the first half of `gg` and left
    // H, M and L unclaimed.  main.rs now asks for the shifted key as well, which
    // fixes it at the source; this makes the handler right on its own either way.
    let code = match code {
        KeyCode::Char(ch) => KeyCode::Char(shift_char(ch, modifiers)),
        other             => other,
    };
    let pending = app.vi_pending.take();   // always clear stale state
    if let Some('g') = pending {
        if code == KeyCode::Char('g') { (nav.home)(app); return true; }
        // Unknown two-key sequence — fall through with pending cleared.
    }
    if modifiers.contains(KeyModifiers::CONTROL) {
        match code {
            KeyCode::Char('f') | KeyCode::Char('F') => { (nav.pgdn)(app); return true; }
            KeyCode::Char('b') | KeyCode::Char('B') => { (nav.pgup)(app); return true; }
            _ => return false,
        }
    }
    match code {
        KeyCode::Char('j') => { (nav.down)(app); true }
        KeyCode::Char('k') => { (nav.up)(app);   true }
        KeyCode::PageDown  => { (nav.pgdn)(app); true }
        KeyCode::PageUp    => { (nav.pgup)(app); true }
        KeyCode::Char('G') => { (nav.end)(app);  true }
        KeyCode::Char('g') => { app.vi_pending = Some('g'); true }
        KeyCode::Char('H') => { (nav.top)(app);  true }
        KeyCode::Char('M') => { (nav.mid)(app);  true }
        KeyCode::Char('L') => { (nav.bot)(app);  true }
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
        // Alt names the menus and nothing else here.  Move mode used to be
        // Alt+F10 and is now Menu > Category > Move only.  An unclaimed chord
        // is still swallowed so it cannot fall through to the bare-key verbs.
        if let KeyCode::Char(ch) = code {
            app.open_menu_at(ch);
        }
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
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.cat_cursor_down(), up:   &|a| a.cat_cursor_up(),
        pgdn: &|a| a.cat_cursor_pgdn(), pgup: &|a| a.cat_cursor_pgup(),
        end:  &|a| a.cat_cursor_end(),  home: &|a| a.cat_cursor_home(),
        top:  &|a| a.cat_cursor_screen_top(),
        mid:  &|a| a.cat_cursor_screen_mid(),
        bot:  &|a| a.cat_cursor_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Up       => app.cat_cursor_up(),
        KeyCode::Down     => app.cat_cursor_down(),
        KeyCode::Home     => app.cat_cursor_home(),
        KeyCode::End      => app.cat_cursor_end(),
        KeyCode::Insert   => app.cat_begin_create(CatInsert::Below),
        // Enter moves here, as it does on the View screen: it is the
        // conventional twin of j/k, and that layer promises a non-vi way to do
        // everything.  It renamed until this commit, which cost the pair and
        // bought nothing -- F2 and i already rename.
        KeyCode::Enter if modifiers.contains(KeyModifiers::SHIFT) => app.cat_cursor_up(),
        KeyCode::Enter    => app.cat_cursor_down(),
        KeyCode::F(2)     => app.cat_begin_edit(),
        KeyCode::F(5)   => app.open_note(),
        KeyCode::F(6)   => app.cat_open_props(),
        KeyCode::Esc | KeyCode::F(9) => app.toggle_catmgr(),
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

/// None for the boolean fields, for Note, and now for Note file, none of which
/// take text.
///
/// Note file is the one that used to.  Agenda's own box has it as a typed
/// setting -- "1 to 8 character name of a separate text file to attach as the
/// source of this category's note", read when the note is displayed and
/// written when the note is edited -- so the field is right and the editor
/// will come back with the rest of the typed settings.  What was wrong was
/// having it here alone: an item's copy of the same setting has no editor at
/// all, so one half of a pair of identical rows took text and the other did
/// not.  Both are inert until they can be the same thing.
///
/// Inert, not gone.  The row still draws, the cursor still stops on it, and
/// `cat_props_confirm` still writes the buffer back to the category -- which
/// is now always the value it loaded, so a note file already set in a file
/// survives a trip through this dialog untouched.
fn cat_props_field(app: &mut App) -> Option<TextField<'_>> {
    let CatMode::Props { active_field, name_buf, name_cur, short_name_buf, short_name_cur,
                         also_match_buf, also_match_cur, editing: true, .. }
        = &mut app.cat_state.mode else { return None };
    Some(match active_field {
        CatPropsField::Name      => TextField::new(name_buf,       name_cur),
        CatPropsField::ShortName => TextField::new(short_name_buf, short_name_cur),
        CatPropsField::AlsoMatch => TextField::new(also_match_buf, also_match_cur),
        _ => return None,
    })
}

fn handle_catmgr_props(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    match edit_text_field(app, code, modifiers, cat_props_field) {
        // While the text is open ENTER completes the setting and Esc puts it
        // back, both leaving the box; a second press reaches the box itself.
        LineEditResult::Confirm   => { app.cat_props_end_edit();    return; }
        LineEditResult::Cancel    => { app.cat_props_cancel_edit(); return; }
        LineEditResult::Handled   => return,
        LineEditResult::Unhandled => {}
    }
    // Navigation and non-text field keys (also handles Tab/Up/Down for text fields via Unhandled fall-through).
    match code {
        KeyCode::Enter     => app.cat_props_confirm(),
        KeyCode::Esc       => app.cat_props_cancel(),
        // F2 means "open what the cursor is on": the note's external editor on
        // the Note row, and the text of a typed setting on the other three.
        KeyCode::F(2) | KeyCode::Char('i') if app.cat_props_typed_field() =>
            app.cat_props_begin_edit(),
        KeyCode::Delete if app.cat_props_typed_field() => app.cat_props_clear_field(),
        // F3 is gone from this box: it opened the very editor F2 opens, and
        // nothing here offers a list for Choices to show.
        KeyCode::F(2) => app.cat_props_open_editor(),
        KeyCode::F(8) => { app.cat_props_default_field(); }
        // Space has both of its box meanings here: it opens the secondary box
        // behind the Note's ellipsis, and cycles the Yes/No of a match setting.
        // An open text field swallows it above, in line_edit.
        KeyCode::Char(' ') if app.cat_props_note_field() => app.cat_props_open_editor(),
        KeyCode::Char(' ') => app.cat_props_toggle(),
        KeyCode::Tab if modifiers.contains(KeyModifiers::SHIFT) => app.cat_props_field_prev(),
        KeyCode::Home => app.cat_props_field_home(),
        KeyCode::End  => app.cat_props_field_end(),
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
        // Down and Up walk the open panel; Left and Right walk the bar, except
        // where Right has a nested panel to open.
        KeyCode::Down       => app.menu_down(),
        KeyCode::Up         => app.menu_up(),
        KeyCode::Left       => app.menu_left(),
        KeyCode::Right      => app.menu_right(),
        KeyCode::Enter      => app.menu_enter(),
        KeyCode::Esc        => app.menu_esc(),
        KeyCode::Char(ch)   => app.menu_char(ch),
        _ => {}
    }
}

fn catmgr_input_field(app: &mut App) -> Option<TextField<'_>> {
    match &mut app.cat_state.mode {
        CatMode::Edit   { buffer, cursor }     => Some(TextField::new(buffer, cursor)),
        CatMode::Create { buffer, cursor, .. } => Some(TextField::new(buffer, cursor)),
        _ => None,
    }
}

fn handle_catmgr_input(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    match edit_text_field(app, code, modifiers, catmgr_input_field) {
        LineEditResult::Confirm => app.cat_confirm(),
        LineEditResult::Cancel  => app.cat_cancel(),
        _ => {}
    }
}

/// Enter and Esc part company here, as they do in the item's Reposition: the
/// walk is one edit held open, so Enter keeps the category where it was left
/// and Esc puts it back where the walk started.
fn handle_catmgr_move(app: &mut App, key: BareKey) {
    let code = key.code();
    app.vi_pending = None;   // clear any stale pending
    match code {
        // Both axes of moving: among siblings, and in and out of a level.
        KeyCode::Char('k') | KeyCode::Up    => app.cat_move_up(),
        KeyCode::Char('j') | KeyCode::Down  => app.cat_move_down(),
        KeyCode::Char('h') | KeyCode::Left  => app.cat_promote(),
        KeyCode::Char('l') | KeyCode::Right => app.cat_demote(),
        KeyCode::Enter                     => app.cat_move_confirm(),
        KeyCode::Esc                       => app.cat_move_cancel(),
        _ => {}
    }
}

// ── Column form handler ───────────────────────────────────────────────────────

fn col_form_width_field(app: &mut App) -> Option<TextField<'_>> {
    match &mut app.col_mode {
        ColMode::Form { width_buf, width_cur, editing: true, .. } =>
            Some(TextField::new(width_buf, width_cur)),
        _ => None,
    }
}

fn handle_col_form(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // The width takes digits only once F2 or `i` has opened it, so the j / k
    // exception this handler used to need is gone: nothing is text until asked.
    let width_active = app.col_form_editing()
        && matches!(&app.col_mode, ColMode::Form { active_field: ColFormField::Width, .. });
    if width_active {
        // Width field only accepts ASCII digits; other printable keys are no-ops.
        if matches!(code, KeyCode::Char(ch) if !ch.is_ascii_digit())
            && !modifiers.contains(KeyModifiers::CONTROL)
            && !modifiers.contains(KeyModifiers::ALT)
        {
            return;
        }
        match edit_text_field(app, code, modifiers, col_form_width_field) {
            // The open text answers for ENTER and Esc; a second press reaches
            // the form.  See `handle_col_props`.
            LineEditResult::Confirm   => { app.col_form_end_edit();    return; }
            LineEditResult::Cancel    => { app.col_form_cancel_edit(); return; }
            LineEditResult::Handled   => return,
            LineEditResult::Unhandled => {}
        }
    }
    // Navigation and Head/Position field keys.
    match code {
        KeyCode::Enter => app.col_form_confirm(),
        KeyCode::Esc   => app.col_form_cancel(),
        // Tab walks the settings, as it does in every other box.
        KeyCode::Tab     | KeyCode::Down | KeyCode::Char('j') => app.col_form_field_next(),
        KeyCode::BackTab | KeyCode::Up   | KeyCode::Char('k') => app.col_form_field_prev(),
        KeyCode::Home => app.col_form_field_home(),
        KeyCode::End  => app.col_form_field_end(),
        // F2 (EDIT) or `i` opens the width; the other two settings are lists.
        KeyCode::F(2) | KeyCode::Char('i') => app.col_form_begin_edit(),
        KeyCode::Delete => app.col_form_clear_field(),
        KeyCode::F(3) if matches!(&app.col_mode,
            ColMode::Form { active_field: ColFormField::Head, .. } |
            ColMode::Form { active_field: ColFormField::InsertIn, .. } |
            ColMode::Form { active_field: ColFormField::Position, .. }) => app.col_open_choices(),
        // Space steps a fixed-option field to its next value, and opens the
        // picker where the options are the category tree.  Width takes digits
        // only and rejects Space before this match.
        KeyCode::F(8)      => { app.col_form_default_field(); }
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
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.col_choices_down(), up:   &|a| a.col_choices_up(),
        pgdn: &|a| a.col_choices_pgdn(), pgup: &|a| a.col_choices_pgup(),
        end:  &|a| a.col_choices_end(),  home: &|a| a.col_choices_home(),
        top:  &|a| a.col_choices_screen_top(),
        mid:  &|a| a.col_choices_screen_mid(),
        bot:  &|a| a.col_choices_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Up       => app.col_choices_up(),
        KeyCode::Down     => app.col_choices_down(),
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

/// None for every field but Head and Width, which are the two that take text.
fn col_props_field(app: &mut App) -> Option<TextField<'_>> {
    let ColMode::Props { active_field, head_buf, head_cur, width_buf, width_cur,
                         pattern_buf, pattern_cur, editing: true, .. }
        = &mut app.col_mode else { return None };
    Some(match active_field {
        PropsField::Head    => TextField::new(head_buf,    head_cur),
        PropsField::Width   => TextField::new(width_buf,   width_cur),
        PropsField::Pattern => TextField::new(pattern_buf, pattern_cur),
        _ => return None,
    })
}

/// The keys of a Head field's category list, which both Properties boxes share.
///
/// One reader rather than two copies: the list is the same list, drawn by the
/// same overlay, and only what ENTER writes differs between the boxes.
enum HeadPickKey { Step(isize), Confirm, Cancel, Ignore }

fn head_pick_key(code: KeyCode, modifiers: KeyModifiers) -> HeadPickKey {
    use HeadPickKey::*;
    let ctrl = modifiers.contains(KeyModifiers::CONTROL);
    match code {
        KeyCode::Up    | KeyCode::Char('k') => Step(-1),
        KeyCode::Down  | KeyCode::Char('j') => Step(1),
        KeyCode::PageUp                     => Step(-12),
        KeyCode::PageDown                   => Step(12),
        KeyCode::Char('b') if ctrl          => Step(-12),
        KeyCode::Char('f') if ctrl          => Step(12),
        // The list's ends.  Far enough in either direction is the end of any
        // list, which is what `HeadPick::step` clamps to.
        KeyCode::Home  | KeyCode::Char('g') => Step(isize::MIN / 2),
        KeyCode::End   | KeyCode::Char('G') => Step(isize::MAX / 2),
        KeyCode::Enter                      => Confirm,
        KeyCode::Esc                        => Cancel,
        _ => Ignore,
    }
}

fn handle_col_props(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    let active = match &app.col_mode {
        ColMode::Props { active_field, .. } => *active_field,
        _ => return,
    };
    // F3's category list, while it is up, takes the keys first.  It has to:
    // Head is a text field, and the editor below would read j, k and ENTER as
    // text rather than as a walk through the list.
    if app.col_props_head_pick_open_p() {
        match head_pick_key(code, modifiers) {
            HeadPickKey::Step(d) => app.col_props_head_pick_step(d),
            HeadPickKey::Confirm => app.col_props_head_pick_confirm(),
            HeadPickKey::Cancel  => app.col_props_head_pick_cancel(),
            HeadPickKey::Ignore  => {}
        }
        return;
    }
    // And so does a setting's Choices list, for the same reason: ENTER picks
    // the entry under the cursor rather than closing the box behind it.
    if app.col_props_choices_open_p() {
        match code {
            KeyCode::Up    | KeyCode::Char('k') => app.col_props_choices_move(false),
            KeyCode::Down  | KeyCode::Char('j') => app.col_props_choices_move(true),
            KeyCode::Enter | KeyCode::Char(' ') => app.col_props_choices_confirm(),
            KeyCode::Esc | KeyCode::F(3)        => app.col_props_choices_cancel(),
            _ => {}
        }
        return;
    }
    let bare = !modifiers.contains(KeyModifiers::CONTROL)
            && !modifiers.contains(KeyModifiers::ALT);
    // A letter is not text in the digits-only Width field, so j / k leave the
    // editor alone and reach the field navigation at the end.  h / l stay out
    // of this: on Width they would move the text cursor, not a field.
    // The typed settings take text only once F2 or `i` has opened them, so
    // there is no longer a field where j and k mean letters rather than a walk
    // -- the Width exception that used to be needed here went with it.
    let on_text = app.col_props_editing()
        && matches!(active, PropsField::Head | PropsField::Width | PropsField::Pattern);
    if on_text {
        // Width field only accepts ASCII digits; non-digit printable keys are no-ops.
        if active == PropsField::Width
            && bare && matches!(code, KeyCode::Char(ch) if !ch.is_ascii_digit())
        {
            return;
        }
        match edit_text_field(app, code, modifiers, col_props_field) {
            // ENTER and Esc belong to the text while the text is open: one
            // completes the setting, the other puts it back, and the box stays
            // either way.  It takes a second press to reach the box itself.
            LineEditResult::Confirm   => { app.col_props_end_edit();    return; }
            LineEditResult::Cancel    => { app.col_props_cancel_edit(); return; }
            LineEditResult::Handled   => return,
            LineEditResult::Unhandled => {}
        }
    }
    // Navigation and non-text field keys (Left/Right/Space cycle format and
    // date values).
    match code {
        KeyCode::Enter => app.col_props_confirm(),
        KeyCode::Esc   => app.col_props_cancel(),
        // F3 (CHOICES) on the head: pick which category heads this column.
        // F2 still edits its name -- Agenda gives a Head setting both verbs,
        // and they do different things.
        // On the head that means the category picker; on a setting with a
        // Choices list, that list.  Agenda offers one on every setting here.
        KeyCode::F(3) if active == PropsField::Head => app.col_props_head_pick_open(),
        KeyCode::F(3)  => app.col_props_choices_open(),
        // F2 (EDIT) or `i`: open the typed setting under the cursor.
        KeyCode::F(2) | KeyCode::Char('i') => app.col_props_begin_edit(),
        // DEL empties it without opening it, which is Agenda's own key for
        // clearing a setting.  Inside the open text it is the line editor's
        // forward-delete, handled above.
        KeyCode::Delete => app.col_props_clear_field(),
        KeyCode::BackTab | KeyCode::Up   | KeyCode::Char('k') => app.col_props_field_prev(),
        KeyCode::Home => app.col_props_field_home(),
        KeyCode::End  => app.col_props_field_end(),
        KeyCode::Tab     | KeyCode::Down | KeyCode::Char('j') => app.col_props_field_next(),
        KeyCode::Left  | KeyCode::Char('h') => app.col_props_left(),
        KeyCode::Right | KeyCode::Char('l') => app.col_props_right(),
        // Space opens the picker on the head and steps any other setting to its
        // next value.  It used to be a third name for Right, back when Head and
        // Width took letters as the cursor arrived and so swallowed it first.
        KeyCode::Char(' ') => app.col_props_space(),
        // F8 (DEFAULT): the highlighted setting back to its default.  A no-op
        // on the column head, where the bar does not name it either.
        KeyCode::F(8)  => { app.col_props_default_field(); }
        _ => {}
    }
}

// ── Column move handler ───────────────────────────────────────────────────────

/// Item move mode: the item travels, nothing else does.
///
/// No left and right -- an item has no level to change, which is the one way
/// this differs from the Category Manager's move mode.
///
/// Enter and Esc part company here, where in the column's move mode they do
/// not.  The walk is one edit held open, so there is a difference to express:
/// Enter keeps the item where it was left, Esc walks it home.
fn handle_item_move(app: &mut App, key: BareKey) {
    match key.code() {
        KeyCode::Up   | KeyCode::Char('k') => app.item_move_up(),
        KeyCode::Down | KeyCode::Char('j') => app.item_move_down(),
        KeyCode::Enter                     => app.item_move_confirm(),
        KeyCode::Esc                       => app.item_move_cancel(),
        _ => {}
    }
}

/// Enter and Esc part company here, as they do in the item and category
/// Repositions: the walk is one edit held open, so Enter keeps the column where
/// it was left and Esc puts it back where the walk started.
fn handle_col_move(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Left  | KeyCode::Char('h') => app.col_move_left(),
        KeyCode::Right | KeyCode::Char('l') => app.col_move_right(),
        KeyCode::Enter                      => app.col_move_confirm(),
        KeyCode::Esc                        => app.col_move_cancel(),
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
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.col_quick_add_down(), up:   &|a| a.col_quick_add_up(),
        pgdn: &|a| a.col_quick_add_pgdn(), pgup: &|a| a.col_quick_add_pgup(),
        end:  &|a| a.col_quick_add_end(),  home: &|a| a.col_quick_add_home(),
        top:  &|a| a.col_quick_add_screen_top(),
        mid:  &|a| a.col_quick_add_screen_mid(),
        bot:  &|a| a.col_quick_add_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Up       => app.col_quick_add_up(),
        KeyCode::Down     => app.col_quick_add_down(),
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
    // Neither Ctrl nor Alt means anything in the calendar.  Returning here
    // stops a stray chord reaching the steps below, and is why none of the
    // arms tests for either.
    //
    // Ctrl held the month and the year until this commit, on four chords that
    // are also four control characters: Ctrl+h is Backspace, Ctrl+j is LF --
    // which is Enter, on a terminal configured to send it -- Ctrl+k is the
    // app's own clear-to-end-of-line, and Ctrl+l is the redraw byte.  Two of
    // those were live faults rather than untidiness: Backspace stepped the
    // month back, and Enter stepped the year forward instead of accepting the
    // date.  Ctrl carried five other jobs besides, one of them Ctrl+h/l and
    // Ctrl+k/j for structural moves, so the calendar was a sixth meaning for
    // the same four chords.
    if modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) { return None; }

    // Shift folded into the character before the match rather than tested
    // beside it.  Under REPORT_ALL_KEYS_AS_ESCAPE_CODES a terminal sends the
    // base key with a shift flag, so Shift+h arrives as `h` and the bare
    // previous-day arm would claim it; folding first puts plain `H`, `h`+SHIFT
    // and `H`+SHIFT on one arm.  It also keeps `t` bare without a guard, `T`
    // folding away from it rather than onto it.
    let code = match code {
        KeyCode::Char(ch) => KeyCode::Char(shift_char(ch, modifiers)),
        other             => other,
    };
    let shift = modifiers.contains(KeyModifiers::SHIFT);

    // Two axes, each with a bare step and a larger one under Shift -- which is
    // what README.md says Shift is for: "the reverse or the larger version of
    // the unshifted key".
    //
    // Vertical runs down the calendar as drawn, one row of the grid and then
    // one page of it; horizontal runs along it, one day and then the same date
    // a year away.  So the four units do not climb in order across the four
    // pairs, and are not meant to.  This is Agenda's pairing, from the
    // SCROLLING KEYS table of its pop-up calendar, where PGUP/PGDN are the
    // month and CTRL-left/right are the year.  beeswax had the two the other
    // way round -- month on the horizontal chord -- which inverted the one
    // calendar chord the help file actually names.
    //
    // PgUp and PgDn come back beside the letters, being Agenda's own spelling
    // of the month.  They were dropped once as "second spellings" of keys the
    // Ctrl tier already had; by the manual they were the first spelling.
    // Ctrl+PgUp/PgDn is still not here: it cycles views, and every calendar is
    // dispatched ahead of that block, so an open calendar swallows it rather
    // than cycling the view behind it.
    //
    // Home, End and `t` stay bare.  The first two are Agenda's, the first and
    // last day of the month on show; `t` is not -- Agenda has no key for the
    // current day inside the box, and the nearest thing, ALT-C, opens a fresh
    // calendar on today from anywhere, which is beeswax's Category menu.
    // Shift+Home and Shift+End were tabled for the first and last day of the
    // year and abandoned: Agenda has no year jump, and a chord must not move
    // the date by a route nothing names.  Both are no-ops, as is Shift+PgUp,
    // which most terminals claim for their own scrollback in any case.
    //
    // Safe in the Date Filter dialogs because this overlay is tested before
    // the Start/End line editor, so a bare letter here is navigation, never
    // input.
    Some(match code {
        // Horizontal: a day, and a year under Shift.
        KeyCode::Char('h')          => CalStep::PrevDay,
        KeyCode::Char('l')          => CalStep::NextDay,
        KeyCode::Char('H')          => CalStep::PrevYear,
        KeyCode::Char('L')          => CalStep::NextYear,
        KeyCode::Left  if shift     => CalStep::PrevYear,
        KeyCode::Right if shift     => CalStep::NextYear,
        KeyCode::Left               => CalStep::PrevDay,
        KeyCode::Right              => CalStep::NextDay,
        // Vertical: a row of the grid, and a page of it under Shift.
        KeyCode::Char('k')          => CalStep::PrevWeek,
        KeyCode::Char('j')          => CalStep::NextWeek,
        KeyCode::Char('K')          => CalStep::PrevMonth,
        KeyCode::Char('J')          => CalStep::NextMonth,
        KeyCode::Up   if shift      => CalStep::PrevMonth,
        KeyCode::Down if shift      => CalStep::NextMonth,
        KeyCode::Up                 => CalStep::PrevWeek,
        KeyCode::Down               => CalStep::NextWeek,
        KeyCode::PageUp   if !shift => CalStep::PrevMonth,
        KeyCode::PageDown if !shift => CalStep::NextMonth,
        // The three jumps, bare only.
        KeyCode::Home if !shift     => CalStep::MonthStart,
        KeyCode::End  if !shift     => CalStep::MonthEnd,
        KeyCode::Char('t')          => CalStep::Today,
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

/// The only field in the app that carries a horizontal scroll, which has to go
/// back to zero whenever the text changes.
fn item_props_text_field(app: &mut App) -> Option<TextField<'_>> {
    let Mode::ItemProps { edit_buf: Some((buf, cursor, scroll)), .. } = &mut app.mode
        else { return None };
    Some(TextField::with_scroll(buf, cursor, scroll))
}

fn handle_item_props(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // In-place text editing takes the key before the dialog's navigation.
    if matches!(&app.mode, Mode::ItemProps { edit_buf: Some(_), .. }) {
        match edit_text_field(app, code, modifiers, item_props_text_field) {
            LineEditResult::Confirm => app.item_props_text_confirm(),
            LineEditResult::Cancel  => app.item_props_cancel(),
            _ => {}
        }
        return;
    }
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.item_props_cursor_down(), up:   &|a| a.item_props_cursor_up(),
        pgdn: &|a| a.item_props_cursor_pgdn(), pgup: &|a| a.item_props_cursor_pgup(),
        end:  &|a| a.item_props_cursor_end(),  home: &|a| a.item_props_cursor_home(),
        top:  &|a| a.item_props_cursor_screen_top(),
        mid:  &|a| a.item_props_cursor_screen_mid(),
        bot:  &|a| a.item_props_cursor_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Esc                        => app.item_props_cancel(),
        // ENTER leaves the box and keeps the changes, which is what its footer
        // has always said and what Agenda's box page gives it.  It used to open
        // the text editor, leaving Esc as the only way out -- and so unable to
        // mean cancel.  F2 and `i` below are that editor's keys.
        KeyCode::Enter                      => app.item_props_accept(),
        KeyCode::F(2)                       => app.item_props_edit(),
        KeyCode::F(3)                       => app.item_props_choices(),
        // SPACE opens the box behind an ellipsis setting, which here is the
        // Note.  F3 above no longer answers on that row -- it opened the same
        // editor F2 does, so one key was named Choices with nothing to choose.
        KeyCode::Char(' ')                  => app.item_props_open_ellipsis(),
        KeyCode::Up                         => app.item_props_cursor_up(),
        KeyCode::Down                       => app.item_props_cursor_down(),
        KeyCode::Home                       => app.item_props_cursor_home(),
        KeyCode::End                        => app.item_props_cursor_end(),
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
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.col_sub_pick_down(), up:   &|a| a.col_sub_pick_up(),
        pgdn: &|a| a.col_sub_pick_pgdn(), pgup: &|a| a.col_sub_pick_pgup(),
        end:  &|a| a.col_sub_pick_end(),  home: &|a| a.col_sub_pick_home(),
        top:  &|a| a.col_sub_pick_screen_top(),
        mid:  &|a| a.col_sub_pick_screen_mid(),
        bot:  &|a| a.col_sub_pick_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Up              => app.col_sub_pick_up(),
        KeyCode::Down            => app.col_sub_pick_down(),
        KeyCode::Home            => app.col_sub_pick_home(),
        KeyCode::End             => app.col_sub_pick_end(),
        KeyCode::Char(' ')       => app.col_sub_pick_toggle(),
        KeyCode::F(2)            => app.col_sub_pick_begin_edit(),
        KeyCode::F(6)            => app.col_sub_pick_open_props(),
        KeyCode::Insert          => app.col_sub_pick_begin_create(CatInsert::Below),
        KeyCode::Delete          => app.col_sub_pick_open_confirm_delete(),
        KeyCode::Enter | KeyCode::Esc | KeyCode::F(3) => app.col_sub_pick_close(),
        KeyCode::F(7)            => app.cat_search_prev(),
        KeyCode::F(8)            => app.cat_search_next(),
        KeyCode::Backspace       => app.cat_search_backspace(),
        // The same verbs on the same letters as the Category Manager: it is the
        // same tree, so what edits it should not depend on the window it is
        // shown in.  Every letter fell through to a catch-all `cat_search_char`
        // until this commit, so o, O, i, x and u opened a search for "o", "O",
        // "i", "x" and "u" instead of doing anything.  Search opens with /, as
        // it does in the Category Manager, which is what the comment that stood
        // here already claimed.
        KeyCode::Char(ch) if !modifiers.contains(KeyModifiers::CONTROL)
                          && !modifiers.contains(KeyModifiers::ALT) => {
            match shift_char(ch, modifiers) {
                'i' => app.col_sub_pick_begin_edit(),
                'o' => app.col_sub_pick_begin_create(CatInsert::Below),
                'O' => app.col_sub_pick_begin_create(CatInsert::Above),
                'x' => app.col_sub_pick_open_confirm_delete(),
                'u' => app.undo(),
                '/' => app.cat_search_open(),
                _   => {}
            }
        }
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
        KeyCode::BackTab | KeyCode::Up   | KeyCode::Char('k') => app.sec_form_field_prev(),
        KeyCode::Home => app.sec_form_field_home(),
        KeyCode::End  => app.sec_form_field_end(),
        KeyCode::Tab     | KeyCode::Down | KeyCode::Char('j') => app.sec_form_field_next(),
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
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.sec_choices_down(), up:   &|a| a.sec_choices_up(),
        pgdn: &|a| a.sec_choices_pgdn(), pgup: &|a| a.sec_choices_pgup(),
        end:  &|a| a.sec_choices_end(),  home: &|a| a.sec_choices_home(),
        top:  &|a| a.sec_choices_screen_top(),
        mid:  &|a| a.sec_choices_screen_mid(),
        bot:  &|a| a.sec_choices_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Up       => app.sec_choices_up(),
        KeyCode::Down     => app.sec_choices_down(),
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
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.assign_cursor_down(), up:   &|a| a.assign_cursor_up(),
        pgdn: &|a| a.assign_cursor_pgdn(), pgup: &|a| a.assign_cursor_pgup(),
        end:  &|a| a.assign_cursor_end(),  home: &|a| a.assign_cursor_home(),
        top:  &|a| a.assign_cursor_screen_top(),
        mid:  &|a| a.assign_cursor_screen_mid(),
        bot:  &|a| a.assign_cursor_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Up       => app.assign_cursor_up(),
        KeyCode::Down     => app.assign_cursor_down(),
        KeyCode::Home     => app.assign_cursor_home(),
        KeyCode::End      => app.assign_cursor_end(),
        KeyCode::F(2)     => app.assign_begin_edit(),
        KeyCode::Insert   => app.assign_begin_create(CatInsert::Below),
        KeyCode::Delete   => app.assign_open_confirm_delete(),
        KeyCode::Char(' ')     => app.assign_toggle(),
        KeyCode::Enter | KeyCode::Esc | KeyCode::F(3) => app.assign_close(),
        KeyCode::F(7)     => app.cat_search_prev(),
        KeyCode::F(8)     => app.cat_search_next(),
        KeyCode::Backspace => app.cat_search_backspace(),
        // As in the Select Category picker above and the Category Manager: this
        // window shows the same tree, so it takes the same verbs.
        KeyCode::Char(ch) if !modifiers.contains(KeyModifiers::CONTROL)
                          && !modifiers.contains(KeyModifiers::ALT) => {
            match shift_char(ch, modifiers) {
                'i' => app.assign_begin_edit(),
                'o' => app.assign_begin_create(CatInsert::Below),
                'O' => app.assign_begin_create(CatInsert::Above),
                'x' => app.assign_open_confirm_delete(),
                'u' => app.undo(),
                '/' => app.cat_search_open(),
                _   => {}
            }
        }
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
        // Alt names the menus here too.  It reorders nothing, and an unclaimed
        // chord is swallowed so it cannot reach the bare-key verbs below --
        // Alt+o must not add a view the way a bare o does.
        if let KeyCode::Char(ch) = code {
            app.open_menu_at(ch);
        }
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
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.vmgr_cursor_down(), up:   &|a| a.vmgr_cursor_up(),
        pgdn: &|a| a.vmgr_cursor_pgdn(), pgup: &|a| a.vmgr_cursor_pgup(),
        end:  &|a| a.vmgr_cursor_end(),  home: &|a| a.vmgr_cursor_home(),
        top:  &|a| a.vmgr_cursor_screen_top(),
        mid:  &|a| a.vmgr_cursor_screen_mid(),
        bot:  &|a| a.vmgr_cursor_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Up       => app.vmgr_cursor_up(),
        KeyCode::Down     => app.vmgr_cursor_down(),
        KeyCode::Home     => app.vmgr_cursor_home(),
        KeyCode::End      => app.vmgr_cursor_end(),
        KeyCode::Enter    => app.vmgr_select(),
        KeyCode::Insert   => app.view_add_open(),
        KeyCode::Delete   => app.vmgr_open_confirm_delete(),
        KeyCode::F(2)  => app.vmgr_begin_rename(),
        // No F(4).  Delete and x both open the same dialog a few lines down,
        // which is what they do to an item, a section and a category too, and
        // F4 is Done on the View screen -- the one key that meant two things.
        KeyCode::F(6)  => app.vmgr_begin_props(),
        KeyCode::F(8) | KeyCode::Esc => app.close_view_mgr(),
        KeyCode::F(9)  => { app.close_view_mgr(); app.toggle_catmgr(); }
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

fn vmgr_rename_field(app: &mut App) -> Option<TextField<'_>> {
    match &mut app.vmgr_state.mode {
        ViewMgrMode::Rename { buffer, cursor } => Some(TextField::new(buffer, cursor)),
        _ => None,
    }
}

fn handle_vmgr_rename(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    match edit_text_field(app, code, modifiers, vmgr_rename_field) {
        LineEditResult::Confirm => app.vmgr_rename_confirm(),
        LineEditResult::Cancel  => app.vmgr_rename_cancel(),
        _ => {}
    }
}

fn handle_vmgr_delete(app: &mut App, key: BareKey) {
    let code = key.code();
    match code {
        KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => app.vmgr_delete_confirm(),
        KeyCode::Esc   | KeyCode::Char('n') | KeyCode::Char('N') => app.vmgr_delete_cancel(),
        _ => {}
    }
}

/// Only while the name is actually being edited -- the rest of the time the
/// dialog's keys are navigation, not text.
fn vmgr_props_name_field(app: &mut App) -> Option<TextField<'_>> {
    match &mut app.vmgr_state.mode {
        ViewMgrMode::Props { name_buf, name_cur, name_editing: true, .. } =>
            Some(TextField::new(name_buf, name_cur)),
        _ => None,
    }
}

fn handle_vmgr_props(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // Name field text editing (when actively editing).
    let name_editing = matches!(&app.vmgr_state.mode, ViewMgrMode::Props { name_editing: true, .. });
    if name_editing {
        match edit_text_field(app, code, modifiers, vmgr_props_name_field) {
            LineEditResult::Confirm => { app.vmgr_props_confirm(); return; }
            LineEditResult::Cancel  => { app.vmgr_props_cancel();  return; }
            LineEditResult::Handled => return,
            LineEditResult::Unhandled => {
                // Don't let Ctrl keys leak to the section-reorder block below.
                if modifiers.contains(KeyModifiers::CONTROL) { return; }
            }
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
        if handle_vi_list(app, code, modifiers, &ListNav {
            down: &|a| a.vmgr_sec_pick_down(), up:   &|a| a.vmgr_sec_pick_up(),
            pgdn: &|a| a.vmgr_sec_pick_pgdn(), pgup: &|a| a.vmgr_sec_pick_pgup(),
            end:  &|a| a.vmgr_sec_pick_end(),  home: &|a| a.vmgr_sec_pick_home(),
            top:  &|a| a.vmgr_sec_pick_screen_top(),
            mid:  &|a| a.vmgr_sec_pick_screen_mid(),
            bot:  &|a| a.vmgr_sec_pick_screen_bot(),
        }) { return; }
        match code {
            KeyCode::Enter    => app.vmgr_sec_pick_confirm(),
            KeyCode::Esc      => app.vmgr_sec_pick_cancel(),
            KeyCode::Up       => app.vmgr_sec_pick_up(),
            KeyCode::Down     => app.vmgr_sec_pick_down(),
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

    // Ctrl+k/j or Ctrl+Up/Down: reorder sections (only when not editing the name).
    //
    // Below every sub-layer, not above them.  It used to run first, and took
    // Ctrl+Up/Down from whatever was open over the dialog: the date filter's
    // calendar lost its year step entirely -- Ctrl+Left/Right still stepped the
    // month, so three of the four worked and the fourth did nothing -- while
    // the Section Properties twin, which has no reorder of its own, stepped
    // all four.  The statistics popup took it the same way, reordering
    // sections behind a popup that any key was supposed to shut.
    //
    // The calendar has since moved its month and year to Shift, so that half
    // of the collision cannot come back however this block is ordered.  The
    // order still matters for the popup, and for the next sub-layer to want a
    // Ctrl chord of its own.
    if !name_editing && modifiers.contains(KeyModifiers::CONTROL) {
        match code {
            KeyCode::Char('k') | KeyCode::Up   => { app.vmgr_props_sec_move_up();   return; }
            KeyCode::Char('j') | KeyCode::Down => { app.vmgr_props_sec_move_down(); return; }
            _ => {}
        }
    }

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
        KeyCode::Home                                                => app.vmgr_props_field_home(),
        KeyCode::End                                                 => app.vmgr_props_field_end(),
        KeyCode::Up   | KeyCode::Char('k')                           => app.vmgr_props_field_prev_left(),
        KeyCode::F(3) | KeyCode::Char(' ') if is_sections            => app.vmgr_sec_pick_open(),
        KeyCode::F(3) | KeyCode::Char(' ') if is_item_sorting        => app.vmgr_open_item_sort(),
        KeyCode::F(3) if is_sec_sorting || is_sec_order              => app.vmgr_sec_sort_open_picker(),
        KeyCode::F(3) | KeyCode::Char(' ') if is_filter              => app.vmgr_open_filter_picker(),
        KeyCode::F(3) | KeyCode::Char(' ') if is_view_stats          => app.vmgr_stats_open(),
        KeyCode::Char(' ') if is_sec_sorting                         => app.vmgr_sec_sort_cycle(),
        KeyCode::Char(' ') if is_sec_order                           => app.vmgr_sec_order_cycle(),
        KeyCode::Char(' ') if is_bool                                => app.vmgr_props_toggle(),
        KeyCode::F(8)                                                => { app.vmgr_props_default_field(); }
        KeyCode::Left  | KeyCode::Char('h')                          => app.vmgr_props_field_left(),
        KeyCode::Right | KeyCode::Char('l')                          => app.vmgr_props_field_right(),
        _ => {}
    }
}

fn handle_vmgr_filter_picker(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.vmgr_filter_picker_down(), up:   &|a| a.vmgr_filter_picker_up(),
        pgdn: &|a| a.vmgr_filter_picker_pgdn(), pgup: &|a| a.vmgr_filter_picker_pgup(),
        end:  &|a| a.vmgr_filter_picker_end(),  home: &|a| a.vmgr_filter_picker_home(),
        top:  &|a| a.vmgr_filter_picker_screen_top(),
        mid:  &|a| a.vmgr_filter_picker_screen_mid(),
        bot:  &|a| a.vmgr_filter_picker_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Up       => app.vmgr_filter_picker_up(),
        KeyCode::Down     => app.vmgr_filter_picker_down(),
        KeyCode::Home     => app.vmgr_filter_picker_home(),
        KeyCode::End      => app.vmgr_filter_picker_end(),
        KeyCode::Char(' ') => app.vmgr_filter_picker_toggle(),
        KeyCode::F(3)     => app.vmgr_filter_date_open(),
        KeyCode::Enter    => app.vmgr_filter_picker_confirm(),
        KeyCode::Esc      => app.vmgr_filter_picker_cancel(),
        _ => {}
    }
}

/// Start or End, whichever the dialog is on; the Show and Range fields cycle
/// fixed options rather than taking text.
fn vmgr_filter_date_field(app: &mut App) -> Option<TextField<'_>> {
    let ViewMgrMode::Props { filter_state: FilterState::DateFilter {
        start_buf, start_cur, end_buf, end_cur, active_field, editing: true, ..
    }, .. } = &mut app.vmgr_state.mode else { return None };
    match active_field {
        DateFilterField::Start => Some(TextField::new(start_buf, start_cur)),
        DateFilterField::End   => Some(TextField::new(end_buf,   end_cur)),
        _ => None,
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
    // Start and End are typed *and* listed: F2 opens the text, F3 the calendar.
    if matches!(active, DateFilterField::Start | DateFilterField::End)
        && app.vmgr_filter_date_editing()
    {
        match edit_text_field(app, code, modifiers, vmgr_filter_date_field) {
            LineEditResult::Confirm   => { app.vmgr_filter_date_end_edit();    return; }
            LineEditResult::Cancel    => { app.vmgr_filter_date_cancel_edit(); return; }
            LineEditResult::Handled   => return,
            LineEditResult::Unhandled => {}
        }
    }
    match code {
        KeyCode::Enter              => app.vmgr_filter_date_confirm(),
        KeyCode::Esc                => app.vmgr_filter_date_cancel(),
        KeyCode::Tab | KeyCode::Down | KeyCode::Char('j')   => app.vmgr_filter_date_tab(),
        KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => app.vmgr_filter_date_tab_back(),
        KeyCode::Home => app.vmgr_filter_date_field_home(),
        KeyCode::End  => app.vmgr_filter_date_field_end(),
        KeyCode::Char(' ')          => app.vmgr_filter_date_toggle(),
        // F2 opens the date for text, F3 opens the calendar: a date setting is
        // typed and listed both, so the two verbs sit side by side.
        KeyCode::F(2) | KeyCode::Char('i') => app.vmgr_filter_date_begin_edit(),
        KeyCode::Delete             => app.vmgr_filter_date_clear_field(),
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
        KeyCode::Home => app.vmgr_sort_field_home(),
        KeyCode::End  => app.vmgr_sort_field_end(),
        KeyCode::F(3) => app.vmgr_sort_open_picker(),
        KeyCode::Char(' ') => app.vmgr_sort_space(),
        _ => {}
    }
}

fn handle_vmgr_sort_picker(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.vmgr_sort_picker_down(), up:   &|a| a.vmgr_sort_picker_up(),
        pgdn: &|a| a.vmgr_sort_picker_pgdn(), pgup: &|a| a.vmgr_sort_picker_pgup(),
        end:  &|a| a.vmgr_sort_picker_end(),  home: &|a| a.vmgr_sort_picker_home(),
        top:  &|a| a.vmgr_sort_picker_screen_top(),
        mid:  &|a| a.vmgr_sort_picker_screen_mid(),
        bot:  &|a| a.vmgr_sort_picker_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Up       => app.vmgr_sort_picker_up(),
        KeyCode::Down     => app.vmgr_sort_picker_down(),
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

fn sec_props_head_field(app: &mut App) -> Option<TextField<'_>> {
    match &mut app.sec_mode {
        SectionMode::Props { head_buf, head_cur, active_field: SecPropsField::Head,
                             editing: true, .. } =>
            Some(TextField::new(head_buf, head_cur)),
        _ => None,
    }
}

fn handle_sec_props_normal(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // The head's category list first, for the reason the column's box gives:
    // the head is a text field, and the editor would eat the list's keys.
    if app.sec_props_head_pick_open_p() {
        match head_pick_key(code, modifiers) {
            HeadPickKey::Step(d) => app.sec_props_head_pick_step(d),
            HeadPickKey::Confirm => app.sec_props_head_pick_confirm(),
            HeadPickKey::Cancel  => app.sec_props_head_pick_cancel(),
            HeadPickKey::Ignore  => {}
        }
        return;
    }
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
    if is_head && app.sec_props_editing() {
        match edit_text_field(app, code, modifiers, sec_props_head_field) {
            // See the column box: the open text answers for ENTER and Esc.
            LineEditResult::Confirm   => { app.sec_props_end_edit();    return; }
            LineEditResult::Cancel    => { app.sec_props_cancel_edit(); return; }
            LineEditResult::Handled   => return,
            LineEditResult::Unhandled => {}
        }
    }
    match code {
        KeyCode::Enter => app.sec_props_confirm(),
        KeyCode::Esc   => app.sec_props_cancel(),
        // On the Filter setting the arrows and j / k walk its list instead.
        KeyCode::Up   | KeyCode::Char('k') if is_filter => app.sec_filter_list_up(),
        KeyCode::Down | KeyCode::Char('j') if is_filter => app.sec_filter_list_down(),
        KeyCode::Tab     | KeyCode::Down | KeyCode::Char('j') => app.sec_props_tab(),
        KeyCode::BackTab | KeyCode::Up   | KeyCode::Char('k') => app.sec_props_tab_back(),
        KeyCode::Home => app.sec_props_field_home(),
        KeyCode::End  => app.sec_props_field_end(),
        KeyCode::F(3) | KeyCode::Char(' ') if is_sorting => app.sec_open_sort_dialog(),
        // Space opens a secondary box wherever F3 does.  The filter had F3
        // alone, the one list-shaped gap the phase-3 survey turned up.
        KeyCode::F(3) | KeyCode::Char(' ') if is_filter => app.sec_open_filter_picker(),
        // F3 (CHOICES) on the head: which category this section heads.  F2
        // still renames the section, as the column's box still renames its
        // category -- two verbs on one setting, which is how Agenda has it.
        KeyCode::F(3) | KeyCode::Char(' ') if is_head => app.sec_props_head_pick_open(),
        KeyCode::F(2) | KeyCode::Char('i') if is_head => app.sec_props_begin_edit(),
        _ => {}
    }
}

fn handle_sec_filter_picker(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.sec_filter_picker_down(), up:   &|a| a.sec_filter_picker_up(),
        pgdn: &|a| a.sec_filter_picker_pgdn(), pgup: &|a| a.sec_filter_picker_pgup(),
        end:  &|a| a.sec_filter_picker_end(),  home: &|a| a.sec_filter_picker_home(),
        top:  &|a| a.sec_filter_picker_screen_top(),
        mid:  &|a| a.sec_filter_picker_screen_mid(),
        bot:  &|a| a.sec_filter_picker_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Up       => app.sec_filter_picker_up(),
        KeyCode::Down     => app.sec_filter_picker_down(),
        KeyCode::Home     => app.sec_filter_picker_home(),
        KeyCode::End      => app.sec_filter_picker_end(),
        KeyCode::Char(' ') => app.sec_filter_picker_toggle(),
        KeyCode::F(3)     => app.sec_filter_date_open(),
        KeyCode::Enter    => app.sec_filter_picker_confirm(),
        KeyCode::Esc      => app.sec_filter_picker_cancel(),
        _ => {}
    }
}

fn sec_filter_date_field(app: &mut App) -> Option<TextField<'_>> {
    let SectionMode::Props { filter_state: FilterState::DateFilter {
        start_buf, start_cur, end_buf, end_cur, active_field, editing: true, ..
    }, .. } = &mut app.sec_mode else { return None };
    match active_field {
        DateFilterField::Start => Some(TextField::new(start_buf, start_cur)),
        DateFilterField::End   => Some(TextField::new(end_buf,   end_cur)),
        _ => None,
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
    if matches!(active, DateFilterField::Start | DateFilterField::End)
        && app.sec_filter_date_editing()
    {
        match edit_text_field(app, code, modifiers, sec_filter_date_field) {
            LineEditResult::Confirm   => { app.sec_filter_date_end_edit();    return; }
            LineEditResult::Cancel    => { app.sec_filter_date_cancel_edit(); return; }
            LineEditResult::Handled   => return,
            LineEditResult::Unhandled => {}
        }
    }
    match code {
        KeyCode::Enter              => app.sec_filter_date_confirm(),
        KeyCode::Esc                => app.sec_filter_date_cancel(),
        KeyCode::Tab | KeyCode::Down | KeyCode::Char('j')   => app.sec_filter_date_tab(),
        KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => app.sec_filter_date_tab_back(),
        KeyCode::Home => app.sec_filter_date_field_home(),
        KeyCode::End  => app.sec_filter_date_field_end(),
        KeyCode::Char(' ')          => app.sec_filter_date_toggle(),
        // F2 opens the date for text, F3 opens the calendar: a date setting is
        // typed and listed both, so the two verbs sit side by side.
        KeyCode::F(2) | KeyCode::Char('i') => app.sec_filter_date_begin_edit(),
        KeyCode::Delete             => app.sec_filter_date_clear_field(),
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
        KeyCode::Home => app.sec_sort_field_home(),
        KeyCode::End  => app.sec_sort_field_end(),
        KeyCode::F(3) => app.sec_sort_open_picker(),
        KeyCode::Char(' ') => app.sec_sort_space(),
        _ => {}
    }
}

fn handle_sec_sort_picker(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if handle_vi_list(app, code, modifiers, &ListNav {
        down: &|a| a.sec_sort_picker_down(), up:   &|a| a.sec_sort_picker_up(),
        pgdn: &|a| a.sec_sort_picker_pgdn(), pgup: &|a| a.sec_sort_picker_pgup(),
        end:  &|a| a.sec_sort_picker_end(),  home: &|a| a.sec_sort_picker_home(),
        top:  &|a| a.sec_sort_picker_screen_top(),
        mid:  &|a| a.sec_sort_picker_screen_mid(),
        bot:  &|a| a.sec_sort_picker_screen_bot(),
    }) { return; }
    match code {
        KeyCode::Up       => app.sec_sort_picker_up(),
        KeyCode::Down     => app.sec_sort_picker_down(),
        KeyCode::Home     => app.sec_sort_picker_home(),
        KeyCode::End      => app.sec_sort_picker_end(),
        KeyCode::Enter    => app.sec_sort_picker_confirm(),
        KeyCode::Esc      => app.sec_sort_picker_cancel(),
        _ => {}
    }
}

// ── Tools Customize handlers ──────────────────────────────────────────────────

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

fn customize_hex_field(app: &mut App) -> Option<TextField<'_>> {
    let CustomizeSubMode::EditHex { buf, char_cur, .. } = &mut app.customize_state.as_mut()?.sub_mode
        else { return None };
    Some(TextField::new(buf, char_cur))
}

fn handle_customize_hex(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    match edit_text_field(app, code, modifiers, customize_hex_field) {
        LineEditResult::Confirm => app.customize_hex_confirm(),
        LineEditResult::Cancel  => app.customize_hex_cancel(),
        _ => {}
    }
}

fn file_props_desc_field(app: &mut App) -> Option<TextField<'_>> {
    match &mut app.save_state {
        SaveState::FileProps { desc_buf, desc_cursor,
                               active_field: FilePropsField::Description,
                               desc_editing: true, .. } =>
            Some(TextField::new(desc_buf, desc_cursor)),
        _ => None,
    }
}

fn handle_file_props(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    let has_pw_sub = matches!(&app.save_state, SaveState::FileProps { password_sub: Some(_), .. });

    // The boxes stack: Display Format or Input Format over Global Date
    // Settings over this one, each taking the keys while it is the top.
    if app.file_props_display_open_p() {
        handle_display_format(app, code, modifiers);
        return;
    }
    if app.file_props_input_open_p() {
        handle_input_format(app, code);
        return;
    }
    if app.file_props_dates_open_p() {
        handle_global_dates(app, code, modifiers);
        return;
    }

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

    let active = match &app.save_state {
        SaveState::FileProps { active_field, .. } => *active_field,
        _ => return,
    };
    let desc_active = active == FilePropsField::Description;
    let desc_editing = matches!(&app.save_state,
        SaveState::FileProps { active_field: FilePropsField::Description, desc_editing: true, .. });

    if desc_editing {
        match edit_text_field(app, code, modifiers, file_props_desc_field) {
            // ENTER completes the description and the box stays, as it does in
            // every other box with a typed setting; a second press reaches the
            // box itself.  Esc has always had both meanings here.
            LineEditResult::Confirm   => { app.file_props_desc_end_edit(); return; }
            LineEditResult::Cancel    => { app.file_props_cancel();        return; }
            LineEditResult::Handled   => return,
            LineEditResult::Unhandled => {}
        }
    }

    match code {
        KeyCode::Esc   => app.file_props_cancel(),
        KeyCode::Enter => app.file_props_confirm(),
        KeyCode::Tab | KeyCode::Up | KeyCode::Down
            | KeyCode::Char('j') | KeyCode::Char('k') => app.file_props_tab(),
            KeyCode::Home => app.file_props_field_home(),
            KeyCode::End  => app.file_props_field_end(),
        KeyCode::BackTab => app.file_props_tab(),
        KeyCode::F(2) if desc_active && !desc_editing => app.file_props_desc_begin_edit(),
        // The password setting draws "..." and opens a secondary box, so Space
        // is its key.  F3 opened it too, naming Choices over a setting with no
        // list, the same duplicate the two Note rows carried.
        // Two settings draw "..." and open a box of their own, so Space is
        // the key for both -- but it has to ask which one it is on.  It
        // reached the password from either row before this one existed.
        KeyCode::F(2) => match active {
            FilePropsField::Password    => app.file_props_open_password(),
            FilePropsField::GlobalDates => app.file_props_dates_open(),
            FilePropsField::Description => {}
        },
        KeyCode::Char('i') if desc_active && !desc_editing
                                                          => app.file_props_desc_begin_edit(),
        KeyCode::Char(' ') => match active {
            FilePropsField::Password    => app.file_props_open_password(),
            FilePropsField::GlobalDates => app.file_props_dates_open(),
            FilePropsField::Description => {}
        },
        _ => {}
    }
}

/// The Global Date Settings box.
///
/// Fifteen rows: two doors, eight typed, five chosen from a list.  F3 opens
/// a list where there is one, Space and the arrows step it, F2 types into a
/// typed row, F8 puts one setting back.
fn handle_global_dates(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    if app.file_props_dates_choices_open_p() {
        match code {
            KeyCode::Up    | KeyCode::Char('k') => app.file_props_dates_choices_move(false),
            KeyCode::Down  | KeyCode::Char('j') => app.file_props_dates_choices_move(true),
            KeyCode::Enter | KeyCode::Char(' ') => app.file_props_dates_choices_confirm(),
            KeyCode::Esc   | KeyCode::F(3)      => app.file_props_dates_choices_cancel(),
            _ => {}
        }
        return;
    }

    let editing = app.file_props_dates_ref().is_some_and(|b| b.editing);
    if editing {
        match edit_text_field(app, code, modifiers, global_dates_text_field) {
            LineEditResult::Confirm   => { app.file_props_dates_end_edit();    return; }
            LineEditResult::Cancel    => { app.file_props_dates_cancel_edit(); return; }
            LineEditResult::Handled   => return,
            LineEditResult::Unhandled => {}
        }
    }

    let field = app.file_props_dates_ref().map(|b| b.active_field);
    let door  = field.is_some_and(dates_is_door);
    let typed = field.is_some_and(dates_is_typed);

    match code {
        KeyCode::Esc   => app.file_props_dates_cancel(),
        // Space and F2 open a door; ENTER always reaches the box, as it
        // does on File Properties' own password row.  Letting ENTER open a
        // door instead left no way to accept the box from one of those two
        // rows -- it just opened the door again.
        KeyCode::Char(' ') | KeyCode::F(2) | KeyCode::Char('i') if door =>
            match field {
                Some(DatesField::DisplayFormat) => app.file_props_display_open(),
                _                               => app.file_props_input_open(),
            },
        KeyCode::Enter => app.file_props_dates_confirm(),
        KeyCode::Up   | KeyCode::Char('k') | KeyCode::BackTab =>
            app.file_props_dates_step_field(false),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab =>
            app.file_props_dates_step_field(true),
        KeyCode::Left  | KeyCode::Char('h') if !typed => app.file_props_dates_step(false),
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(' ') if !typed =>
            app.file_props_dates_step(true),
        KeyCode::F(3)  => app.file_props_dates_choices_open(),
        KeyCode::F(8)  => app.file_props_dates_default_field(),
        KeyCode::F(2) | KeyCode::Char('i') => app.file_props_dates_begin_edit(),
        _ => {}
    }
}

fn global_dates_text_field(app: &mut App) -> Option<TextField<'_>> {
    let b = app.file_props_dates_mut()?;
    if !b.editing { return None }
    let (buf, cur) = (&mut b.text_buf, &mut b.text_cur);
    Some(TextField::new(buf, cur))
}

/// The Input Format box: three settings, all chosen from a list.
fn handle_input_format(app: &mut App, code: KeyCode) {
    if app.file_props_input_choices_open_p() {
        match code {
            KeyCode::Up    | KeyCode::Char('k') => app.file_props_input_choices_move(false),
            KeyCode::Down  | KeyCode::Char('j') => app.file_props_input_choices_move(true),
            KeyCode::Enter | KeyCode::Char(' ') => app.file_props_input_choices_confirm(),
            KeyCode::Esc   | KeyCode::F(3)      => app.file_props_input_choices_cancel(),
            _ => {}
        }
        return;
    }
    match code {
        KeyCode::Esc   => app.file_props_input_cancel(),
        KeyCode::Enter => app.file_props_input_confirm(),
        KeyCode::Up   | KeyCode::Char('k') | KeyCode::BackTab =>
            app.file_props_input_step_field(false),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab =>
            app.file_props_input_step_field(true),
        KeyCode::Left  | KeyCode::Char('h') => app.file_props_input_step(false),
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(' ') =>
            app.file_props_input_step(true),
        KeyCode::F(3)  => app.file_props_input_choices_open(),
        KeyCode::F(8)  => app.file_props_input_default_field(),
        _ => {}
    }
}

/// The Display Format box: the seven the file shares with a Date column.
///
/// The same seven a Date column has, so the keys are the column box's --
/// F3 for a list, Space and the arrows to step, F8 for the default, F2 to
/// open the pattern.
fn handle_display_format(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    // A Choices list, while it is up, takes the keys first.
    if app.file_props_display_choices_open_p() {
        match code {
            KeyCode::Up    | KeyCode::Char('k') => app.file_props_display_choices_move(false),
            KeyCode::Down  | KeyCode::Char('j') => app.file_props_display_choices_move(true),
            KeyCode::Enter | KeyCode::Char(' ') => app.file_props_display_choices_confirm(),
            KeyCode::Esc   | KeyCode::F(3)      => app.file_props_display_choices_cancel(),
            _ => {}
        }
        return;
    }

    let on_pattern = app.file_props_display_mut()
                        .is_some_and(|d| d.active_field == PropsField::Pattern && d.editing);
    if on_pattern {
        match edit_text_field(app, code, modifiers, display_format_pattern_field) {
            LineEditResult::Confirm => {
                if let Some(d) = app.file_props_display_mut() { d.editing = false; }
                return;
            }
            LineEditResult::Cancel => {
                if let Some(d) = app.file_props_display_mut() {
                    if let Some(p) = d.pre_edit.take() {
                        d.pattern_cur = p.chars().count();
                        d.pattern_buf = p;
                    }
                    d.editing = false;
                }
                return;
            }
            LineEditResult::Handled   => return,
            LineEditResult::Unhandled => {}
        }
    }

    match code {
        KeyCode::Esc   => app.file_props_display_cancel(),
        KeyCode::Enter => app.file_props_display_confirm(),
        KeyCode::Up   | KeyCode::Char('k') | KeyCode::BackTab =>
            app.file_props_display_step_field(false),
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab =>
            app.file_props_display_step_field(true),
        KeyCode::Left  | KeyCode::Char('h') => app.file_props_display_step(false),
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(' ') =>
            app.file_props_display_step(true),
        KeyCode::F(3)  => app.file_props_display_choices_open(),
        KeyCode::F(8)  => app.file_props_display_default_field(),
        KeyCode::F(2) | KeyCode::Char('i') => {
            if let Some(d) = app.file_props_display_mut() {
                if d.active_field == PropsField::Pattern {
                    d.pre_edit = Some(d.pattern_buf.clone());
                    d.pattern_cur = 0;
                    d.editing = true;
                }
            }
        }
        _ => {}
    }
}

fn display_format_pattern_field(app: &mut App) -> Option<TextField<'_>> {
    let d = app.file_props_display_mut()?;
    if d.active_field != PropsField::Pattern || !d.editing { return None }
    let (buf, cur) = (&mut d.pattern_buf, &mut d.pattern_cur);
    Some(TextField::new(buf, cur))
}
