use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::Paragraph,
};
use crate::app::{App, AppScreen, AssignMode, CatMode, ChoicesKind, ColFormField, ColMode, CustomizeSubMode, DateFilterField, FilterState, MenuState, Mode, SecPropsField, SectionMode, SortState, ViewMgrMode, ViewPropsField};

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

/// The Column Add form.  `handle_col_form` binds one F-key, F3, and only on
/// Head and Position; Enter, Esc, the arrows and Space are the rest of it, and
/// Width takes digits alone.
///
/// This table served three column states until now -- the form, the choices
/// picker and Column Properties -- which bind F3, F2/F6 and nothing at all
/// respectively.  One table over three key sets is wrong in two of them
/// whichever set it names, and it named a fourth: Edit, Choices, Props and
/// Default, of which only Choices was ever bound here.

/// The column choices picker -- which in practice is only ever the Position
/// chooser, a fixed two-line Right/Left list.  The category kind is caught
/// above by CAT_PICKER_FKEYS, and `handle_col_choices` gates Insert, Delete,
/// F2, F6 and `/` behind `on_cats`, so in the single state that reaches this
/// table the handler is movement and Enter/Esc and nothing else.
///
/// Hence a blank row.  This table carried Edit, Props and Default when it was
/// split out of COL_FORM_FKEYS: separating the three column states was right,
/// but those labels went to the wrong one of the two pickers.  Edit and Props
/// belong to the category kind, which never arrives here, and Default was
/// never bound anywhere.
static COL_CHOICES_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "", "", "", "", "", "", "", ""],
};

/// Column Properties, which binds no F-key whatever: `handle_col_props` is
/// Enter, Esc, the four arrows with their hjkl twins, and Space.
///
/// So the row is blank but for the Default that every properties dialog still
/// carries, and it is the plainest statement of what that label is: one word on
/// an otherwise empty bar, over a dialog with nothing bound to F8 or to
/// anything else in the row.
///
/// View Properties shares it, on the eight of its fifteen fields that bind
/// neither F2 nor F3.  Two dialogs whose bars say only Default are one row,
/// not two identical rows under different names.

static CALENDAR_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "", "", "", "", "SetTime", "", "", "", ""],
};

/// Date Filter dialog, on its Start and End fields alone.
///
/// Both cells are gated the same way and neither is gated in the handler:
/// `handle_sec_date_filter` and its View twin bind F1 and F3 for every field,
/// and the methods behind them are what refuse.  `date_filter_cal_open` returns
/// at `_ => return,   // no date to pick on the Show or Items-should-be rows`,
/// and `date_filter_help_open` writes `help` only under the same two fields.
/// So the Show and Items-should-be rows get MENU_FKEYS and this table is
/// reached on two fields of four.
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
/// Props went the way of the InclCat above it, and for the same reason:
/// `handle_assign_profile` binds F2, F3, F7 and F8, with no F6 among them.  F2
/// is all that is left, and it is bound.
static ASSIGN_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "Edit", "", "", "", "", "", "", "", ""],
};

static CAT_PICKER_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "Edit", "", "", "", "Props", "", "", "", ""],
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

/// View Properties on its Name field, which is the only one of fifteen where
/// F2 is bound: `is_name_inactive` gates it on Name with `name_editing` false,
/// the name being the one field that is not already live when the dialog
/// opens.  No F3 on Name, so no Choices.
///
/// F6 went from this dialog and from Item and Category Properties alike.  None
/// of the three handlers binds it -- `handle_vmgr_props`, `handle_item_props`
/// and `handle_catmgr_props` are F2 and F3 apiece -- and Props naming F6
/// inside a properties dialog was the label describing the box the reader
/// already had open.  It is bound in the two pickers, which say so in tables
/// of their own.
static VIEW_PROPS_NAME_FKEYS: FKeyLabels = FKeyLabels {
    normal: ["", "Edit", "", "", "", "", "", "", "", ""],
};

// View Properties' six fields that open something -- Sections, the two
// sortings, the sort order, Filter and View statistics -- are the F3 arms of
// `handle_vmgr_props` and answer to CHOICES_FKEYS below, which is where a
// table of their own went.  Section Properties has resolved its bar by field
// all along, and this was its twin catching up.  One table across all fifteen
// said Edit and Choices together, true on one field and six respectively, and
// on the seven toggles and View protection it said both while binding neither;
// Space is what works there, and the bar has no cell for it.

/// Every label the bar would show for the state the app is in: the table the
/// chain picks, with the three computed cells laid over it.
///
/// Split out from the drawing so that a box can name its own keys on its own
/// border from this same answer.  A second table beside this one would be a
/// second place to keep in step, which is the fault the bar is being retired
/// for; this way a border cannot say a key the bar would not.
pub fn labels_for(app: &App) -> [&'static str; 10] {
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
    } else if matches!(app.sec_mode, SectionMode::Props { filter_state: FilterState::DateFilter {
        active_field: DateFilterField::Show | DateFilterField::Range, .. }, .. }) {
        &MENU_FKEYS   // neither F1 nor F3 does anything on these two rows
    } else if matches!(app.sec_mode, SectionMode::Props { filter_state: FilterState::DateFilter { .. }, .. }) {
        &DATE_FILTER_FKEYS   // Start and End
    } else if matches!(app.sec_mode, SectionMode::Props { filter_state: FilterState::Open { .. }, .. })
           && app.filter_picker_on_date() {
        &CHOICES_FKEYS   // F3 = Choices (the date filter for this category)
    } else if matches!(app.sec_mode, SectionMode::Props { filter_state: FilterState::Open { .. }, .. }) {
        &MENU_FKEYS   // every other row binds nothing
    } else if matches!(app.sec_mode, SectionMode::Props { sort_state: SortState::Dialog { picker: Some(_), .. }, .. }) {
        &MENU_FKEYS   // sort field picker is self-describing
    } else if matches!(app.sec_mode, SectionMode::Props { sort_state: SortState::Dialog { .. }, .. }) {
        &CHOICES_FKEYS   // F3 = Choices (sort field picker)
    } else if matches!(app.sec_mode, SectionMode::Props { active_field: SecPropsField::ItemSorting, .. }) {
        &CHOICES_FKEYS   // F3 = Choices (opens sort dialog)
    } else if matches!(app.sec_mode, SectionMode::Props { active_field: SecPropsField::Filter, .. }) {
        &CHOICES_FKEYS   // F3 = Choices (opens filter picker)
    } else if matches!(app.sec_mode, SectionMode::Props { head_pick: Some(_), .. })
           || matches!(app.col_mode, ColMode::Props { head_pick: Some(_), .. }) {
        &MENU_FKEYS   // the category list is up: ENTER and ESC, nothing named
    } else if matches!(app.sec_mode, SectionMode::Props { .. }) {
        &MENU_FKEYS   // Head: F2 and F3 both arrive from the predicates below
    } else if matches!(app.mode, Mode::ItemMove { .. })
           || matches!(app.col_mode, ColMode::Move) {
        &MOVE_FKEYS   // all three Reposition modes blank the bar
    } else if matches!(app.mode, Mode::ItemProps { .. }) {
        &MENU_FKEYS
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
    } else if matches!(app.col_mode, ColMode::Props { .. }) {
        &MENU_FKEYS   // F8, and F3 on the head, arrive from the predicates
    } else if matches!(app.col_mode, ColMode::Choices { .. }) {
        &COL_CHOICES_FKEYS   // the category kind went to CAT_PICKER_FKEYS above
    } else if matches!(app.col_mode, ColMode::Form {
        active_field: ColFormField::Head | ColFormField::Position, .. }) {
        &CHOICES_FKEYS   // F3 is bound on these two; Width takes digits alone
    } else if matches!(app.col_mode, ColMode::Form { .. }) {
        &MENU_FKEYS
    } else if matches!(app.col_mode, ColMode::SubPick { .. }) {
        if matches!(app.cat_state.mode, CatMode::Edit { .. } | CatMode::Create { .. }) {
            &EDIT_FKEYS
        } else if matches!(app.cat_state.mode, CatMode::Props { .. }) {
            &MENU_FKEYS
        } else {
            &SUB_PICK_FKEYS
        }
    } else if matches!(app.cat_state.mode, CatMode::ProtectedWarning { .. } | CatMode::ConfirmDelete { .. }) {
        &MENU_FKEYS   // self-describing dialog
    } else if matches!(app.cat_state.mode, CatMode::Move) {
        &MOVE_FKEYS
    } else if matches!(app.cat_state.mode, CatMode::Props { .. }) {
        &MENU_FKEYS
    } else if matches!(app.mode, Mode::Edit { .. } | Mode::Create { .. }) {
        &EDIT_FKEYS
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Rename { .. }) {
        &EDIT_FKEYS
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { view_stats_open: true, .. }) {
        &MENU_FKEYS   // any key shuts it, as with the date filter's help popup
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
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { filter_state: FilterState::DateFilter {
        active_field: DateFilterField::Show | DateFilterField::Range, .. }, .. }) {
        &MENU_FKEYS   // neither F1 nor F3 does anything on these two rows
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { filter_state: FilterState::DateFilter { .. }, .. }) {
        &DATE_FILTER_FKEYS   // Start and End
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { filter_state: FilterState::Open { .. }, .. })
           && app.filter_picker_on_date() {
        &CHOICES_FKEYS   // F3 = Choices (the date filter for this category)
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { filter_state: FilterState::Open { .. }, .. }) {
        &MENU_FKEYS   // this dialog had no arm at all and showed the Props row
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props {
        active_field: ViewPropsField::Name, name_editing: false, .. }) {
        &VIEW_PROPS_NAME_FKEYS   // F2 = Edit, the one field of fifteen that binds it
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { active_field:
        ViewPropsField::Sections | ViewPropsField::ItemSorting |
        ViewPropsField::SectionSorting | ViewPropsField::SectionSortOrder |
        ViewPropsField::Filter | ViewPropsField::ViewStatistics, .. }) {
        &CHOICES_FKEYS   // F3 = Choices, the six fields that open something
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::Props { .. }) {
        &MENU_FKEYS   // the seven toggles, View protection, and a live name
    } else if matches!(app.vmgr_state.mode, ViewMgrMode::ConfirmDelete { .. }) {
        &MENU_FKEYS
    } else {
        match app.screen {
            AppScreen::View    => &VIEW_FKEYS,
            AppScreen::CatMgr  => &CATMGR_FKEYS,
            AppScreen::ViewMgr => &VIEWMGR_FKEYS,
        }
    };
    // F8 (DEFAULT) is the one cell no table owns.  Agenda restores "the
    // highlighted setting", so the answer depends on the field rather than on
    // the dialog, and a static row would have to be duplicated once per class
    // of field across five dialogs to say it.  One predicate instead, asked of
    // the same state the key is dispatched on, so the label and the binding
    // cannot drift apart.
    // Three cells no table owns.  Agenda scopes all three keys to "the
    // highlighted setting", so each answer depends on the field rather than on
    // the dialog, and a static row would have to be duplicated once per class
    // of field across every box to say it.  One predicate apiece instead, asked
    // of the same state the key is dispatched on, so a label and its binding
    // cannot drift apart.
    //
    // Two tables went when F2 and F3 joined F8 here: ITEM_PROPS_FKEYS, which
    // said Edit and Choices on all six of its rows while F2 answered on two,
    // and CATPROPS_FKEYS with the `catprops_row` that chose it -- a whole
    // function to pick between one table and a blank one, which is what a
    // computed cell does without a table at all.
    let mut actions = def.normal;
    if app.default_field_available() { actions[7] = "Default"; }
    if app.edit_field_available()    { actions[1] = "Edit"; }
    if app.choices_field_available() { actions[2] = "Choices"; }
    actions
}

/// Render the two-row, 10-section F-key bar into `area` (must be 2 rows tall).
pub fn render_fkey_bar(frame: &mut Frame, area: Rect, app: &App) {
    let actions = labels_for(app);
    let actions = &actions;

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
