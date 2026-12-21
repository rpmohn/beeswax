use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::Paragraph,
};
use crate::app::{App, AppScreen, AssignMode, CatMode, ChoicesKind, ColMode, CustomizeSubMode, FilterState, MenuState, Mode, SecPropsField, SectionMode, SortState, ViewMgrMode};

/// Action labels for F1–F10 (index 0 = F1, index 9 = F10).
///
/// F10 is empty everywhere now.  It opened the menu until the menu bar became
/// a permanent fixture along the top of the screen with Alt+letter opening
/// each one by name, and a cell labelled Menu under a bar that is already
/// showing would be pointing at something the user can see.
///
/// There were once shift/ctrl/alt rows here as well, swapped in while a
/// modifier was held, the way Agenda's bar works. Nothing in beeswax binds a
/// modified F-key, so all sixty of those cells were empty and holding Ctrl
/// only blanked the bar. They are gone, along with the modifier tracking that
/// drove them.
pub struct FKeyLabels {
    pub normal: [&'static str; 10],
}

/// Empty, and every key bound as it always was.
///
/// Each one is named in words by a menu on the bar along the top, which is on
/// the screen at all times and has room to say what it does: Edit F2, Choices
/// F3, Note F5, Properties F6 and Mark F7 under Edit; Done F4 under Item;
/// Manager F8 under View and Manager F9 under Category; Context F1 under Help.
/// Two places naming one key is two places to keep in step, and the bottom bar
/// is the one that cannot explain itself.  Nothing here binds anything -- the
/// labels went, the keys did not.
///
/// So this screen's bar is ten blank cells under their numbers.  It is kept
/// rather than dropped because the two rows are part of the frame every screen
/// shares, and because a dialog opened over this one fills them again.
///
/// Only the screens that carry a menu bar are thinned this way -- these two
/// and the View Manager below.  The dialog tables keep their Edit, Choices and
/// Props, and the bar keeps its two rows for them.
///
/// Alt does open the bar from inside a dialog now, but what hangs under it
/// there is dim nearly end to end: an entry that acted would be acting on the
/// view behind the box rather than on the box.  So the bottom bar is still the
/// only thing naming a dialog's own keys, and will be until each dialog has one
/// entry point per verb for a menu entry to call -- F2, F3 and F6 inside the
/// dialogs are eighteen methods between them, picked by the field the cursor is
/// on, which is more than one entry can name.
pub static VIEW_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "", "", "", "", "", "", "", ""],
};

/// Blank too.  To View was the last label standing here: the Return menu names
/// it, and F9 is a toggle -- the key that opened this screen closes it, and Esc
/// does as well -- so a cell spelling that out was telling the reader something
/// they would reach for anyway.
pub static CATMGR_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "",  "",  "", "", "", "", "", ""],
};

/// Move mode ends with ENTER or ESC; F10 confirmed it too until F10 stopped
/// meaning anything, and two keys for one job is enough.
/// Either move mode: the keys that matter are on the status line, and none of
/// the F-keys do anything until the move is finished.
static MOVE_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "", "", "", "", "", "", "", ""],
};

static COL_FORM_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "Edit", "Choices", "", "", "Props", "", "Default", "", ""],
};

static CALENDAR_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "", "", "", "SetTime", "", "", "", ""],
};

/// Date Filter dialog: F3 opens the calendar over Start/End, F1 the help popup
/// behind it.
///
/// The only Help left in this file, and the only one that ever named anything:
/// `F(1)` is bound twice in the whole program, in this dialog and in its
/// Section-properties twin, which both land here.  The other fourteen tables
/// carried the label over a key that did nothing.
static DATE_FILTER_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["Help", "", "Calendar", "", "", "", "", "", "", ""],
};

/// The date-bound calendar has no time component, so no SetTime -- and with
/// Help gone there is nothing else, F3 having opened this and Esc shutting it.
static DATE_CAL_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "", "", "", "", "", "", "", ""],
};

/// Blank: the two fields and the keys between them are drawn in the dialog,
/// and SetTime is the key that opened it.
static SET_TIME_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "", "", "", "", "", "", "", ""],
};

static SEARCH_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "", "", "", "", "PrevSel", "NextSel", "", ""],
};

/// InclCat sat on F7 here and named nothing.  The string occurred in this one
/// label and nowhere else in the program, while F7 in this dialog is
/// `cat_search_prev`: with a search open SEARCH_FKEYS wins the chain below and
/// says PrevSel, which is true, and with none open there is no selection to
/// step back through, so the key does nothing and the cell says nothing.
static ASSIGN_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "Edit", "", "", "", "Props", "", "", "", ""],
};

static CAT_PICKER_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "Edit", "", "", "", "Props", "", "", "", ""],
};

static ITEM_PROPS_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "Edit", "Choices", "", "", "Props", "", "Default", "", ""],
};

/// An open menu is self-describing, and the bar it hangs from names every key
/// the bottom bar once did.  Blank, therefore.
///
/// Its own table rather than MENU_FKEYS below, which this state used to share.
/// The two hold the same ten blanks now that MENU_FKEYS has lost its Help, but
/// they are blank for different reasons -- this one because the menu overhead
/// has already said it, that one because the dialog underneath has.
static OPEN_MENU_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "", "", "", "", "", "", "", ""],
};

/// The dialogs that spell their own keys out, along a border or in the body:
/// there is nothing for the bar to add beneath one of those.
///
/// It named F1 until F1 turned out to be bound in exactly one dialog, which has
/// a table of its own.
static MENU_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "", "", "", "", "", "", "", ""],
};

/// Used when F3=Choices is available but no other F-keys apply.
static CHOICES_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "Choices", "", "", "", "", "", "", ""],
};

static SUB_PICK_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "Edit", "", "", "", "Props", "", "", "", ""],
};

static CATPROPS_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "Edit", "Choices", "", "", "Props", "", "Default", "", ""],
};

static EDIT_FKEYS: FKeyLabels = FKeyLabels {
    // Paste, Copy, Cut, Marker, Mark, and the Compose / MakeCat / Delete /
    // Split that sat on the alt row were sketched from Agenda in 1caa7e8 and
    // never written. handle_view_input binds no F-key at all, so every one of
    // them was a promise the bar could not keep.
    normal: ["", "", "", "", "", "", "", "", "", ""],
};

pub static CUSTOMIZE_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "Edit", "Choices", "", "", "", "", "", "", ""],
};

/// Blank for the same reasons as the two screens above: this popup wears the
/// View screen's bar, so the Help menu names F1 and the Category menu names
/// F9; the Edit menu's entries learned this screen's own verbs rather than
/// falling through to the View screen's; and F8 is the toggle that opened the
/// popup, which Esc also shuts.  F4 went further and lost its binding too:
/// Delete and x open that dialog, as they do for an item, a section and a
/// category, and F4 means Done on the View screen.
pub static VIEWMGR_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "", "", "", "", "", "", "", ""],
};

pub static VIEW_PROPS_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "Edit", "Choices", "", "", "Props", "", "Default", "", ""],
};

/// Render the two-row, 10-section F-key bar into `area` (must be 2 rows tall).
pub fn render_fkey_bar(frame: &mut Frame, area: Rect, app: &App) {
    let def = if app.customize_state.is_some() {
        let sub = app.customize_state.as_ref().map(|s| &s.sub_mode);
        if matches!(sub, Some(CustomizeSubMode::EditHex { .. })) {
            &EDIT_FKEYS
        } else if matches!(sub, Some(CustomizeSubMode::SchemePicker { .. })) {
            &MENU_FKEYS
        } else {
            &CUSTOMIZE_FKEYS
        }
    } else if !matches!(app.menu, MenuState::Closed) {
        &OPEN_MENU_FKEYS
    } else if app.cat_search.is_some() {
        &SEARCH_FKEYS
    } else if matches!(app.assign_mode, AssignMode::Profile { .. }) {
        &ASSIGN_FKEYS
    } else if matches!(app.sec_mode, SectionMode::Choices { .. } | SectionMode::ConfirmRemove { .. } | SectionMode::AutoRemoveError) {
        &MENU_FKEYS   // self-describing dialogs
    } else if matches!(app.sec_mode, SectionMode::Add { .. }) {
        &CHOICES_FKEYS   // F3 = Choices (category picker)
    } else if matches!(app.sec_mode, SectionMode::Props { filter_state: FilterState::DateFilter { help: true, .. }, .. }) {
        &MENU_FKEYS   // help popup is self-describing
    } else if matches!(app.sec_mode, SectionMode::Props { filter_state: FilterState::DateFilter { cal: Some(_), .. }, .. }) {
        &DATE_CAL_FKEYS
    } else if matches!(app.sec_mode, SectionMode::Props { filter_state: FilterState::DateFilter { .. }, .. }) {
        &DATE_FILTER_FKEYS
    } else if matches!(app.sec_mode, SectionMode::Props { filter_state: FilterState::Open { .. }, .. }) {
        &MENU_FKEYS   // filter picker is self-describing
    } else if matches!(app.sec_mode, SectionMode::Props { sort_state: SortState::Dialog { picker: Some(_), .. }, .. }) {
        &MENU_FKEYS   // sort field picker is self-describing
    } else if matches!(app.sec_mode, SectionMode::Props { sort_state: SortState::Dialog { .. }, .. }) {
        &CHOICES_FKEYS   // F3 = Choices (sort field picker)
    } else if matches!(app.sec_mode, SectionMode::Props { active_field: SecPropsField::ItemSorting, .. }) {
        &CHOICES_FKEYS   // F3 = Choices (opens sort dialog)
    } else if matches!(app.sec_mode, SectionMode::Props { active_field: SecPropsField::Filter, .. }) {
        &CHOICES_FKEYS   // F3 = Choices (opens filter picker)
    } else if matches!(app.sec_mode, SectionMode::Props { .. }) {
        &MENU_FKEYS   // Head field — no F3
    } else if matches!(app.mode, Mode::ItemMove { .. })
           || matches!(app.col_mode, ColMode::Move) {
        &MOVE_FKEYS   // all three Reposition modes blank the bar
    } else if matches!(app.mode, Mode::ItemProps { .. }) {
        &ITEM_PROPS_FKEYS
    } else if matches!(app.mode, Mode::ConfirmDeleteItem { .. } | Mode::ConfirmDiscardItem { .. }) {
        &MENU_FKEYS   // item delete/discard dialog is self-describing
    } else if matches!(app.col_mode,
        ColMode::QuickAdd { .. } | ColMode::Choices { kind: ChoicesKind::Category, .. }) {
        &CAT_PICKER_FKEYS   // F2 renames, F6 opens properties, Ins adds, Del removes
    } else if matches!(app.col_mode, ColMode::ConfirmRemove { .. }) {
        &MENU_FKEYS
    } else if matches!(app.col_mode, ColMode::Calendar { .. }) {
        &CALENDAR_FKEYS
    } else if matches!(app.col_mode, ColMode::SetTime { .. }) {
        &SET_TIME_FKEYS
    } else if matches!(app.col_mode, ColMode::Form { .. } | ColMode::Choices { .. } | ColMode::Props { .. }) {
        &COL_FORM_FKEYS
    } else if matches!(app.col_mode, ColMode::SubPick { .. }) {
        if matches!(app.cat_state.mode, CatMode::Edit { .. } | CatMode::Create { .. }) {
            &EDIT_FKEYS
        } else if matches!(app.cat_state.mode, CatMode::Props { .. }) {
            &CATPROPS_FKEYS
        } else {
            &SUB_PICK_FKEYS
        }
    } else if matches!(app.cat_state.mode, CatMode::ProtectedWarning { .. } | CatMode::ConfirmDelete { .. }) {
        &MENU_FKEYS   // self-describing dialog
    } else if matches!(app.cat_state.mode, CatMode::Move) {
        &MOVE_FKEYS
    } else if matches!(app.cat_state.mode, CatMode::Props { .. }) {
        &CATPROPS_FKEYS
    } else if matches!(app.mode, Mode::Edit { .. } | Mode::Create { .. }) {
        &EDIT_FKEYS
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Rename { .. }) {
        &EDIT_FKEYS
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { ref sec_sort_picker, .. } if sec_sort_picker.is_some()) {
        &MENU_FKEYS   // section sort choices picker is self-describing
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { sort_state: SortState::Dialog { picker: Some(_), .. }, .. }) {
        &MENU_FKEYS   // sort field picker is self-describing
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { sort_state: SortState::Dialog { .. }, .. }) {
        &CHOICES_FKEYS   // F3 = Choices (sort field picker)
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { filter_state: FilterState::DateFilter { help: true, .. }, .. }) {
        &MENU_FKEYS   // help popup is self-describing
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { filter_state: FilterState::DateFilter { cal: Some(_), .. }, .. }) {
        &DATE_CAL_FKEYS
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { filter_state: FilterState::DateFilter { .. }, .. }) {
        &DATE_FILTER_FKEYS
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { .. }) {
        &VIEW_PROPS_FKEYS
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::ConfirmDelete { .. }) {
        &MENU_FKEYS
    } else {
        match app.screen {
            AppScreen::View    => &VIEW_FKEYS,
            AppScreen::CatMgr  => &CATMGR_FKEYS,
            AppScreen::ViewMgr => &VIEWMGR_FKEYS,
        }
    };
    let actions = &def.normal;

    // Layout: sec0|sec1|...|sec9  — 9 pipe chars + 10 section widths = area.width
    let w      = area.width as usize;
    let avail  = w.saturating_sub(9);
    let sec_w  = avail / 10;
    let extra  = avail % 10;  // first `extra` sections get sec_w+1

    let key_names: Vec<String> = (1..=10).map(|n| format!("F{}", n)).collect();
    let action_strs: Vec<String> = actions.iter().map(|s| s.to_string()).collect();

    let row1 = build_row(&key_names, sec_w, extra);
    let row2 = build_row(&action_strs, sec_w, extra);

    frame.render_widget(
        Paragraph::new(vec![row1, row2])
            .style(app.theme.bar),
        area,
    );
}

fn build_row(labels: &[String], sec_w: usize, extra: usize) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    for (i, label) in labels.iter().enumerate() {
        if i > 0 { spans.push(Span::raw("|")); }
        let w = if i < extra { sec_w + 1 } else { sec_w };
        spans.push(Span::raw(center_in(label, w)));
    }
    Line::from(spans)
}

fn center_in(s: &str, w: usize) -> String {
    if w == 0 { return String::new(); }
    let len = s.chars().count();
    if len == 0 { return " ".repeat(w); }
    if len >= w  { return s.chars().take(w).collect(); }
    let pad = w - len;
    let l = pad / 2;
    let r = pad - l;
    format!("{}{}{}", " ".repeat(l), s, " ".repeat(r))
}
