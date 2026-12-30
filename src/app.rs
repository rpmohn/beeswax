use crate::menu::{MenuAction, MENU_BAR};
use crate::model::{Category, CategoryKind, ColFormat, Column, DateFmt, DateDisplay, Clock, DateFmtCode, TimeSep, DateSep, DateBound, OffsetUnit, DateFilter, DateFilterRange, FilterEntry, FilterOp, Item, Section, SectionSortMethod, SortNewItems, SortNa, SortOn, SortOrder, SortSeq, View};
use crate::persist;
use std::collections::HashMap;
use std::path::PathBuf;

// ── Screen ────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
pub enum AppScreen {
    View,
    CatMgr,
    ViewMgr,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CursorPos {
    SectionHead(usize),
    Item { section: usize, item: usize },
}

pub enum Mode {
    Normal,
    Edit   { buffer: String, cursor: usize, col: usize },
    Create { buffer: String, cursor: usize },
    /// "Remove this item from the section?" confirmation dialog.
    ConfirmDeleteItem { yes: bool },
    /// "Discard this item?" confirmation dialog — removes from all categories.
    ConfirmDiscardItem { yes: bool },
    /// Item Reposition (Item > Reposition): j/k and the arrows walk the item
    /// up and down its own section until Enter or Esc.
    ///
    /// `origin` is the visible row the walk started on. It is what Esc walks
    /// the item back to, and what tells a real move from a walk that wandered
    /// off and came home again.
    ItemMove { origin: usize },
    /// Item Properties modal (F6 on an item in the main column).
    /// cursor: 0=Item text, 1=Note, 2=Note file, 3=Item statistics, 4+=assigned list
    /// edit_buf: Some((buffer, cur, scroll)) when in-place text editing is active (cursor==0 only)
    ItemProps { gi: usize, cursor: usize, edit_buf: Option<(String, usize, usize)> },
}

// ── CatMgr state ──────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
pub enum CatPropsField {
    Name, ShortName, AlsoMatch, Note, NoteFile,
    ExclChildren, MatchCatName, MatchShortName,
}

/// Where a newly created category goes, relative to the cursor.
///
/// `Above`/`Below` make a sibling; `FirstChild` makes a child one
/// level deeper.  Mirrors `SectionInsert`, which does the same job for sections.
#[derive(Clone, Copy, PartialEq)]
pub enum CatInsert { Above, Below, FirstChild }

impl CatInsert {
    /// True when the new category sits one level deeper than the cursor.
    pub fn is_child(self) -> bool {
        matches!(self, CatInsert::FirstChild)
    }
}

pub enum CatMode {
    Normal,
    /// Category reorder mode (Alt+F10): Up/Down swap with adjacent siblings.
    Move,
    /// Delete confirmation dialog (Del key).
    ConfirmDelete { yes: bool, has_assignments: bool, has_children: bool },
    /// Warning shown when Del is pressed on a protected system category.
    ProtectedWarning { message: String },
    Edit   { buffer: String, cursor: usize },
    /// `insert`: where the new category goes relative to the cursor.
    Create { buffer: String, cursor: usize, insert: CatInsert },
    /// Category Properties modal (F6).
    Props {
        name_buf:         String,
        name_cur:         usize,
        short_name_buf:   String,
        short_name_cur:   usize,
        also_match_buf:   String,
        also_match_cur:   usize,
        // No cursor beside it: the field holds a value and draws it, but
        // nothing moves a caret through it while the editor is away.
        note_file_buf:    String,
        excl_children:    bool,
        match_cat_name:   bool,
        match_short_name: bool,
        active_field:     CatPropsField,
        /// True once F2 or `i` has opened the active typed setting; see
        /// `ColMode::Props::editing`.  The name, short name and also-match
        /// settings used to go live the moment the cursor reached them, and
        /// for a while afterwards the box drew them as though they still did:
        /// the whole value in the selected style whether or not F2 had opened
        /// it, so an open field had no caret to show where the next character
        /// would land.  `render_cat_props_modal` reads this now.
        editing:          bool,
        /// The setting's value as F2 found it, so Esc can put it back.
        pre_edit:         Option<String>,
        /// Snapshotted at open time for read-only display.
        parent_name:      String,
        kind:             CategoryKind,
        cat_id:           usize,
    },
}

pub struct CatMgrState {
    pub cursor:        usize,
    pub mode:          CatMode,
    pub scroll_offset: std::cell::Cell<usize>,
    pub body_height:   std::cell::Cell<usize>,
}

// ── ViewMgr state ─────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
pub enum ViewPropsField {
    Name,
    Sections,
    ItemSorting,
    SectionSorting,
    SectionSortOrder,   // only in tab order when section_sort_method != None
    HideEmptySections,
    HideDoneItems,
    HideDependentItems,
    HideInheritedItems,
    HideColumnHeads,
    SectionSeparators,
    NumberItems,
    Filter,
    ViewStatistics,
    ViewProtection,
}

impl ViewPropsField {
    pub fn next(self) -> Self {
        match self {
            Self::Name               => Self::Sections,
            Self::Sections           => Self::ItemSorting,
            Self::ItemSorting        => Self::SectionSorting,
            Self::SectionSorting     => Self::SectionSortOrder,
            Self::SectionSortOrder   => Self::HideEmptySections,
            Self::HideEmptySections  => Self::HideDoneItems,
            Self::HideDoneItems      => Self::HideDependentItems,
            Self::HideDependentItems => Self::HideInheritedItems,
            Self::HideInheritedItems => Self::HideColumnHeads,
            Self::HideColumnHeads    => Self::SectionSeparators,
            Self::SectionSeparators  => Self::NumberItems,
            Self::NumberItems        => Self::Filter,
            Self::Filter             => Self::ViewStatistics,
            Self::ViewStatistics     => Self::ViewProtection,
            Self::ViewProtection     => Self::Name,
        }
    }
    pub fn prev(self) -> Self {
        match self {
            Self::Name               => Self::ViewProtection,
            Self::Sections           => Self::Name,
            Self::ItemSorting        => Self::Sections,
            Self::SectionSorting     => Self::ItemSorting,
            Self::SectionSortOrder   => Self::SectionSorting,
            Self::HideEmptySections  => Self::SectionSortOrder,
            Self::HideDoneItems      => Self::HideEmptySections,
            Self::HideDependentItems => Self::HideDoneItems,
            Self::HideInheritedItems => Self::HideDependentItems,
            Self::HideColumnHeads    => Self::HideInheritedItems,
            Self::SectionSeparators  => Self::HideColumnHeads,
            Self::NumberItems        => Self::SectionSeparators,
            Self::Filter             => Self::NumberItems,
            Self::ViewStatistics     => Self::Filter,
            Self::ViewProtection     => Self::ViewStatistics,
        }
    }
    pub fn is_bool(self) -> bool {
        matches!(self,
            Self::HideEmptySections | Self::HideDoneItems | Self::HideDependentItems |
            Self::HideInheritedItems | Self::HideColumnHeads | Self::SectionSeparators |
            Self::NumberItems
        )
    }
    pub fn next_left(self) -> Self {
        match self {
            Self::Name               => Self::ItemSorting,
            Self::ItemSorting        => Self::SectionSorting,
            Self::SectionSorting     => Self::SectionSortOrder,
            Self::SectionSortOrder   => Self::HideEmptySections,
            Self::HideEmptySections  => Self::HideDoneItems,
            Self::HideDoneItems      => Self::HideDependentItems,
            Self::HideDependentItems => Self::HideInheritedItems,
            Self::HideInheritedItems => Self::HideColumnHeads,
            Self::HideColumnHeads    => Self::SectionSeparators,
            Self::SectionSeparators  => Self::NumberItems,
            Self::NumberItems        => Self::ViewStatistics,
            Self::ViewStatistics     => Self::ViewProtection,
            Self::ViewProtection     => Self::Name,
            Self::Sections           => Self::HideColumnHeads,
            Self::Filter             => Self::ViewStatistics,
        }
    }
    pub fn prev_left(self) -> Self {
        match self {
            Self::Name               => Self::ViewProtection,
            Self::ItemSorting        => Self::Name,
            Self::SectionSorting     => Self::ItemSorting,
            Self::SectionSortOrder   => Self::SectionSorting,
            Self::HideEmptySections  => Self::SectionSortOrder,
            Self::HideDoneItems      => Self::HideEmptySections,
            Self::HideDependentItems => Self::HideDoneItems,
            Self::HideInheritedItems => Self::HideDependentItems,
            Self::HideColumnHeads    => Self::HideInheritedItems,
            Self::SectionSeparators  => Self::HideColumnHeads,
            Self::NumberItems        => Self::SectionSeparators,
            Self::ViewStatistics     => Self::NumberItems,
            Self::ViewProtection     => Self::ViewStatistics,
            Self::Sections           => Self::Name,
            Self::Filter             => Self::NumberItems,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum SecSortTarget { Method, Order }

pub enum ViewMgrMode {
    Normal,
    Rename { buffer: String, cursor: usize },
    ConfirmDelete { yes: bool },
    Props {
        is_new:               bool,       // true when creating a new view (INS / Add View)
        name_buf:             String,
        name_cur:             usize,
        name_scroll:          usize,
        name_editing:         bool,       // true only after F2/i activates the name field
        sec_cursor:           usize,      // cursor within the sections list
        sec_return_field:     Option<ViewPropsField>,  // remembered when RIGHT jumps to Sections
        filter_return_field:  Option<ViewPropsField>,  // remembered when RIGHT jumps to Filter
        sort_state:           SortState,  // for the Item Sorting sub-dialog
        sec_sort_method:      SectionSortMethod,
        sec_sort_order:       SortOrder,
        sec_sort_picker:      Option<(SecSortTarget, usize)>, // (target, cursor)
        sec_add_picker:       Option<(usize, usize)>,          // F3 on Sections: (cursor, scroll)
        filter_state:         FilterState,
        filter_scroll:        usize,
        filter_cursor:        usize,
        hide_empty_sections:  bool,
        hide_done_items:      bool,
        hide_dependent_items: bool,
        hide_inherited_items: bool,
        hide_column_heads:    bool,
        section_separators:   bool,
        number_items:         bool,
        active_field:         ViewPropsField,
        sec_scroll:           usize,
        view_stats_open:      bool,
    },
}

pub struct ViewMgrState {
    pub cursor: usize,
    pub mode:   ViewMgrMode,
}

// ── Column state ──────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
pub enum ColFormField { Head, Width, InsertIn, Position }

#[derive(Clone, Copy, PartialEq)]
pub enum PropsField {
    Head, Width, Link, Format,
    /// Only on show while `DateDisplay` is `Custom`, which takes the six
    /// settings after it off the box.
    DateDisplay, Pattern,
    ShowDow, Clock, DateFmtCode, ShowAmPm, DateSep, TimeSep,
}

#[derive(Clone, Copy, PartialEq)]
pub enum ColPos { Right, Left }

/// Agenda's `Insert in` on the Column Add box: how many sections a new column
/// appears in.
///
/// Orthogonal to `Column::linked`, which is easy to conflate with it.  This
/// says where the column appears *now*; `linked` says whether later edits
/// travel between same-headed columns.  A column added to the current section
/// alone is still linked, so adding the same head to another section later
/// makes the two a unit -- which is Agenda's behaviour, and falls out of the
/// group being derived from the head rather than stored.
#[derive(Clone, Copy, PartialEq)]
pub enum ColScope { CurrentSection, AllSections }

impl ColScope {
    /// In the manual's own order, which is also the Choices list's.
    pub const ALL: [ColScope; 2] = [ColScope::CurrentSection, ColScope::AllSections];
    pub fn label(self) -> &'static str {
        match self {
            ColScope::CurrentSection => "Current section",
            ColScope::AllSections    => "All sections",
        }
    }
}

/// Where a new column goes, said in terms every section can resolve itself.
///
/// Agenda states `Position` as "to the right of the highlight" / "to the left
/// of the highlight", and the highlight is in exactly one section -- so an
/// index taken from that section means nothing in a section whose list
/// differs.  What travels is the *head* the highlight was on.  Verified in the
/// real program: in a view whose sections held `Shared` and `Only2 Shared`,
/// adding a column right of `Shared` from the first put it right of `Shared`
/// in the second too, not at the first section's index.
#[derive(Clone, Copy)]
pub struct ColAnchor {
    /// The head to sit beside, or `None` for the item column -- which needs no
    /// head, every section having one.
    pub head: Option<usize>,
    /// To the anchor's right rather than its left.
    pub after: bool,
    /// Which side of the item column the new column belongs on.  This is the
    /// other half of what Agenda carries: the new column lands on the same
    /// side in every section, and each section keeps its own split rather than
    /// being given the cursor section's `left_count`.
    pub left_side: bool,
}

/// Resolve `anchor` in one section: where to insert, and whether that lands
/// on this section's left side.
///
/// Three cases, and the third is the one that had to be tested rather than
/// reasoned about:
///
/// * No head wanted -- the item column was highlighted.  Every section has
///   one, so the column goes against it and `Position` picks the side.
/// * The head is here.  Sit beside it and take its side, so a column added
///   beside a left-hand column joins the left band.
/// * The head is *not* here -- an unlinked column, or one added with
///   `Insert in: Current section`.  There is nothing to sit beside, so the
///   column goes against the item column **on its right**, and this section's
///   split is left alone.  Agenda does this: a view with `When Done | Entry`
///   in one section and no left-hand column in the other put the new column
///   at `| Done Entry` there, not on the left.  The side is carried only as
///   far as the head is.
fn anchor_in(section: &Section, anchor: ColAnchor) -> (usize, bool) {
    let lc = section.left_count.min(section.columns.len());
    match anchor.head.map(|h| section.columns.iter().position(|c| c.cat_id == h)) {
        None          => (lc, anchor.left_side),
        Some(Some(i)) => (if anchor.after { i + 1 } else { i }, anchor.left_side),
        Some(None)    => (lc, false),
    }
}

/// Put `col` in one section at `anchor`, moving the band boundary with it.
///
/// `left_count` goes up by one only when the column lands on this section's
/// left side.  It is never *assigned* the cursor section's count, which is
/// what made a reposition in one section drag unrelated columns across the
/// item column in sections the user had not touched.
fn insert_col_in(section: &mut Section, anchor: ColAnchor, col: Column) {
    let lc = section.left_count.min(section.columns.len());
    let (at, left_side) = anchor_in(section, anchor);
    section.columns.insert(at, col);
    section.left_count = if left_side { lc + 1 } else { lc };
}

/// The cursor's column as a visual slot counted from the **right** edge.
///
/// A section's slots run over its displayed columns *including the item
/// column*: `columns[0..left_count]`, then the item column, then
/// `columns[left_count..]`.  Numbering them from the right is Agenda's, and
/// it is what a row move carries from one section to the next.
///
/// Counting from the right rather than the left is not a detail: the two
/// agree whenever the sections show the same number of slots, and that is
/// why a first test using two equal-length sections failed to tell them
/// apart.  With `When Done | item | Entry` against `| item | Done Entry`
/// Agenda moves down from `Done` to the *item* column and from the item
/// column to `Done`, which only the right-hand count predicts.
fn col_slot_from_right(section: &Section, col_cursor: usize) -> usize {
    let n   = section.columns.len();
    let lc  = section.left_count.min(n);
    let vfl = match col_cursor {
        0            => lc,          // the item column sits after the left band
        c if c <= lc => c - 1,       // left band
        c            => c.min(n),    // right band, one slot further along
    };
    n - vfl.min(n)
}

/// The inverse: which `col_cursor` shows slot `slot` in this section.
///
/// A slot further left than the section reaches clamps to its leftmost one,
/// which is what makes the goal worth remembering -- see `carry_col_cursor`.
fn col_cursor_at_slot(section: &Section, slot: usize) -> usize {
    let n   = section.columns.len();
    let lc  = section.left_count.min(n);
    let vfl = n.saturating_sub(slot);
    if vfl < lc { vfl + 1 } else if vfl == lc { 0 } else { vfl }
}

#[derive(Clone, Copy, PartialEq)]
pub enum ChoicesKind { Category, Position, InsertIn }

#[derive(Clone, Copy, PartialEq)]
pub enum TimeField { Hour, Min, Sec }

pub enum ColMode {
    Normal,
    Form {
        head_cat_idx: Option<usize>,  // None = blank; Some = index into flatten_cats
        width_buf:    String,
        width_cur:    usize,
        position:     ColPos,
        insert_in:    ColScope,
        active_field: ColFormField,
        /// True once F2 or `i` has opened the width for digits; see
        /// `ColMode::Props::editing`.
        editing:      bool,
        /// The width as F2 found it, so Esc can put it back.
        pre_edit:     Option<String>,
    },
    /// F3 Choices picker overlaid on the form.
    Choices {
        head_cat_idx:  Option<usize>,
        width_buf:     String,
        width_cur:     usize,
        position:      ColPos,
        insert_in:     ColScope,
        active_field:  ColFormField,
        picker_cursor: usize,
        picker_scroll: usize,
        kind:          ChoicesKind,
        /// True while the "Discard Category?" confirmation is shown over the picker.
        confirm_delete: bool,
    },
    Move,
    /// Alt-l / Alt-h quick-add: category picker that inserts a column immediately.
    QuickAdd {
        position:       ColPos,
        picker_cursor:  usize,
        picker_scroll:  usize,
        confirm_delete: bool,   // true when "Discard this category?" dialog is shown
    },
    Props {
        head_buf:      String,
        head_cur:      usize,
        head_scroll:   usize,
        /// True once F2 or `i` has opened the active typed setting for
        /// editing.  One flag for the box, not one per field: only one setting
        /// is active at a time, so the flag means "the active one is open".
        ///
        /// Agenda does not let a typed setting take text the moment the cursor
        /// reaches it -- EDIT opens it first -- and beeswax already gated View
        /// Properties' name and File Properties' description this way.  Here
        /// the head and the width went live on arrival, which also meant j and
        /// k typed letters into the head instead of walking the fields, the
        /// one place in the box where vi navigation did not work.
        editing:       bool,
        /// The setting's value as F2 found it, so Esc can put it back.
        ///
        /// Esc has two meanings here, as it does in Item Properties: with the
        /// text open it cancels the text, and the box stays; closed, it
        /// cancels the box.  The buffer *is* the box's copy of the setting, so
        /// cancelling the text means restoring what was in it.
        pre_edit:      Option<String>,
        /// Some while F3's category picker is overlaid on the box.
        head_pick:     Option<HeadPick>,
        /// Some while F3's Choices list for an enumerated setting is overlaid
        /// on the box.  Buffered like everything else here: the list writes
        /// into the box's own copy of the setting, and ENTER on the box is
        /// still what reaches the column.
        set_pick:      Option<SetPick>,
        /// The category F3 chose, if it chose one: the id, not the name.
        ///
        /// This box is buffered -- ENTER writes and Esc closes -- so the
        /// picker puts its answer here and lets ENTER apply it, the way the
        /// typed head waits in `head_buf`.  Writing the column on the spot
        /// would be the Item Properties bug over again, where Esc had nothing
        /// to put back.  It also tells `col_props_confirm` which of the box's
        /// two verbs to perform: a picked category re-points the column, a
        /// typed one renames the category it already points at.
        head_picked:   Option<usize>,
        width_buf:     String,
        width_cur:     usize,
        width_scroll:  usize,
        /// The `Custom` pattern, while `Display date and/or time` is on it.
        ///
        /// A typed setting like the head and the width, so it waits for F2
        /// the way they do, and keeps its own caret.
        pattern_buf:   String,
        pattern_cur:   usize,
        pattern_scroll: usize,
        format:        ColFormat,
        date_fmt:      Option<DateFmt>,
        active_field:  PropsField,
        is_date:       bool,
        /// Agenda's `Link with other sections`, "(Only for Column
        /// Properties)": whether edits to this column reach the same-headed
        /// columns in the view's other sections, and theirs reach it.
        linked:        bool,
    },
    /// F3 Calendar date picker for date-type columns.
    Calendar {
        year:  i32,
        month: u32,
        day:   u32,
        hour:  u32,
        min:   u32,
        sec:   u32,
    },
    /// F6 SetTime sub-modal opened from Calendar.
    SetTime {
        year:      i32,
        month:     u32,
        day:       u32,
        hour_buf:  String,
        min_buf:   String,
        sec_buf:   String,
        active:    TimeField,
        orig_hour: u32,
        orig_min:  u32,
        orig_sec:  u32,
    },
    /// "Remove this column from the view?" confirmation dialog.
    ConfirmRemove { yes: bool },
    /// F3 sub-category picker for standard (non-Date) columns.
    SubPick {
        col_idx:       usize,   // 0-based into the section's column list
        picker_cursor: usize,   // index into col_sub_cat_list()
        picker_scroll: usize,
    },
}

// ── Assignment Profile state ──────────────────────────────────────────────────

pub enum AssignMode {
    Normal,
    /// Assignment Profile open; `gi` is the global index into `view.items`.
    Profile {
        gi:     usize,
        cursor: usize,   // visual row index (categories + date sub-rows interleaved)
        scroll: usize,   // visual row index of the top of the window
    },
}

// ── Section Add state ─────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
pub enum SectionInsert { Below, Above }

#[derive(Clone, Copy, PartialEq)]
pub enum SectionFormField { Category, Insert }

// ── Section Properties state ──────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
pub enum SecPropsField { Head, ItemSorting, Filter }

#[derive(Clone, Copy, PartialEq)]
pub enum DateFilterField { Show, Start, End, Range }

/// The three choices on the date dialog's "Show items if they are" field.
/// `Clear` removes the date filter entirely on confirm.
#[derive(Clone, Copy, PartialEq)]
pub enum DateFilterShow { Assigned, NotAssigned, Clear }

impl DateFilterShow {
    pub fn label(self) -> &'static str {
        match self {
            Self::Assigned    => "Assigned",
            Self::NotAssigned => "Not assigned",
            Self::Clear       => "Clear filter",
        }
    }
}

pub enum FilterState {
    Closed,
    Open {
        cursor:  usize,
        scroll:  usize,
        entries: HashMap<usize, FilterOp>,  // cat_id → Include/Exclude
    },
    /// Date filter sub-dialog, layered over the picker.
    DateFilter {
        cat_id:         usize,
        show:           DateFilterShow,
        start_buf:      String,
        start_cur:      usize,
        end_buf:        String,
        end_cur:        usize,
        range:          DateFilterRange,
        active_field:   DateFilterField,
        /// True once F2 or `i` has opened Start or End for text.  Both are
        /// typed *and* listed -- F3 brings the calendar -- so the two verbs
        /// sit side by side here as they do on a Head.
        editing:        bool,
        /// The date as F2 found it, so Esc can put it back.
        pre_edit:       Option<String>,
        fmt_code:       DateFmtCode,
        /// F3 calendar over the Start/End field, as (year, month, day).
        cal:            Option<(i32, u32, u32)>,
        /// When the field last refused to be left; drives the error flash.
        err_flash:      Option<std::time::Instant>,
        /// F1 help popup over the Start/End field.
        help:           bool,
        // saved picker state to restore on Esc/confirm
        picker_cursor:  usize,
        picker_scroll:  usize,
        picker_entries: HashMap<usize, FilterOp>,
    },
}

#[derive(Clone, Copy, PartialEq)]
pub enum SortField {
    SortNewItems,
    PrimaryOn, PrimaryOrder, PrimaryNa, PrimaryCategory, PrimarySequence,
    SecondaryOn, SecondaryOrder, SecondaryNa, SecondaryCategory, SecondarySequence,
}

/// The next value in a fixed option list, wrapping at the end.  Used by every
/// Space-cycles-this-field binding.
fn next_option<T: Copy + PartialEq>(all: &[T], cur: T) -> T {
    let i = all.iter().position(|&x| x == cur).unwrap_or(0);
    all[(i + 1) % all.len()]
}

pub struct SortPicker {
    pub cursor: usize,
    pub scroll: usize,
    pub target: SortField,
}

pub enum SortState {
    Closed,
    Dialog {
        sort_new:         SortNewItems,
        primary_on:       SortOn,
        primary_order:    SortOrder,
        primary_na:       SortNa,
        primary_cat_id:   Option<usize>,
        primary_seq:      SortSeq,
        secondary_on:     SortOn,
        secondary_order:  SortOrder,
        secondary_na:     SortNa,
        secondary_cat_id: Option<usize>,
        secondary_seq:    SortSeq,
        active_field:     SortField,
        picker:           Option<SortPicker>,
    },
}

/// Which field the Print Final box is on.
#[derive(Clone, Copy, PartialEq)]
pub enum PrintField {
    What,
    Include,
    Dest,
    Width,
    File,
}

/// The printing dialogs.
///
/// The settings are edited in `Final` and copied to `print_settings` on ENTER,
/// so ESC leaves nothing behind.
pub enum PrintMode {
    Normal,
    Final {
        field:    PrintField,
        what:     crate::print::PrintWhat,
        include:  crate::print::PrintInclude,
        dest:     crate::print::PrintDest,
        width:    usize,
        /// A width being typed, digit by digit, which replaces the setting
        /// rather than editing it: the first digit starts a new number, as
        /// Agenda's numeric fields did.  `None` means the setting is what the
        /// box is showing.
        width_buf: Option<String>,
        file_buf: String,
        file_cur: usize,
        /// True once F2 or `i` has opened the file name for text.
        ///
        /// The width above is left as it is: it was built to Agenda's numeric
        /// rule, where the first digit starts a new number rather than editing
        /// the old one, and `width_buf` being None is how it says the setting
        /// is untouched.  Gating that would overturn a documented choice, so
        /// it waits for a decision rather than being changed in passing.
        file_editing: bool,
        /// The file name as F2 found it, so Esc can put it back.
        file_pre_edit: Option<String>,
    },
    /// What came of it, shown until a key is pressed.
    Done {
        message: String,
    },
}

pub enum SectionMode {
    Normal,
    AutoRemoveError,
    Add {
        cat_idx:      Option<usize>,
        insert:       SectionInsert,
        active_field: SectionFormField,
    },
    Choices {
        cat_idx:        Option<usize>,
        insert:         SectionInsert,
        active_field:   SectionFormField,
        picker_cursor:  usize,
        picker_scroll:  usize,
        confirm_delete: bool,
        /// True when the picker was opened on its own by Alt+j / Alt+k rather
        /// than from the Section Add form: choosing a category is then the
        /// whole interaction, and there is no form to show or return to.
        quick:          bool,
    },
    ConfirmRemove { yes: bool },
    Props {
        sec_idx:        usize,
        head_buf:       String,
        head_cur:       usize,
        head_scroll:    usize,
        /// True once F2 or `i` has opened the head for editing; see the
        /// column box's `editing` for why a typed setting waits to be asked.
        editing:        bool,
        /// The head as F2 found it; see the column box's `pre_edit`.
        pre_edit:       Option<String>,
        /// Some while F3's category picker is overlaid on the box.
        head_pick:      Option<HeadPick>,
        /// The category F3 chose, if it chose one.  Buffered for the same
        /// reason as the column's, and likewise choosing between the box's
        /// two verbs: re-point the section, or rename it.
        head_picked:    Option<usize>,
        active_field:   SecPropsField,
        sort_state:     SortState,
        filter_state:   FilterState,
        filter_scroll:  usize,
        filter_cursor:  usize,
    },
}

// ── Note state ────────────────────────────────────────────────────────────────

/// Identifies what the pending note operation is attached to.
#[derive(Clone)]
pub enum NoteTarget {
    Item(usize),   // global item index
    Cat(usize),    // category id
}

// ── Menu state ────────────────────────────────────────────────────────────────

/// Which panel is open and where the cursor is in it.
///
/// There is no state for "the bar itself is focused".  There was one while the
/// menus were rows of names along the top and walking the bar was the only way
/// to choose among them; now a menu is a panel hanging under its name, Left and
/// Right move from one to the next with the panel following, and ESC leaves
/// outright, as it does from every dialog.
#[derive(Clone, Copy, PartialEq)]
pub enum MenuState {
    Closed,
    Sub    { top: usize, cursor: usize },
    SubSub { top: usize, sub: usize, cursor: usize },
}

// ── Save/password state ───────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
pub enum AskChoice { Yes, No }

#[derive(Clone, Copy, PartialEq)]
pub enum FilePropsField { Description, Password, GlobalDates }

/// A row of the Global Date Settings box.
///
/// Agenda's fifteen, in its own order.  Two are doors to boxes of their own
/// and two appear only when another setting asks for them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DatesField {
    DisplayFormat, InputFormat,
    Morning, Afternoon, Evening,
    WeekBegin, WeekEnd,
    FirstQuarter, YearBegin, YearEnd,
    MonthAlone,
    /// Only on show while `MonthAlone` is `NthDay`.
    MonthDay,
    DoneAction,
    /// Only on show while `DoneAction` is not `NoAction`.
    DoneWhen,
    DoneFile,
}

/// Which setting a Choices list is open over, and where its cursor is.
#[derive(Clone, Copy)]
pub struct DatesPick { pub field: DatesField, pub cursor: usize }

/// Agenda's Global Date Settings box.
///
/// Buffered like every other box here: it edits a copy of the file's
/// settings and ENTER is what writes it back.  The display half is edited
/// through `display_sub`, which is why this carries a `DateFmt` as well.
pub struct DatesBox {
    pub globals:      crate::model::DateGlobals,
    pub display:      DateFmt,
    pub active_field: DatesField,
    pub set_pick:     Option<DatesPick>,
    /// The typed settings share one buffer: only one is ever being edited.
    pub text_buf:     String,
    pub text_cur:     usize,
    pub editing:      bool,
    pub pre_edit:     Option<String>,
    pub display_sub:  Option<DisplayFormatSub>,
    pub input_sub:    Option<InputBox>,
}

/// Agenda's Input Format box: how a typed date is read back.
pub struct InputBox {
    pub fmt:          crate::model::InputFmt,
    pub active_field: InputField,
    pub set_pick:     Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InputField { Order, Sep, Clock }

/// The Display Format box: the file's own date settings.
///
/// The same seven settings a Date column has, which is the point -- these
/// are what a column's `(Global defaults)` is measured against and what a
/// new Date column starts from.  It reuses `PropsField` and the Choices
/// tables rather than restating them, so the two boxes cannot drift.
///
/// Agenda reaches these through two boxes, Global date settings then
/// Display format, because its Global Date Settings box holds seven other
/// things: Input format, the Morning / Afternoon / Evening times, the week
/// and year boundaries, what a month alone means, and what becomes of done
/// items.  None of those are here, so the box standing between would have
/// held one row reading "press ENTER again".  When they arrive it comes
/// back and these seven move behind a Display format row of their own.
pub struct DisplayFormatSub {
    pub fmt:          DateFmt,
    pub active_field: PropsField,
    pub set_pick:     Option<SetPick>,
    pub pattern_buf:  String,
    pub pattern_cur:  usize,
    pub editing:      bool,
    pub pre_edit:     Option<String>,
}

pub struct FilePropsPasswordSub {
    pub has_current: bool,   // true when file currently has a session password
    pub cur_buf:     String, // "Current password" input (only when has_current)
    pub pw_buf:      String, // "Password" / "New password"
    pub pw2_buf:     String, // "Re-enter password"
    /// Which row is focused.
    /// has_current=false: 0=pw, 1=pw2
    /// has_current=true:  0=cur, 1=pw, 2=pw2
    pub active:      u8,
    pub error:       Option<String>,
}

pub enum SaveState {
    Idle,
    AskOnQuit { choice: AskChoice },
    FileProps {
        desc_buf:     String,
        desc_cursor:  usize,
        desc_editing: bool,
        /// The description as F2 found it, so Esc can put it back; see
        /// `ColMode::Props::pre_edit`.
        ///
        /// Esc had always restored from `self.file_description` instead, which
        /// was the same thing only while ENTER closed the box on its first
        /// press: with ENTER completing the setting and the box staying, the
        /// field can be completed more than once, and `file_description` is
        /// then the value the box opened with rather than the one F2 found.
        desc_pre_edit: Option<String>,
        active_field: FilePropsField,
        password_sub: Option<FilePropsPasswordSub>,
        /// Some while the Global Date Settings box is open over this one.
        dates_sub:    Option<DatesBox>,
    },
}

/// One entry in the depth-first flattened category list used for display/navigation.
pub struct FlatCat {
    pub depth: usize,
    pub path:  Vec<usize>,   // indices through nested children vecs
    pub id:    usize,
    pub name:  String,
    pub kind:  CategoryKind,
}

// ── Customize state ───────────────────────────────────────────────────────────

pub const CUSTOMIZE_COLOR_COUNT: usize = 18;

/// Cursor index of the first color field in the Customize dialog.
/// Cursor 0 is Color Theme; the color fields follow it.
pub const CUSTOMIZE_FIRST_COLOR: usize = 1;

/// Up/Down arrow navigation order for the Customize dialog.
/// Sequence: Color Theme → left column (top→bottom) →
///           right column (top→bottom) → wraps back to Color Theme.
pub const CUSTOMIZE_NAV_SEQ: [usize; CUSTOMIZE_FIRST_COLOR + CUSTOMIZE_COLOR_COUNT] = [
    0,
    // Left column (top → bottom), skipping blank rows
    1, 3, 5, 6, 8, 10, 12, 14, 17, 18,
    // Right column (top → bottom), skipping blank rows
    2, 4, 7, 9, 11, 13, 15, 16,
];

/// Maps (cursor - CUSTOMIZE_FIRST_COLOR) → field index for color fields.
/// Cursor 0 = Color Theme, 1..=18 = color fields in display order.
pub const CURSOR_TO_FIELD: [usize; CUSTOMIZE_COLOR_COUNT] = [
    12, // cursor 1  → view_bg
     2, // cursor 2  → selected_item_fg
    13, // cursor 3  → view_item
     3, // cursor 4  → selected_item_bg
    17, // cursor 5  → view_head_bg
    16, // cursor 6  → view_sec_head
     6, // cursor 7  → dialog_bg
    15, // cursor 8  → view_col_head
     7, // cursor 9  → dialog_item
    14, // cursor 10 → view_col_entry
     8, // cursor 11 → dialog_label
     4, // cursor 12 → view_selected_fg
     9, // cursor 13 → dialog_label_sel_fg
     5, // cursor 14 → view_selected_bg
    10, // cursor 15 → dialog_border_fg
    11, // cursor 16 → dialog_border_bg
     0, // cursor 17 → bar_fg
     1, // cursor 18 → bar_bg
];

pub const CUSTOMIZE_COLOR_LABELS: [&str; CUSTOMIZE_COLOR_COUNT] = [
    "bar_fg",            // 0
    "bar_bg",            // 1
    "selected_item_fg",  // 2
    "selected_item_bg",  // 3
    "view_selected_fg",  // 4
    "view_selected_bg",  // 5
    "dialog_bg",         // 6
    "dialog_item",       // 7
    "dialog_label",      // 8
    "dialog_label_sel",  // 9
    "dialog_border_fg",  // 10
    "dialog_border_bg",  // 11
    "view_bg",           // 12
    "view_item",         // 13
    "view_col_entry",    // 14
    "view_col_head",     // 15
    "view_sec_head",     // 16
    "view_head_bg",      // 17
];

pub enum CustomizeSubMode {
    Normal,
    SchemePicker { cursor: usize },
    EditHex { field_idx: usize, buf: String, char_cur: usize },
}

pub struct CustomizeState {
    /// 0 = Color Theme, 1..=18 = color fields (field_idx = cursor - CUSTOMIZE_FIRST_COLOR).
    pub cursor:     usize,
    pub scheme_idx: usize,    // index into ColorScheme::ALL
    pub custom:     crate::config::CustomTheme,
    pub sub_mode:   CustomizeSubMode,
    orig_theme:     crate::theme::Theme,
}

// ── Undo / Redo ───────────────────────────────────────────────────────────────

struct Snapshot {
    items:          Vec<Item>,
    categories:     Vec<Category>,
    view:           View,
    inactive_views: Vec<View>,
    view_order_idx: usize,
    cursor:         CursorPos,
    col_cursor:     usize,
    sub_row:        usize,
    next_id:        usize,
}

/// What a Category Reposition has to put back when Esc aborts it, captured
/// before its first step.
///
/// A category move cannot be walked backwards the way an item move can:
/// promote and demote are not inverses, and `sync_dynamic_sections` can add or
/// drop sections across every view and move `next_id`. The only honest revert
/// is the whole snapshot, so the mode carries one.
struct CatMoveStart {
    snap:   Snapshot,
    /// The row the walk started on. The tree restored is the tree it started
    /// from, so this is where the category is found again.
    cursor: usize,
    /// `dirty` as the mode found it. An abort changed nothing and must not
    /// leave the file looking edited, but `apply_snapshot` is undo's restore
    /// and marks it dirty.
    dirty:  bool,
}

/// Where the cursor sits in a Head field's category picker.
///
/// A Head setting is both kinds at once: Agenda lets you type a head and press
/// F3 to pick one from the list, so F2 edits the name and F3 chooses the
/// category, and neither verb displaces the other.  That is also why this
/// hangs off the Properties box instead of copying it the way `ColMode::Choices`
/// copies the form: the picker is an overlay on a box that stays open and keeps
/// every setting it already had, so there is nothing to copy and nothing to put
/// back when the picker closes.
#[derive(Clone, Copy, Debug)]
pub struct HeadPick {
    pub cursor: usize,
    pub scroll: usize,
}

/// Some while F3's Choices list for an enumerated setting is overlaid on the
/// Column Properties box.
///
/// Agenda offers a Choices list on every setting in that box -- the two-value
/// ones included, which is what an earlier note here got wrong -- so one
/// overlay serves them all and `field` says which setting it is picking for.
/// The head is the exception: it picks a category, not a value, and keeps its
/// own `HeadPick`.
#[derive(Clone, Copy)]
pub struct SetPick {
    pub field:  PropsField,
    pub cursor: usize,
}

/// Agenda's twenty date codes, in its own order, as the Choices list spells
/// them.  `Custom` is appended separately, since its label carries a pattern.
pub static DATE_CODES: [(&str, DateFmtCode); 20] = [
    ("MMDDYY",    DateFmtCode::MMDDYY),
    ("MMDDYYYY",  DateFmtCode::MMDDYYYY),
    ("DDMMYY",    DateFmtCode::DDMMYY),
    ("DDMMYYYY",  DateFmtCode::DDMMYYYY),
    ("YYMMDD",    DateFmtCode::YYMMDD),
    ("YYYYMMDD",  DateFmtCode::YYYYMMDD),
    ("YYDDMM",    DateFmtCode::YYDDMM),
    ("YYYYDDMM",  DateFmtCode::YYYYDDMM),
    ("MMMDD",     DateFmtCode::MMMDD),
    ("MMMDDYY",   DateFmtCode::MMMDDYY),
    ("MMMDDYYYY", DateFmtCode::MMMDDYYYY),
    ("DDMMM",     DateFmtCode::DDMMM),
    ("DDMMMYY",   DateFmtCode::DDMMMYY),
    ("DDMMMYYYY", DateFmtCode::DDMMMYYYY),
    ("<Day>#",    DateFmtCode::DayNumBare),
    ("Day#",      DateFmtCode::DayNum),
    ("<Week>#",   DateFmtCode::WeekNumBare),
    ("Week#",     DateFmtCode::WeekNum),
    ("Relative",  DateFmtCode::Relative),
    ("Relative#", DateFmtCode::RelativeNum),
];

/// What the box writes on the `Date format` row.
pub fn date_code_label(code: &DateFmtCode) -> String {
    DATE_CODES.iter().find(|(_, c)| c == code)
              .map_or("?".to_string(), |(l, _)| l.to_string())
}

/// Whether the column is on a pattern of its own, which takes the rest of
/// the date settings off the box.
pub fn display_is_custom(fmt: Option<&DateFmt>) -> bool {
    matches!(fmt.map(|f| &f.display), Some(DateDisplay::Custom(_)))
}

/// The pattern itself, where there is one.
pub fn custom_pattern(fmt: Option<&DateFmt>) -> Option<&str> {
    match fmt.map(|f| &f.display) {
        Some(DateDisplay::Custom(p)) => Some(p.as_str()),
        _ => None,
    }
}

/// What a new `Custom` starts from.
pub const DEFAULT_PATTERN: &str = "yyyy-MM-dd h:mm a";

/// Agenda's four display options, in its order.
pub static DISPLAYS: [(&str, DateDisplay); 4] = [
    ("Date only", DateDisplay::DateOnly),
    ("Date time", DateDisplay::DateTime),
    ("Time date", DateDisplay::TimeDate),
    ("Time only", DateDisplay::TimeOnly),
];

/// Agenda's `:` and `hm`, then beeswax's two.
pub static TIME_SEPS: [(&str, TimeSep); 4] = [
    (":",      TimeSep::Colon),
    (".",      TimeSep::Dot),
    ("hm",     TimeSep::HM),
    ("(none)", TimeSep::None),
];

/// Agenda's six date separators, then beeswax's own.  The two that are not
/// punctuation are spelt out: a row drawn as one blank character, or as none
/// at all, would be a row with nothing in it.
pub static DATE_SEPS: [(&str, DateSep); 7] = [
    ("/", DateSep::Slash),  ("-", DateSep::Hyphen), (".", DateSep::Period),
    (",", DateSep::Comma),  ("(space)", DateSep::Space), (":", DateSep::Colon),
    ("(none)", DateSep::None),
];

/// The Choices list Agenda offers for a setting, in Agenda's own order.
///
/// One table behind F3's list, the arrow keys and Space alike -- they used to
/// be written out separately, which let the arrows walk an order the list did
/// not have.  Empty where there is nothing to offer: the head picks a
/// category instead, and the width is typed.
pub fn props_choice_list(field: PropsField, fmt: Option<&DateFmt>) -> Vec<String> {
    let owned = |xs: &[(&str, &str)]| xs.iter().map(|(l, _)| l.to_string()).collect();
    match field {
        PropsField::Link     => owned(&[("Yes", ""), ("No", "")]),
        PropsField::ShowDow  => owned(&[("No", ""), ("Yes", "")]),
        PropsField::Clock    => owned(&[("24 hr", ""), ("12 hr", "")]),
        PropsField::ShowAmPm => owned(&[("Yes", ""), ("No", "")]),
        PropsField::DateSep  => DATE_SEPS.iter().map(|(l, _)| l.to_string()).collect(),
        PropsField::TimeSep  => TIME_SEPS.iter().map(|(l, _)| l.to_string()).collect(),
        PropsField::DateFmtCode => DATE_CODES.iter().map(|(l, _)| l.to_string()).collect(),
        PropsField::DateDisplay => {
            let mut v: Vec<String> = DISPLAYS.iter().map(|(l, _)| l.to_string()).collect();
            // Last, after Agenda's four, because it is not one of them.
            v.push(match custom_pattern(fmt) {
                Some(p) => format!("Custom: {p}"),
                None    => "Custom...".to_string(),
            });
            v
        }
        // Typed, not picked from a list, so no Choices to offer.
        PropsField::Head | PropsField::Width | PropsField::Format
        | PropsField::Pattern => Vec::new(),
    }
}

/// Which entry of that list the setting is on now.
pub fn props_choice_current(field: PropsField, linked: bool, fmt: Option<&DateFmt>) -> usize {
    match field {
        PropsField::Link     => if linked { 0 } else { 1 },
        PropsField::ShowDow  => fmt.map_or(0, |f| if f.show_dow  { 1 } else { 0 }),
        PropsField::ShowAmPm => fmt.map_or(0, |f| if f.show_ampm { 0 } else { 1 }),
        PropsField::Clock    => fmt.map_or(0, |f| match f.clock {
            Clock::Hr24 => 0,
            Clock::Hr12 => 1,
        }),
        PropsField::DateSep  => fmt.and_then(|f|
            DATE_SEPS.iter().position(|(_, c)| *c == f.date_sep)).unwrap_or(0),
        PropsField::DateDisplay => fmt.map_or(0, |f| match &f.display {
            DateDisplay::Custom(_) => DISPLAYS.len(),
            d => DISPLAYS.iter().position(|(_, x)| x == d).unwrap_or(0),
        }),
        PropsField::TimeSep  => fmt.and_then(|f|
            TIME_SEPS.iter().position(|(_, t)| *t == f.time_sep)).unwrap_or(0),
        PropsField::DateFmtCode => fmt.and_then(|f|
            DATE_CODES.iter().position(|(_, d)| *d == f.code)).unwrap_or(0),
        _ => 0,
    }
}

/// Put the setting on entry `idx` of its list.
pub fn props_choice_apply(field: PropsField, idx: usize,
                          linked: &mut bool, fmt: Option<&mut DateFmt>) {
    if field == PropsField::Link { *linked = idx == 0; return; }
    let Some(f) = fmt else { return };
    match field {
        PropsField::ShowDow     => f.show_dow  = idx == 1,
        PropsField::ShowAmPm    => f.show_ampm = idx == 0,
        PropsField::Clock       => f.clock = if idx == 0 { Clock::Hr24 } else { Clock::Hr12 },
        PropsField::DateSep     => if let Some((_, c)) = DATE_SEPS.get(idx) { f.date_sep = *c; },
        PropsField::TimeSep     => if let Some((_, t)) = TIME_SEPS.get(idx) { f.time_sep = *t; },
        PropsField::DateFmtCode => if let Some((_, c)) = DATE_CODES.get(idx) { f.code = *c; },
        PropsField::DateDisplay => match DISPLAYS.get(idx) {
            Some((_, d)) => f.display = d.clone(),
            // Past Agenda's four is Custom.  An existing pattern is kept, so
            // picking it again does not wipe what was typed.
            None => if !matches!(f.display, DateDisplay::Custom(_)) {
                f.display = DateDisplay::Custom(DEFAULT_PATTERN.to_string());
            },
        },
        _ => {}
    }
}

/// Step a setting one entry along its list, the arrows' and Space's job.
///
/// Wraps, as the hand-written cyclers it replaces did.
// ── The Global Date Settings box's own settings ───────────────────────────
//
// The seven behind `Display format` run off `props_choice_*`, which the
// column box shares.  These fifteen are this box's alone, so they have
// their own table, built the same way: one list drives F3, the arrows and
// Space alike.

pub const DOW_NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

pub const MONTH_ALONES: [(&str, crate::model::MonthAlone); 3] = [
    ("First day", crate::model::MonthAlone::FirstDay),
    ("Last day",  crate::model::MonthAlone::LastDay),
    ("Nth day",   crate::model::MonthAlone::NthDay),
];

pub const DONE_ACTIONS: [(&str, crate::model::DoneAction); 3] = [
    ("No action",           crate::model::DoneAction::NoAction),
    ("Discard",             crate::model::DoneAction::Discard),
    ("Export to done file", crate::model::DoneAction::Export),
];

pub const DONE_WHENS: [(&str, crate::model::DoneWhen); 3] = [
    ("Immediately",         crate::model::DoneWhen::Immediately),
    ("When file is closed", crate::model::DoneWhen::OnClose),
    ("End of day",          crate::model::DoneWhen::EndOfDay),
];

/// The label down the left of a row.
pub fn dates_label(field: DatesField) -> &'static str {
    match field {
        DatesField::DisplayFormat => "Display format:",
        DatesField::InputFormat   => "Input format:",
        DatesField::Morning       => "Morning:",
        DatesField::Afternoon     => "Afternoon:",
        DatesField::Evening       => "Evening:",
        DatesField::WeekBegin     => "Beginning of week:",
        DatesField::WeekEnd       => "End of week:",
        DatesField::FirstQuarter  => "First quarter:",
        DatesField::YearBegin     => "Beginning of year:",
        DatesField::YearEnd       => "End of year:",
        DatesField::MonthAlone    => "Month alone means:",
        DatesField::MonthDay      => "Day #:",
        DatesField::DoneAction    => "Process done items:",
        DatesField::DoneWhen      => "When:",
        DatesField::DoneFile      => "Done file:",
    }
}

/// A time of day written as Agenda writes it in this box: `9:15am`.
pub fn fmt_hour_min(t: crate::model::HourMin) -> String {
    let (h, suffix) = match t.hour {
        0            => (12, "am"),
        1..=11       => (t.hour, "am"),
        12           => (12, "pm"),
        _            => (t.hour - 12, "pm"),
    };
    format!("{h}:{:02}{suffix}", t.min)
}

/// A month and day written as Agenda's example writes it: `Jun 1`.
pub fn fmt_month_day(md: crate::model::MonthDay) -> String {
    format!("{} {}", MON_ABBR[(md.month as usize).clamp(1, 12) - 1], md.day)
}

/// What a row shows to the right of its label.
pub fn dates_value(field: DatesField, g: &crate::model::DateGlobals) -> String {
    match field {
        // Two of the rows are doors, and say so the way the password row does.
        DatesField::DisplayFormat | DatesField::InputFormat => "...".to_string(),
        DatesField::Morning      => fmt_hour_min(g.morning),
        DatesField::Afternoon    => fmt_hour_min(g.afternoon),
        DatesField::Evening      => fmt_hour_min(g.evening),
        DatesField::WeekBegin    => DOW_NAMES[(g.week_begin as usize).min(6)].to_string(),
        DatesField::WeekEnd      => DOW_NAMES[(g.week_end   as usize).min(6)].to_string(),
        DatesField::FirstQuarter => fmt_month_day(g.first_quarter),
        DatesField::YearBegin    => fmt_month_day(g.year_begin),
        DatesField::YearEnd      => fmt_month_day(g.year_end),
        DatesField::MonthAlone   => MONTH_ALONES.iter().find(|(_, v)| *v == g.month_alone)
                                        .map_or("?", |(l, _)| *l).to_string(),
        DatesField::MonthDay     => g.month_day.to_string(),
        DatesField::DoneAction   => DONE_ACTIONS.iter().find(|(_, v)| *v == g.done_action)
                                        .map_or("?", |(l, _)| *l).to_string(),
        DatesField::DoneWhen     => DONE_WHENS.iter().find(|(_, v)| *v == g.done_when)
                                        .map_or("?", |(l, _)| *l).to_string(),
        DatesField::DoneFile     => g.done_file.clone(),
    }
}

/// Whether a row is typed into rather than chosen from a list.
pub fn dates_is_typed(field: DatesField) -> bool {
    matches!(field,
             DatesField::Morning | DatesField::Afternoon | DatesField::Evening
             | DatesField::FirstQuarter | DatesField::YearBegin | DatesField::YearEnd
             | DatesField::MonthDay | DatesField::DoneFile)
}

/// Whether a row opens a box of its own.
pub fn dates_is_door(field: DatesField) -> bool {
    matches!(field, DatesField::DisplayFormat | DatesField::InputFormat)
}

pub fn dates_choice_list(field: DatesField) -> Vec<String> {
    let v: Vec<&str> = match field {
        DatesField::WeekBegin | DatesField::WeekEnd => DOW_NAMES.to_vec(),
        DatesField::MonthAlone => MONTH_ALONES.iter().map(|(l, _)| *l).collect(),
        DatesField::DoneAction => DONE_ACTIONS.iter().map(|(l, _)| *l).collect(),
        DatesField::DoneWhen   => DONE_WHENS.iter().map(|(l, _)| *l).collect(),
        _ => Vec::new(),
    };
    v.into_iter().map(str::to_string).collect()
}

pub fn dates_choice_current(field: DatesField, g: &crate::model::DateGlobals) -> usize {
    match field {
        DatesField::WeekBegin  => g.week_begin as usize,
        DatesField::WeekEnd    => g.week_end   as usize,
        DatesField::MonthAlone => MONTH_ALONES.iter().position(|(_, v)| *v == g.month_alone)
                                      .unwrap_or(0),
        DatesField::DoneAction => DONE_ACTIONS.iter().position(|(_, v)| *v == g.done_action)
                                      .unwrap_or(0),
        DatesField::DoneWhen   => DONE_WHENS.iter().position(|(_, v)| *v == g.done_when)
                                      .unwrap_or(0),
        _ => 0,
    }
}

pub fn dates_choice_apply(field: DatesField, idx: usize, g: &mut crate::model::DateGlobals) {
    match field {
        DatesField::WeekBegin  => g.week_begin = idx.min(6) as u32,
        DatesField::WeekEnd    => g.week_end   = idx.min(6) as u32,
        DatesField::MonthAlone => if let Some((_, v)) = MONTH_ALONES.get(idx) { g.month_alone = *v },
        DatesField::DoneAction => if let Some((_, v)) = DONE_ACTIONS.get(idx) { g.done_action = *v },
        DatesField::DoneWhen   => if let Some((_, v)) = DONE_WHENS.get(idx)  { g.done_when   = *v },
        _ => {}
    }
}

/// Left/Right/Space: the same list, one step along it, wrapping.
pub fn dates_choice_step(field: DatesField, forward: bool, g: &mut crate::model::DateGlobals) {
    let n = dates_choice_list(field).len();
    if n == 0 { return }
    let at = dates_choice_current(field, g);
    let to = if forward { (at + 1) % n } else { (at + n - 1) % n };
    dates_choice_apply(field, to, g);
}

/// A time typed into a settings box, which has to be the whole of the text.
///
/// `parse_time_str` is forgiving on purpose: it reads a time out of a date
/// *value*, where a tail it does not understand is someone's own wording.
/// That makes it read `9:15amX` as 9:00, the malformed minute falling back
/// to zero.  A setting is not a guess -- anything it cannot read whole it
/// leaves alone -- so this one checks the text before trusting it.
pub fn parse_time_strict(s: &str) -> Option<(u32, u32)> {
    let t = s.trim();
    let lc = t.to_ascii_lowercase();
    let core = lc.strip_suffix("pm").or_else(|| lc.strip_suffix("am"))
                 .or_else(|| lc.strip_suffix('p')).or_else(|| lc.strip_suffix('a'))
                 .unwrap_or(lc.as_str())
                 .trim_end();
    if core.is_empty() { return None }
    if !core.chars().all(|c| c.is_ascii_digit() || c == ':') { return None }
    if core.split(':').any(|part| part.is_empty() || part.parse::<u32>().is_err()) {
        return None;
    }
    let (h, m, _) = parse_time_str(t)?;
    (h < 24 && m < 60).then_some((h, m))
}

/// `Jun 1`, `jun 1`, `6/1` -- a month and a day, no year.
pub fn parse_month_day(s: &str) -> Option<crate::model::MonthDay> {
    let s = s.trim();
    let (a, b) = s.split_once(|c: char| c == ' ' || c == '/' || c == '-' || c == '.')?;
    let (a, b) = (a.trim(), b.trim());
    let month = match a.parse::<u32>() {
        Ok(n) => n,
        Err(_) => {
            let lc = a.to_ascii_lowercase();
            MON_ABBR.iter().position(|m| m.to_ascii_lowercase() == lc
                                      || lc.starts_with(&m.to_ascii_lowercase()))? as u32 + 1
        }
    };
    let day = b.parse::<u32>().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) { return None }
    Some(crate::model::MonthDay { month, day })
}

pub const NUM_ORDERS: [(&str, crate::model::NumOrder); 6] = [
    ("MDY", crate::model::NumOrder::MDY),
    ("MYD", crate::model::NumOrder::MYD),
    ("DMY", crate::model::NumOrder::DMY),
    ("DYM", crate::model::NumOrder::DYM),
    ("YDM", crate::model::NumOrder::YDM),
    ("YMD", crate::model::NumOrder::YMD),
];

/// Agenda offers five separators for typing, not the display side's seven:
/// a space or nothing between the numbers would leave them unsplittable.
pub const INPUT_SEPS: [(&str, DateSep); 5] = [
    ("/", DateSep::Slash),
    ("-", DateSep::Hyphen),
    (".", DateSep::Period),
    (",", DateSep::Comma),
    (":", DateSep::Colon),
];

pub fn input_label(field: InputField) -> &'static str {
    match field {
        InputField::Order => "Number order:",
        InputField::Sep   => "Input date separator:",
        InputField::Clock => "Input clock:",
    }
}

pub fn input_value(field: InputField, f: &crate::model::InputFmt) -> String {
    match field {
        InputField::Order => NUM_ORDERS.iter().find(|(_, v)| *v == f.order)
                                 .map_or("?", |(l, _)| *l).to_string(),
        InputField::Sep   => INPUT_SEPS.iter().find(|(_, v)| *v == f.sep)
                                 .map_or("?", |(l, _)| *l).to_string(),
        InputField::Clock => match f.clock { Clock::Hr24 => "24 hr", Clock::Hr12 => "12 hr" }
                                 .to_string(),
    }
}

pub fn input_choice_list(field: InputField) -> Vec<String> {
    match field {
        InputField::Order => NUM_ORDERS.iter().map(|(l, _)| l.to_string()).collect(),
        InputField::Sep   => INPUT_SEPS.iter().map(|(l, _)| l.to_string()).collect(),
        InputField::Clock => vec!["24 hr".to_string(), "12 hr".to_string()],
    }
}

pub fn input_choice_current(field: InputField, f: &crate::model::InputFmt) -> usize {
    match field {
        InputField::Order => NUM_ORDERS.iter().position(|(_, v)| *v == f.order).unwrap_or(0),
        InputField::Sep   => INPUT_SEPS.iter().position(|(_, v)| *v == f.sep).unwrap_or(0),
        InputField::Clock => if f.clock == Clock::Hr24 { 0 } else { 1 },
    }
}

pub fn input_choice_apply(field: InputField, idx: usize, f: &mut crate::model::InputFmt) {
    match field {
        InputField::Order => if let Some((_, v)) = NUM_ORDERS.get(idx) { f.order = *v },
        InputField::Sep   => if let Some((_, v)) = INPUT_SEPS.get(idx) { f.sep   = *v },
        InputField::Clock => f.clock = if idx == 0 { Clock::Hr24 } else { Clock::Hr12 },
    }
}

pub fn props_choice_step_pub(field: PropsField, forward: bool,
                             linked: &mut bool, fmt: Option<&mut DateFmt>) {
    props_choice_step(field, forward, linked, fmt)
}

fn props_choice_step(field: PropsField, forward: bool,
                     linked: &mut bool, fmt: Option<&mut DateFmt>) {
    let list_len = props_choice_list(field, fmt.as_deref()).len();
    if list_len == 0 { return; }
    let cur = props_choice_current(field, *linked, fmt.as_deref());
    let next = if forward { (cur + 1) % list_len }
               else       { (cur + list_len - 1) % list_len };
    props_choice_apply(field, next, linked, fmt);
}

impl HeadPick {
    /// Open on the category the box is already pointing at.
    fn at(cursor: usize) -> Self {
        Self { cursor, scroll: cursor.saturating_sub(11) }
    }

    /// Move by `delta` rows, stopping at either end of a list of `len`.
    fn step(&mut self, delta: isize, len: usize) {
        if len == 0 { return; }
        let last = len - 1;
        self.cursor = if delta < 0 {
            self.cursor.saturating_sub((-delta) as usize)
        } else {
            (self.cursor + delta as usize).min(last)
        };
        self.scroll = stored_scroll_start(self.scroll, self.cursor, 12);
    }
}

/// What Item Properties has to put back when Esc cancels it.
///
/// Agenda's dialog-box page promises that "ESC to leave the box and cancel
/// your changes" holds for every box.  This one could not keep that promise:
/// `Mode::ItemProps` carries the item index, the cursor and an optional text
/// buffer, and nothing else, so `item_props_remove` -- DEL on an assignment --
/// mutated `self.items` on the spot and Esc had nothing to put back.  The item
/// text was buffered and did cancel, which made one box keep two different
/// promises depending on which row the cursor was on.
///
/// A snapshot is the honest revert, as it is for the two Repositions below,
/// and for the same reason: an assignment carries a value and a conditional
/// flag, so putting one back is not the inverse of taking it out.
struct ItemPropsStart {
    snap:  Snapshot,
    /// `dirty` as the dialog found it.  A cancelled dialog changed nothing and
    /// must not leave the file looking edited, and `apply_snapshot` is undo's
    /// restore, which marks it dirty.
    dirty: bool,
    /// How deep the undo stack was.  Unlike a Reposition, which records its
    /// walk once at the end, DEL here pushes an undo step per removal; left in
    /// place they would be steps whose before and after are the same state,
    /// and a redo could put back a removal the user had just cancelled.
    undo_depth: usize,
    /// The save point, which `push_undo_snapshot` may have invalidated.
    save_depth: Option<usize>,
}

/// What a Column Reposition has to put back when Esc aborts it.
///
/// Narrower than `CatMoveStart` because `Snapshot` already carries `col_cursor`
/// and the whole `view`, where the Category Manager's cursor lives outside it.
/// A column walk could have been stepped backwards instead -- unlike a
/// category's, its two moves really are inverses -- but the snapshot is what
/// the "did anything actually move?" test needs anyway, so both modes use the
/// one mechanism.
struct ColMoveStart {
    snap:  Snapshot,
    dirty: bool,
}

// ── App ───────────────────────────────────────────────────────────────────────

pub struct App {
    pub screen:      AppScreen,
    // Global item pool (shared across all views)
    pub items:       Vec<Item>,
    // View
    pub view:        View,
    pub inactive_views:   Vec<View>,
    /// Index of `view` (the active view) in the combined ordered list [inactive[..voi], view, inactive[voi..]].
    pub view_order_idx:   usize,
    pub cursor:      CursorPos,
    /// Where the cursor sat before `O` anchored it one row up so that
    /// `confirm` would insert before it. `None` unless an anchored create is
    /// in progress; restored if that create is abandoned.
    pub create_origin: Option<CursorPos>,
    pub mode:        Mode,
    // CatMgr
    pub categories:  Vec<Category>,
    pub cat_state:   CatMgrState,
    /// Set for exactly as long as a Category Reposition is in flight: what Esc
    /// puts back, and the flag that tells the four restructuring verbs they are
    /// steps of one edit rather than edits of their own.
    cat_move_start:  Option<CatMoveStart>,
    item_props_start: Option<ItemPropsStart>,
    // ViewMgr
    pub vmgr_state:  ViewMgrState,
    // Column
    pub col_cursor:  usize,
    /// The column slot a row move aims for, counted from the right.
    ///
    /// Normally the cursor's own slot.  It differs only after a row move into
    /// a section too narrow to show it, which clamps `col_cursor` and leaves
    /// this alone, so moving on to a section that *can* show it restores it.
    /// Agenda does this; see `carry_col_cursor`.
    pub col_goal:    usize,
    pub col_mode:    ColMode,
    /// Set for exactly as long as a Column Reposition is in flight: what Esc
    /// puts back, and the flag that tells the two move verbs they are steps of
    /// one edit rather than edits of their own.
    col_move_start:  Option<ColMoveStart>,
    /// Which sub-row within the current multi-assignment item is highlighted (col_cursor > 0 only).
    pub sub_row:     usize,
    // Assignment Profile
    pub assign_mode: AssignMode,
    // Category search (shared across CatMgr and Assignment Profile)
    pub cat_search:  Option<String>,
    // Item search (View screen, '/' or '?' key): (buffer, cursor_char_pos, forward)
    pub item_search: Option<(String, usize, bool)>,
    // Last confirmed search query and direction (session-only, for repeat search)
    pub last_search: Option<String>,
    pub last_search_forward: bool,
    // Section
    pub sec_mode:    SectionMode,
    // Print
    pub print_mode:     PrintMode,
    /// The shape of the printed page, remembered for the session on the same
    /// terms as the Print Final settings below.
    /// The Print Final settings, remembered for the session.  Agenda kept them
    /// in the file; named print sets are the place to do that here, so until
    /// those exist these start at their defaults every run.
    pub print_settings: crate::print::PrintSettings,
    // Menu
    pub menu:        MenuState,
    /// Whether the About box is up.  It holds nothing but itself: there is no
    /// cursor in it and no field, so a bool is the whole of its state.
    pub about_open:  bool,
    // Note
    pub pending_note: Option<NoteTarget>,
    // Persistence
    pub file_path:        Option<PathBuf>,
    pub session_password: Option<String>,
    pub file_description: String,
    /// The file's date settings, from File Properties > Global date
    /// settings > Display format.  What `(Global defaults)` is about, and
    /// what a new Date column starts from.
    pub date_defaults: DateFmt,
    /// The rest of the Global Date Settings box.
    pub date_globals: crate::model::DateGlobals,
    pub dirty:            bool,
    /// Undo-stack depth at the time of the last successful save.
    /// `None` means the file has never been saved (new file) or the save point
    /// was branched away from (undo past it then new edit). When undo returns
    /// the stack to this depth, `dirty` is cleared.
    save_depth:           Option<usize>,
    pub save_state:       SaveState,
    // Misc
    pub quit:        bool,
    next_id:         usize,
    /// Wrap width (chars) of the item text column — set during render, used for line navigation.
    pub item_wrap_width:  std::cell::Cell<usize>,
    /// View body scroll offset (lines). Updated each render frame to keep cursor visible.
    pub scroll_offset:    std::cell::Cell<usize>,
    /// Absolute line index of the first line of the cursor row — set each render frame.
    pub cursor_line:      std::cell::Cell<usize>,
    /// Height of the view body in rows — set each render frame.
    pub body_height:      std::cell::Cell<usize>,
    /// Window of the open picker, published by the renderer each frame.
    pub list_view:        ListView,
    /// Map of every renderable cursor position to its (first_line, last_line) — set each render frame.
    pub line_map:         std::cell::RefCell<Vec<(CursorPos, usize, usize)>>,
    /// Pending first character of a two-key vi sequence (e.g. 'z' waiting for 'z').
    pub vi_pending:       Option<char>,
    /// Active color scheme / theme. Set from config on startup.
    pub theme:            crate::theme::Theme,
    // Undo / Redo stacks (session-length, unbounded)
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    // Tools Customize dialog (None = closed)
    pub customize_state: Option<CustomizeState>,
    // Kill buffer (Ctrl+U / Ctrl+K → Ctrl+Y yank; readline-style)
    pub kill_buffer: String,
}

// ── Lazy-scroll helpers ───────────────────────────────────────────────────────

/// Rows above the assigned list in the Item Properties dialog -- Item text,
/// Note, Note file, Statistics. The cursor runs through these and then into the
/// list, so they count towards the window a page steps by.
pub const ITEM_PROPS_FIXED_FIELDS: usize = 4;

/// What the renderer last drew for whichever scrolling list is open: how many
/// rows it can show, and the scroll offset it actually used.
///
/// The renderer is the only thing that knows the real layout, so it publishes
/// both here each frame and the movement keys read them back. That makes the
/// window correct at any terminal size and for any box layout, with no height
/// arithmetic restated outside the renderer. One pair is enough because only one
/// such list is ever open at a time.
#[derive(Default)]
pub struct ListView {
    rows:   std::cell::Cell<usize>,
    offset: std::cell::Cell<usize>,
}

impl ListView {
    /// Called by the renderer with the window it just drew.
    pub fn publish(&self, rows: usize, offset: usize) {
        self.rows.set(rows.max(1));
        self.offset.set(offset);
    }
    /// Visible rows. Never 0, so `rows() - 1` is always safe.
    pub fn rows(&self) -> usize { self.rows.get().max(1) }
    /// The offset actually on screen, which is the authoritative scroll position.
    pub fn offset(&self) -> usize { self.offset.get() }
}

/// Compute the lazy-scroll start row.
/// `stored` is the stored scroll field; `cursor` is the current cursor; `visible` is the window size.
/// This is the renderer formula: clamp stored so cursor stays visible.
/// The tallest the Select Category list gets, in rows.
///
/// Both the renderer that draws the window and `set_active_cat_cursor`, which
/// scrolls it, have to agree on this or the stored scroll ends up describing a
/// window nobody drew.
pub const SUB_PICK_ROWS: usize = 16;

pub fn stored_scroll_start(stored: usize, cursor: usize, visible: usize) -> usize {
    stored.min(cursor).max(cursor.saturating_sub(visible.saturating_sub(1)))
}

// ── Byte-offset helper ────────────────────────────────────────────────────────

fn char_to_byte(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map(|(b, _)| b).unwrap_or(s.len())
}

// ── Kill-buffer pure helpers ──────────────────────────────────────────────────

/// Kill text from start to cursor. Returns (new_buf, killed_text, new_cursor=0).
fn kb_kill_to_start(buf: &str, cursor: usize) -> (String, String, usize) {
    let bp = char_to_byte(buf, cursor);
    (buf[bp..].to_string(), buf[..bp].to_string(), 0)
}

/// Kill text from cursor to end. Returns (new_buf, killed_text, new_cursor=cursor).
fn kb_kill_to_end(buf: &str, cursor: usize) -> (String, String, usize) {
    let bp = char_to_byte(buf, cursor);
    (buf[..bp].to_string(), buf[bp..].to_string(), cursor)
}

/// Yank kill buffer at cursor. Returns (new_buf, new_cursor).
fn kb_yank(buf: &str, cursor: usize, kill: &str) -> (String, usize) {
    let bp = char_to_byte(buf, cursor);
    let new_buf = format!("{}{}{}", &buf[..bp], kill, &buf[bp..]);
    let new_cursor = cursor + kill.chars().count();
    (new_buf, new_cursor)
}

// ── Word-movement pure helpers ────────────────────────────────────────────────

/// Move cursor left past whitespace then past a word. Works on any text buffer.
pub fn buf_word_left(buf: &str, cur: usize) -> usize {
    let chars: Vec<char> = buf.chars().collect();
    let mut pos = cur;
    while pos > 0 && chars[pos - 1].is_whitespace() { pos -= 1; }
    while pos > 0 && !chars[pos - 1].is_whitespace() { pos -= 1; }
    pos
}

/// Move cursor right past a word then past whitespace. Works on any text buffer.
pub fn buf_word_right(buf: &str, cur: usize) -> usize {
    let chars: Vec<char> = buf.chars().collect();
    let len = chars.len();
    let mut pos = cur;
    while pos < len && !chars[pos].is_whitespace() { pos += 1; }
    while pos < len && chars[pos].is_whitespace() { pos += 1; }
    pos
}

// ── Word-wrap helpers (for item text cursor navigation) ───────────────────────

/// Word-wrap `text` to lines of at most `width` chars, returning `(lines, starts)`.
/// `starts[i]` is the char offset in `text` where line i begins.
fn wrap_lines_for_nav(text: &str, width: usize) -> (Vec<String>, Vec<usize>) {
    if width == 0 { return (vec![String::new()], vec![0]); }
    let chars: Vec<char> = text.chars().collect();
    let total = chars.len();
    let mut lines:  Vec<String> = Vec::new();
    let mut starts: Vec<usize>  = Vec::new();
    let mut pos = 0usize;
    while pos < total {
        if !lines.is_empty() {
            while pos < total && chars[pos] == ' ' { pos += 1; }
            if pos >= total { break; }
        }
        let line_start = pos;
        let end = (pos + width).min(total);
        let last_space = chars[pos..end].iter().rposition(|&c| c == ' ');
        let break_at = if end == total {
            end
        } else if let Some(sp) = last_space {
            pos + sp
        } else {
            end
        };
        let is_last = break_at == total;
        let line: String = {
            let s: String = chars[pos..break_at].iter().collect();
            if is_last { s } else { s.trim_end_matches(' ').to_string() }
        };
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

/// Map char cursor position in original text to `(line_idx, col_within_line)`.
fn find_wrap_cursor(starts: &[usize], lines: &[String], cursor: usize) -> (usize, usize) {
    let li = starts.partition_point(|&s| s <= cursor)
        .saturating_sub(1)
        .min(lines.len().saturating_sub(1));
    let col = cursor.saturating_sub(starts[li]).min(lines[li].chars().count());
    (li, col)
}

// ── Section item filtering ────────────────────────────────────────────────────

/// Returns global item-pool indices for the items that belong to section `sec_idx`.
///
/// A section shows items whose `values` map contains a key that is `cat_id`
/// or any descendant of `cat_id` in the category tree.
/// Items are returned in their current physical (insertion) order.
pub fn section_item_indices(items: &[Item], view: &View, sec_idx: usize, cats: &[Category]) -> Vec<usize> {
    if sec_idx >= view.sections.len() { return vec![]; }
    let sec = &view.sections[sec_idx];

    let mut parent_map = HashMap::new();
    build_cat_maps(cats, None, &mut parent_map, &mut HashMap::new());

    let cat_id = sec.cat_id;
    let mut indices: Vec<usize> = items.iter().enumerate()
        .filter(|(_, item)| item.values.keys().any(|&k| is_under_map(k, cat_id, &parent_map)))
        .map(|(i, _)| i)
        .collect();
    apply_section_filter(&mut indices, items, sec, &parent_map);
    apply_view_filter(&mut indices, items, view, &parent_map);
    let today = chrono::Local::now().date_naive();
    if let Some(df) = &sec.date_filter  { apply_date_filter(&mut indices, items, df, today); }
    if let Some(df) = &view.date_filter { apply_date_filter(&mut indices, items, df, today); }
    indices
}

/// Move a legacy view-wide column list down into the sections.
///
/// Columns belong to sections now.  A file written before that holds one list
/// in `View::columns`, which behaved exactly as a fully linked set of copies --
/// so every section gets a copy, every copy is linked, and the view's list is
/// emptied.  Past that the field is dead, and because it is emptied here the
/// migration cannot run twice over the same view.
///
/// A free function rather than only a method, because the inactive views need
/// it too and they are not reachable through `self.view`.
pub fn migrate_view_columns(view: &mut View) {
    if view.columns.is_empty() { return; }
    let lc = view.left_count.min(view.columns.len());
    for sec in &mut view.sections {
        sec.columns    = view.columns.clone();
        sec.left_count = lc;
    }
    view.columns.clear();
    view.left_count = 0;
}

/// Give any section of `view` that has no columns of its own the view's linked
/// set, taken from the first section that has one.
///
/// A section joining a view shows what the view shows, which under Agenda's
/// model means its linked columns -- an unlinked column belongs to the single
/// section it is in and does not spread.  Sections that already have columns
/// are left alone, so this can never undo an unlink or a per-section list.
///
/// A free function rather than only a method, because the inactive views need
/// it too and they are not reachable through `self.view`.
pub fn give_view_linked_cols(view: &mut View) {
    let Some(src) = view.sections.iter().find(|s| !s.columns.is_empty()) else { return };
    let lc_all     = src.left_count.min(src.columns.len());
    let columns:   Vec<Column> = src.columns.iter().filter(|c| c.linked).cloned().collect();
    let left_count = src.columns[..lc_all].iter().filter(|c| c.linked).count();
    if columns.is_empty() { return; }
    for sec in &mut view.sections {
        if sec.columns.is_empty() {
            sec.columns    = columns.clone();
            sec.left_count = left_count;
        }
    }
}

/// Like `section_item_indices` but respects `view.hide_done_items`.
/// Use this everywhere cursor positions / render need to agree on which items are visible.
pub fn visible_item_indices(items: &[Item], view: &View, sec_idx: usize, cats: &[Category]) -> Vec<usize> {
    let all = section_item_indices(items, view, sec_idx, cats);
    if !view.hide_done_items { return all; }
    let done_id = flatten_cats(cats).iter().find(|c| c.name == "Done").map(|c| c.id);
    let Some(did) = done_id else { return all; };
    all.into_iter().filter(|&gi| !items[gi].values.contains_key(&did)).collect()
}

/// Returns effective item-sort parameters for a section.
/// A section with `primary_on != None` uses its own sort settings (explicit override).
/// A section with `primary_on == None` falls back to the view-level sort defaults.
fn effective_sort(sec: &Section, view: &View)
    -> (SortNewItems, SortOn, SortOrder, SortNa, Option<usize>, SortSeq,
        SortOn, SortOrder, SortNa, Option<usize>, SortSeq)
{
    if sec.primary_on != SortOn::None {
        (sec.sort_new, sec.primary_on, sec.primary_order, sec.primary_na,
         sec.primary_cat_id, sec.primary_seq, sec.secondary_on, sec.secondary_order,
         sec.secondary_na, sec.secondary_cat_id, sec.secondary_seq)
    } else {
        (view.sort_new, view.sort_primary_on, view.sort_primary_order, view.sort_primary_na,
         view.sort_primary_cat_id, view.sort_primary_seq, view.sort_secondary_on,
         view.sort_secondary_order, view.sort_secondary_na, view.sort_secondary_cat_id,
         view.sort_secondary_seq)
    }
}

/// Like `section_item_indices` but applies the section's sort criteria.
/// Used by `apply_section_sort` to determine the desired order before
/// physically reordering items.
fn section_item_indices_sorted(items: &[Item], view: &View, sec_idx: usize, cats: &[Category]) -> Vec<usize> {
    if sec_idx >= view.sections.len() { return vec![]; }
    let sec = &view.sections[sec_idx];

    let mut parent_map = HashMap::new();
    let mut name_map   = HashMap::new();
    build_cat_maps(cats, None, &mut parent_map, &mut name_map);

    let cat_id = sec.cat_id;
    let mut indices: Vec<usize> = items.iter().enumerate()
        .filter(|(_, item)| item.values.keys().any(|&k| is_under_map(k, cat_id, &parent_map)))
        .map(|(i, _)| i)
        .collect();
    apply_section_filter(&mut indices, items, sec, &parent_map);
    apply_view_filter(&mut indices, items, view, &parent_map);
    let today = chrono::Local::now().date_naive();
    if let Some(df) = &sec.date_filter  { apply_date_filter(&mut indices, items, df, today); }
    if let Some(df) = &view.date_filter { apply_date_filter(&mut indices, items, df, today); }

    let (_, p_on, p_order, p_na, p_cat_id, p_seq, s_on, s_order, s_na, s_cat_id, s_seq)
        = effective_sort(sec, view);

    if p_on != SortOn::None {
        let flat = flatten_cats(cats);
        let flat_order: HashMap<usize, usize> = flat.iter().enumerate().map(|(i, e)| (e.id, i)).collect();

        // sort_by is stable, and that is load-bearing rather than incidental:
        // this comparator answers Equal for any pair it cannot tell apart --
        // two items both N/A on the key, or two with the same key -- so a tie
        // group comes out in physical order, which is the order Item >
        // Reposition exists to set.  A section sorted on a date category keeps
        // its unscheduled items in a block at one end, and by hand is the only
        // way that block is ever ordered.  sort_unstable_by would look like a
        // free optimisation here and would quietly scramble it.
        indices.sort_by(|&a, &b| {
            use std::cmp::Ordering;
            let na_a = item_is_na(&items[a], p_on, p_cat_id, cat_id, &parent_map);
            let na_b = item_is_na(&items[b], p_on, p_cat_id, cat_id, &parent_map);
            match (na_a, na_b) {
                (true, false) => return if p_na == SortNa::Bottom { Ordering::Greater } else { Ordering::Less },
                (false, true) => return if p_na == SortNa::Bottom { Ordering::Less } else { Ordering::Greater },
                _ => {}
            }
            let ka = item_sort_key(&items[a], p_on, p_cat_id, p_seq,
                                   cat_id, &parent_map, &name_map, &flat_order, cats);
            let kb = item_sort_key(&items[b], p_on, p_cat_id, p_seq,
                                   cat_id, &parent_map, &name_map, &flat_order, cats);
            let ord = ka.cmp(&kb);
            let ord = if p_order == SortOrder::Descending { ord.reverse() } else { ord };
            if ord != Ordering::Equal { return ord; }
            if s_on != SortOn::None {
                let na2_a = item_is_na(&items[a], s_on, s_cat_id, cat_id, &parent_map);
                let na2_b = item_is_na(&items[b], s_on, s_cat_id, cat_id, &parent_map);
                match (na2_a, na2_b) {
                    (true, false) => return if s_na == SortNa::Bottom { Ordering::Greater } else { Ordering::Less },
                    (false, true) => return if s_na == SortNa::Bottom { Ordering::Less } else { Ordering::Greater },
                    _ => {}
                }
                let sa = item_sort_key(&items[a], s_on, s_cat_id, s_seq,
                                       cat_id, &parent_map, &name_map, &flat_order, cats);
                let sb = item_sort_key(&items[b], s_on, s_cat_id, s_seq,
                                       cat_id, &parent_map, &name_map, &flat_order, cats);
                let ord2 = sa.cmp(&sb);
                if s_order == SortOrder::Descending { ord2.reverse() } else { ord2 }
            } else {
                Ordering::Equal
            }
        });
    }

    indices
}

/// Apply a section's include/exclude filter rules to a list of global indices.
fn apply_section_filter(
    indices:    &mut Vec<usize>,
    items:      &[Item],
    sec:        &Section,
    parent_map: &HashMap<usize, Option<usize>>,
) {
    if sec.filter.is_empty() { return; }
    let has_includes = sec.filter.iter().any(|f| f.op == FilterOp::Include);
    if has_includes {
        indices.retain(|&gi| {
            sec.filter.iter()
                .filter(|f| f.op == FilterOp::Include)
                .any(|f| items[gi].values.keys().any(|&k| is_under_map(k, f.cat_id, parent_map)))
        });
    }
    indices.retain(|&gi| {
        !sec.filter.iter()
            .filter(|f| f.op == FilterOp::Exclude)
            .any(|f| items[gi].values.keys().any(|&k| is_under_map(k, f.cat_id, parent_map)))
    });
}

/// Apply a view's include/exclude filter rules to a list of global indices.
fn apply_view_filter(
    indices:    &mut Vec<usize>,
    items:      &[Item],
    view:       &View,
    parent_map: &HashMap<usize, Option<usize>>,
) {
    if view.filter.is_empty() { return; }
    let has_includes = view.filter.iter().any(|f| f.op == FilterOp::Include);
    if has_includes {
        indices.retain(|&gi| {
            view.filter.iter()
                .filter(|f| f.op == FilterOp::Include)
                .any(|f| items[gi].values.keys().any(|&k| is_under_map(k, f.cat_id, parent_map)))
        });
    }
    indices.retain(|&gi| {
        !view.filter.iter()
            .filter(|f| f.op == FilterOp::Exclude)
            .any(|f| items[gi].values.keys().any(|&k| is_under_map(k, f.cat_id, parent_map)))
    });
}

fn date_filter_show_next(s: DateFilterShow) -> DateFilterShow {
    match s {
        DateFilterShow::Assigned    => DateFilterShow::NotAssigned,
        DateFilterShow::NotAssigned => DateFilterShow::Clear,
        DateFilterShow::Clear       => DateFilterShow::Assigned,
    }
}

/// Build the stored `DateFilter` from the dialog's working state.
/// Only `Clear` removes the filter; `Assigned` with no bounds is a real filter
/// meaning "show all items that have any date assigned to this category".
fn build_date_filter(
    cat_id: usize,
    show:   DateFilterShow,
    start:  Option<DateBound>,
    end:    Option<DateBound>,
    range:  DateFilterRange,
) -> Option<DateFilter> {
    match show {
        DateFilterShow::Clear       => None,
        DateFilterShow::NotAssigned =>
            Some(DateFilter { cat_id, assigned: false, start: None, end: None, range }),
        DateFilterShow::Assigned    =>
            Some(DateFilter { cat_id, assigned: true, start, end, range }),
    }
}

/// Keep a scrolling list's cursor and scroll inside the list after entries are
/// added or removed. `visible` is the number of rows the list shows at once.
fn clamp_list_cursor(cursor: &mut usize, scroll: &mut usize, count: usize, visible: usize) {
    *cursor = (*cursor).min(count.saturating_sub(1));
    *scroll = (*scroll).min(count.saturating_sub(visible)).min(*cursor);
}

/// Number of Filter entry rows in the properties dialogs.
const FILTER_VIS: usize = 2;
/// Number of Sections rows in the View Properties dialog.
const SEC_VIS: usize = 6;


/// Opening position for the filter picker: the category the Filter list cursor is
/// on. Falls back to the top when that slot has no entry. The list starts at the
/// first category, scrolling only as far as needed to bring the cursor onto the
/// last row. Scroll must be the real offset, not 0 — the movement keys carry it
/// forward, so a placeholder would make the first keypress jump the page.
fn filter_picker_start(flat: &[FlatCat], filter: &[FilterEntry], filter_cursor: usize) -> (usize, usize) {
    let cursor = filter.get(filter_cursor)
        .and_then(|e| flat.iter().position(|c| c.id == e.cat_id))
        .unwrap_or(0);
    (cursor, 0)
}

/// Same, for the Section Select picker: open on the category backing the section
/// under the Sections list cursor.
fn sec_picker_start(flat: &[FlatCat], sections: &[Section], sec_cursor: usize) -> (usize, usize) {
    let cursor = sections.get(sec_cursor)
        .and_then(|s| flat.iter().position(|c| c.id == s.cat_id))
        .unwrap_or(0);
    (cursor, 0)
}

/// The picker's +/- marker for a date category mirrors its date filter, so the
/// two are kept in step: Assigned = Include, Not assigned = Exclude, Clear = gone.
fn date_filter_op(show: DateFilterShow) -> Option<FilterOp> {
    match show {
        DateFilterShow::Assigned    => Some(FilterOp::Include),
        DateFilterShow::NotAssigned => Some(FilterOp::Exclude),
        DateFilterShow::Clear       => None,
    }
}

/// Set or remove `cat_id`'s entry in a filter list, leaving the rest untouched.
fn sync_filter_entry(filter: &mut Vec<FilterEntry>, cat_id: usize, op: Option<FilterOp>) {
    match op {
        Some(op) => match filter.iter_mut().find(|e| e.cat_id == cat_id) {
            Some(e) => e.op = op,
            None    => filter.push(FilterEntry { cat_id, op }),
        },
        None => filter.retain(|e| e.cat_id != cat_id),
    }
}

/// Same, for the filter picker's working map.
fn sync_filter_entry_map(entries: &mut HashMap<usize, FilterOp>, cat_id: usize, op: Option<FilterOp>) {
    match op {
        Some(op) => { entries.insert(cat_id, op); }
        None     => { entries.remove(&cat_id); }
    }
}

/// Only "Assigned" has lower fields, so navigation stays put for the others.
/// With no Start or End date there is no range, so "Items should be" is skipped.
fn date_filter_field_next(f: DateFilterField, show: DateFilterShow, has_bounds: bool) -> DateFilterField {
    if show != DateFilterShow::Assigned { return DateFilterField::Show; }
    match f {
        DateFilterField::Show  => DateFilterField::Start,
        DateFilterField::Start => DateFilterField::End,
        DateFilterField::End   => if has_bounds { DateFilterField::Range } else { DateFilterField::Show },
        DateFilterField::Range => DateFilterField::Show,
    }
}

fn date_filter_field_prev(f: DateFilterField, show: DateFilterShow, has_bounds: bool) -> DateFilterField {
    if show != DateFilterShow::Assigned { return DateFilterField::Show; }
    match f {
        DateFilterField::Show  => if has_bounds { DateFilterField::Range } else { DateFilterField::End },
        DateFilterField::Start => DateFilterField::Show,
        DateFilterField::End   => DateFilterField::Start,
        DateFilterField::Range => DateFilterField::End,
    }
}

/// Find the DateFmtCode used by columns in `view` for `cat_id`.
/// Falls back to MMDDYY if no matching column exists.
fn find_date_fmt_code(view: &View, cat_id: usize) -> DateFmtCode {
    view.sections.iter().flat_map(|s| s.columns.iter())
        .find(|c| c.cat_id == cat_id)
        .and_then(|c| c.date_fmt.as_ref())
        .map(|f| f.code.clone())
        .unwrap_or(DateFmtCode::MMDDYY)
}

/// Format a `DateBound` back to an editable string for the dialog fields.
fn format_date_bound(b: &DateBound) -> String {
    match b {
        DateBound::Absolute(d) => d.format("%Y-%m-%d").to_string(),
        DateBound::Today       => "today".to_string(),
        DateBound::Yesterday   => "yesterday".to_string(),
        DateBound::Tomorrow    => "tomorrow".to_string(),
        DateBound::Weekday(wd) => format!("{}", wd).to_lowercase(),
        DateBound::Offset { n, unit } => format!("{:+}{}", n, unit.suffix()),
    }
}

/// A `DateBound` as it appears in the bracket notation: absolute dates in the
/// view's date format, relative bounds as the keyword the user typed.
fn format_date_bound_display(b: &DateBound, code: &DateFmtCode) -> String {
    match b {
        // Through the column formatter, so the bracket notation follows
        // whichever of the twenty codes the column is on.  It used to spell
        // out three of them and would have shown the rest as the first.
        DateBound::Absolute(d) => {
            use chrono::Datelike;
            format_date_part(d.year(), d.month(), d.day(), code, DateSep::Slash)
        }
        _ => format_date_bound(b),
    }
}

/// One category's contribution to the bracket notation (User's Guide 11-15):
///   `Calls`                     assigned to Calls
///   `-Calls`                    not assigned to Calls
///   `When(12/26/90↔12/30/90)`   When dates within the range
///   `When(↔12/30/90)`           When dates through 12/30/90
///   `When(12/26/90↔)`           When dates from 12/26/90 on
///   `When-(today)`              When dates other than today (outside range)
fn format_filter_term(name: &str, op: FilterOp, df: Option<&DateFilter>, code: &DateFmtCode) -> String {
    let assigned = df.map_or(op == FilterOp::Include, |d| d.assigned);
    let mut out  = String::new();
    if !assigned { out.push('-'); }
    out.push_str(name);
    let Some(df) = df else { return out };
    if df.start.is_none() && df.end.is_none() { return out; }
    if df.range == DateFilterRange::Outside { out.push('-'); }
    out.push('(');
    let start = df.start.as_ref().map(|b| format_date_bound_display(b, code));
    let end   = df.end.as_ref().map(|b| format_date_bound_display(b, code));
    // A single-day range collapses: `(today)` rather than `(today<today)`.
    if start.is_some() && start == end {
        out.push_str(start.as_deref().unwrap_or(""));
    } else {
        out.push_str(start.as_deref().unwrap_or(""));
        out.push('\u{2194}');   // ↔
        out.push_str(end.as_deref().unwrap_or(""));
    }
    out.push(')');
    out
}

// ── Date Filter calendar (F3 on Start/End) ───────────────────────────────────
// These operate on the FilterState directly so the view and section dialogs can
// share one implementation.

/// Open the calendar over the active Start/End field, seeded from whatever that
/// field holds — including relative keywords, which resolve against today.
fn date_filter_cal_open(fs: &mut FilterState, input: &crate::model::InputFmt) {
    use chrono::Datelike;
    let FilterState::DateFilter { active_field, start_buf, end_buf, fmt_code, cal, .. } = fs else { return };
    let buf = match active_field {
        DateFilterField::Start => start_buf.as_str(),
        DateFilterField::End   => end_buf.as_str(),
        _ => return,   // no date to pick on the Show or Items-should-be rows
    };
    let today = chrono::Local::now().date_naive();
    let seed  = parse_date_bound(buf, fmt_code, input)
        .map(|b| resolve_date_bound(&b, today))
        .unwrap_or(today);
    *cal = Some((seed.year(), seed.month(), seed.day()));
}

fn date_filter_cal_step(fs: &mut FilterState, step: CalStep) {
    if let FilterState::DateFilter { cal: Some((y, m, d)), .. } = fs {
        cal_step(y, m, d, step);
    }
}

/// Write the picked date into the field the calendar was opened over.
fn date_filter_cal_confirm(fs: &mut FilterState) {
    let FilterState::DateFilter {
        active_field, start_buf, start_cur, end_buf, end_cur, fmt_code, cal, ..
    } = fs else { return };
    let Some((y, m, d)) = *cal else { return };
    *cal = None;
    let Some(date) = chrono::NaiveDate::from_ymd_opt(y, m, d) else { return };
    let text = format_date_bound_display(&DateBound::Absolute(date), fmt_code);
    let len  = text.chars().count();
    match active_field {
        DateFilterField::Start => { *start_buf = text; *start_cur = len; }
        DateFilterField::End   => { *end_buf   = text; *end_cur   = len; }
        _ => {}
    }
}

fn date_filter_cal_cancel(fs: &mut FilterState) {
    if let FilterState::DateFilter { cal, .. } = fs { *cal = None; }
}

/// F1 over a Start/End field: what may be typed there. No-op elsewhere.
fn date_filter_help_open(fs: &mut FilterState) {
    if let FilterState::DateFilter { active_field, help, .. } = fs {
        if matches!(active_field, DateFilterField::Start | DateFilterField::End) { *help = true; }
    }
}

fn date_filter_help_close(fs: &mut FilterState) {
    if let FilterState::DateFilter { help, .. } = fs { *help = false; }
}

/// How long the Start/End field stays inverted after a rejected exit.
pub const DATE_FILTER_FLASH: std::time::Duration = std::time::Duration::from_millis(200);

/// True when the active Start/End field holds something that can't be parsed.
/// Empty is valid — it means an open-ended bound.
fn date_filter_field_invalid(fs: &FilterState, input: &crate::model::InputFmt) -> bool {
    let FilterState::DateFilter { active_field, start_buf, end_buf, fmt_code, .. } = fs else { return false };
    let buf = match active_field {
        DateFilterField::Start => start_buf,
        DateFilterField::End   => end_buf,
        _ => return false,
    };
    !buf.trim().is_empty() && parse_date_bound(buf, fmt_code, input).is_none()
}

/// Refuse to leave a field holding an unparseable date, flashing it instead.
/// Returns true when the caller should abandon the move.
///
/// Because every exit goes through here, only the *active* field can ever be
/// invalid — which is why confirm only has to check that one.
fn date_filter_block_exit(fs: &mut FilterState, input: &crate::model::InputFmt) -> bool {
    if !date_filter_field_invalid(fs, input) { return false; }
    if let FilterState::DateFilter { err_flash, .. } = fs {
        *err_flash = Some(std::time::Instant::now());
    }
    true
}

/// Parse a user-typed date string into a `DateBound`.
/// Recognizes relative keywords (today, yesterday, tomorrow, weekday names),
/// Agenda's token dates (`t`, `t+1`, `w-2`, `m+5`, `y-1`) and absolute dates in
/// ISO or locale format.
fn parse_date_bound(s: &str, fmt_code: &DateFmtCode, input: &crate::model::InputFmt) -> Option<DateBound> {
    let lower = s.trim().to_lowercase();
    if lower.is_empty() { return None; }
    // Relative keywords come from the same table the natural-language parser uses,
    // so the two can't drift apart on aliases ("tues", "tmrw", "now", …). Anything
    // this misses falls through to numeric parsing and freezes to a fixed date.
    if let Some(b) = parse_date_offset(&lower) { return Some(b); }
    let t = &ENGLISH_TABLE;
    if nat_matches(&lower, t.today)     { return Some(DateBound::Today); }
    if nat_matches(&lower, t.yesterday) { return Some(DateBound::Yesterday); }
    if nat_matches(&lower, t.tomorrow)  { return Some(DateBound::Tomorrow); }
    if let Some(dow) = nat_weekday(&lower, t) {
        return Some(DateBound::Weekday(weekday_from_sunday_index(dow)));
    }
    // Token dates below the words, so `today` and `tuesday` keep their meaning
    // rather than being read as `t` with a tail, and above the fall-through, so
    // that `t+1` floats instead of freezing the way it did when the value
    // parser was the only thing that knew the spelling.
    if let Some(b) = parse_token_bound(&lower) { return Some(b); }
    let g = crate::model::DateGlobals { input: *input, ..Default::default() };
    let (y, mo, d, _, _, _) = parse_date_input(s.trim(), fmt_code, &g)?;
    chrono::NaiveDate::from_ymd_opt(y, mo, d).map(DateBound::Absolute)
}

/// A signed offset from today: `+7d`, `-3w`, `+1m`, `-1y`. The sign is required —
/// it is what marks the entry as relative and keeps it clear of `3 days`, which
/// resolves to a fixed date instead.
fn parse_date_offset(s: &str) -> Option<DateBound> {
    if !s.is_ascii() { return None; }
    let sign: i32 = match s.as_bytes().first()? { b'+' => 1, b'-' => -1, _ => return None };
    let body = &s[1..];
    let (digits, unit) = body.split_at(body.len().checked_sub(1)?);
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) { return None; }
    let unit = match unit {
        "d" => OffsetUnit::Days,
        "w" => OffsetUnit::Weeks,
        "m" => OffsetUnit::Months,
        "y" => OffsetUnit::Years,
        _   => return None,
    };
    Some(DateBound::Offset { n: sign * digits.parse::<i32>().ok()?, unit })
}

/// Agenda's token dates as a filter bound: `t`, `t+1`, `w-2`, `m+5`, `y-1`.
///
/// The same spellings `parse_date_token` reads in a date value, mapped onto the
/// bounds that float rather than onto a date that cannot.  `t` is `today` under
/// another name and the three offsets are the `+nd`/`+nw`/`+nm`/`+ny` forms the
/// field already took, so this stores nothing new and writes nothing new to the
/// file.  That is also why a bound round-trips to the older spelling: type `t+1`
/// and the field reads `+1d` when the dialog comes back, the way `now` already
/// reads back as `today` and `tues` as `tuesday`.
///
/// As in a value, only `t` names a date on its own.  A bare `w`, `m` or `y` is
/// not a date, which is what keeps `m` from being read as a careless `monday`.
///
/// `mb` and `me` are deliberately absent.  There is no floating bound for them
/// to map onto -- that would mean two new `DateBound` variants, and the enum is
/// serialised into the `.bwx` -- so they fall through to the value parser and
/// freeze to a fixed date, as every other unlisted spelling does.  Neither can
/// reach the offset branch by accident: `b` and `e` are not signs, so stripping
/// the anchor `m` leaves a tail that stops the parse.
///
/// Takes the already-lowered, already-trimmed string its one caller holds.
fn parse_token_bound(s: &str) -> Option<DateBound> {
    if !s.is_ascii() { return None; }
    let (anchor, rest) = ["t", "w", "m", "y"].iter()
        .find_map(|a| s.strip_prefix(*a).map(|r| (*a, r)))?;
    if rest.is_empty() {
        return (anchor == "t").then_some(DateBound::Today);
    }
    let sign: i32 = match rest.as_bytes()[0] { b'+' => 1, b'-' => -1, _ => return None };
    let digits = &rest[1..];
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) { return None; }
    let n = sign.checked_mul(digits.parse::<i32>().ok()?)?;
    let unit = match anchor {
        "t" => OffsetUnit::Days,
        "w" => OffsetUnit::Weeks,
        "m" => OffsetUnit::Months,
        _   => OffsetUnit::Years,
    };
    Some(DateBound::Offset { n, unit })
}

/// `NatLangTable::weekdays` is indexed 0 = Sunday … 6 = Saturday.
fn weekday_from_sunday_index(i: u32) -> chrono::Weekday {
    use chrono::Weekday::*;
    match i {
        0 => Sun, 1 => Mon, 2 => Tue, 3 => Wed, 4 => Thu, 5 => Fri, _ => Sat,
    }
}

/// Resolve a `DateBound` to a concrete date relative to `today`.
/// `DateBound::Weekday(wd)` gives the date of that weekday in the ISO week
/// containing `today` (Mon–Sun), which makes "Monday–Friday" a current-week window.
fn resolve_date_bound(bound: &DateBound, today: chrono::NaiveDate) -> chrono::NaiveDate {
    use chrono::Datelike;
    match bound {
        DateBound::Absolute(d) => *d,
        DateBound::Today       => today,
        DateBound::Yesterday   => today - chrono::Duration::days(1),
        DateBound::Tomorrow    => today + chrono::Duration::days(1),
        DateBound::Weekday(wd) => {
            let offset = wd.num_days_from_monday() as i64
                       - today.weekday().num_days_from_monday() as i64;
            today + chrono::Duration::days(offset)
        }
        DateBound::Offset { n, unit } => {
            let n = *n;
            match unit {
                OffsetUnit::Days   => today + chrono::Duration::days(n as i64),
                OffsetUnit::Weeks  => today + chrono::Duration::days(n as i64 * 7),
                OffsetUnit::Months => add_months_naive(today, n),
                OffsetUnit::Years  => add_months_naive(today, n.saturating_mul(12)),
            }
        }
    }
}

/// Month arithmetic on a `NaiveDate`, clamping the day into the target month
/// (31 Jan + 1m = 28/29 Feb), matching `date_add_months`.
fn add_months_naive(d: chrono::NaiveDate, n: i32) -> chrono::NaiveDate {
    use chrono::Datelike;
    let (y, m, dd) = date_add_months(d.year(), d.month(), d.day(), n);
    chrono::NaiveDate::from_ymd_opt(y, m, dd).unwrap_or(d)
}

/// Apply a date filter to the item index list.
/// Called after category filters so the two filter types compose (AND).
fn apply_date_filter(
    indices: &mut Vec<usize>,
    items:   &[Item],
    df:      &DateFilter,
    today:   chrono::NaiveDate,
) {
    let start = df.start.as_ref().map(|b| resolve_date_bound(b, today));
    let end   = df.end.as_ref().map(|b| resolve_date_bound(b, today));

    indices.retain(|&gi| {
        let item = &items[gi];
        let raw  = item.values.get(&df.cat_id);

        if !df.assigned {
            return raw.map_or(true, |s| s.is_empty());
        }

        let Some(val) = raw else { return false; };
        if val.is_empty() { return false; }

        // No bounds → keep all items that have any assigned value.
        if start.is_none() && end.is_none() { return true; }

        let Some((y, mo, d, _, _, _)) = parse_datetime(val) else { return false; };
        let Some(item_date) = chrono::NaiveDate::from_ymd_opt(y, mo, d) else { return false; };

        let in_range = match (start, end) {
            (Some(s), Some(e)) => item_date >= s && item_date <= e,
            (Some(s), None)    => item_date >= s,
            (None,    Some(e)) => item_date <= e,
            (None,    None)    => unreachable!(),
        };

        match df.range {
            DateFilterRange::Inside  => in_range,
            DateFilterRange::Outside => !in_range,
        }
    });
}

fn is_under_map(mut id: usize, target: usize, parent_map: &HashMap<usize, Option<usize>>) -> bool {
    loop {
        if id == target { return true; }
        match parent_map.get(&id) {
            Some(Some(p)) => id = *p,
            _             => return false,
        }
    }
}

/// Build a string sort key for one item under the given sort configuration.
/// All keys are strings so comparisons are uniform; numeric/date keys are
/// encoded as zero-padded or bit-pattern hex so lexicographic order is correct.
fn item_sort_key(
    item:       &Item,
    sort_on:    SortOn,
    sort_cat:   Option<usize>,
    seq:        SortSeq,
    sec_cat:    usize,
    parent_map: &HashMap<usize, Option<usize>>,
    name_map:   &HashMap<usize, String>,
    flat_order: &HashMap<usize, usize>,
    cats:       &[Category],
) -> String {
    match sort_on {
        SortOn::None => String::new(),
        SortOn::ItemText => item.text.to_lowercase(),
        SortOn::Category => {
            let target = sort_cat.unwrap_or(sec_cat);
            let Some(mid) = item.values.keys().copied()
                .find(|&k| is_under_map(k, target, parent_map))
            else { return String::new(); };
            match seq {
                SortSeq::CategoryHierarchy =>
                    format!("{:016}", flat_order.get(&mid).copied().unwrap_or(usize::MAX)),
                SortSeq::Alphabetic =>
                    name_map.get(&mid).cloned().unwrap_or_default().to_lowercase(),
                SortSeq::Numeric => {
                    let v = item.values.get(&mid).map(|s| s.as_str()).unwrap_or("");
                    let n = v.trim().parse::<f64>().unwrap_or(0.0);
                    // Encode float bits so lexicographic order == numeric order
                    let bits = n.to_bits();
                    let sortable: u64 = if n.is_sign_negative() { !bits } else { bits | (1u64 << 63) };
                    format!("{:016x}", sortable)
                }
                SortSeq::Date =>
                    // ISO-8601 value strings sort lexicographically
                    item.values.get(&mid).cloned().unwrap_or_default(),
            }
        }
        SortOn::CategoryNote => {
            let Some(mid) = item.values.keys().copied()
                .find(|&k| is_under_map(k, sec_cat, parent_map))
            else { return String::new(); };
            cat_note_for_id(cats, mid).to_lowercase()
        }
    }
}

/// Returns true if an item has no value for the given sort key (i.e., is n/a).
fn item_is_na(
    item:       &Item,
    sort_on:    SortOn,
    sort_cat:   Option<usize>,
    sec_cat:    usize,
    parent_map: &HashMap<usize, Option<usize>>,
) -> bool {
    match sort_on {
        SortOn::None | SortOn::ItemText => false,
        SortOn::Category => {
            let target = sort_cat.unwrap_or(sec_cat);
            !item.values.keys().any(|&k| is_under_map(k, target, parent_map))
        }
        SortOn::CategoryNote => {
            !item.values.keys().any(|&k| is_under_map(k, sec_cat, parent_map))
        }
    }
}

// ── Tree helpers (free functions) ─────────────────────────────────────────────

/// IDs of the three reserved system date categories (Entry, When, Done).
/// These may be renamed but must never be deleted.
pub const SYSTEM_DATE_CAT_IDS: [usize; 3] = [3, 4, 5];

/// Returns true if a category may never be deleted:
/// - top-level categories (depth 0) — only one is allowed
/// - the reserved system date categories (Entry, When, Done), identified by ID
pub fn cat_is_protected(entry: &FlatCat) -> bool {
    entry.depth == 0
        || SYSTEM_DATE_CAT_IDS.contains(&entry.id)
}

/// Returns true if `candidate_id` is equal to `descendant_id` or is an ancestor of it.
/// Uses the flat path representation: candidate is an ancestor if descendant's path starts
/// with candidate's path.
pub fn cat_is_ancestor_or_equal(flat: &[FlatCat], candidate_id: usize, descendant_id: usize) -> bool {
    if candidate_id == descendant_id { return true; }
    let cand_path = flat.iter().find(|e| e.id == candidate_id).map(|e| e.path.as_slice());
    let desc_path = flat.iter().find(|e| e.id == descendant_id).map(|e| e.path.as_slice());
    match (cand_path, desc_path) {
        (Some(cp), Some(dp)) => dp.starts_with(cp),
        _ => false,
    }
}

/// The tree's shape as undo cares about it: every category's id in tree order,
/// each with the path it sits at. Two of these being equal is what tells a
/// Reposition that went somewhere from a walk that came home again.
fn cat_shape(cats: &[Category]) -> Vec<(usize, Vec<usize>)> {
    flatten_cats(cats).into_iter().map(|e| (e.id, e.path)).collect()
}

/// A view's column layout as undo cares about it: per section, the columns in
/// order by id and where the main column sits among them.
///
/// `left_count` has to be in here because crossing the main column changes
/// only that -- the vector is left alone -- so a shape without it would call a
/// crossing no move at all.  Per section because the sections are where the
/// columns live, and two of them can differ.
fn col_shape(view: &View) -> Vec<(usize, Vec<usize>)> {
    view.sections.iter()
        .map(|s| (s.left_count, s.columns.iter().map(|c| c.id).collect()))
        .collect()
}

pub fn flatten_cats(cats: &[Category]) -> Vec<FlatCat> {
    let mut out = Vec::new();
    flatten_inner(cats, 0, &[], &mut out);
    out
}

fn flatten_inner(cats: &[Category], depth: usize, prefix: &[usize], out: &mut Vec<FlatCat>) {
    for (i, cat) in cats.iter().enumerate() {
        let mut path = prefix.to_vec();
        path.push(i);
        out.push(FlatCat { depth, path: path.clone(), id: cat.id, name: cat.name.clone(), kind: cat.kind });
        flatten_inner(&cat.children, depth + 1, &path, out);
    }
}

/// Find a category by ID anywhere in the (nested) tree.
fn find_cat_in_tree(cats: &[Category], id: usize) -> Option<&Category> {
    for cat in cats {
        if cat.id == id { return Some(cat); }
        if let Some(found) = find_cat_in_tree(&cat.children, id) { return Some(found); }
    }
    None
}

/// Recursively collect all descendant IDs (not the category itself).
fn collect_descendant_ids(cat: &Category, ids: &mut std::collections::HashSet<usize>) {
    for child in &cat.children {
        ids.insert(child.id);
        collect_descendant_ids(child, ids);
    }
}

/// Collect every cat_id that exists in the tree.
fn collect_all_cat_ids(cats: &[Category], ids: &mut std::collections::HashSet<usize>) {
    for cat in cats {
        ids.insert(cat.id);
        collect_all_cat_ids(&cat.children, ids);
    }
}

/// Compute the set of cat_ids that should be auto-managed as sections given
/// the view's `sec_subs` / `sec_all` rules against the current category tree.
fn dynamic_wanted_ids(
    sec_subs: &[usize],
    sec_all:  &[usize],
    cats:     &[Category],
) -> std::collections::HashSet<usize> {
    let mut ids = std::collections::HashSet::new();
    for &cat_id in sec_subs {
        if let Some(cat) = find_cat_in_tree(cats, cat_id) {
            collect_descendant_ids(cat, &mut ids);
        }
    }
    for &cat_id in sec_all {
        ids.insert(cat_id);
        if let Some(cat) = find_cat_in_tree(cats, cat_id) {
            collect_descendant_ids(cat, &mut ids);
        }
    }
    ids
}

/// Returns true when the category with the given id is of type Date.
pub fn cat_is_date(cats: &[Category], id: Option<usize>) -> bool {
    let Some(id) = id else { return false; };
    flatten_cats(cats).into_iter().find(|e| e.id == id)
        .map(|e| e.kind == CategoryKind::Date)
        .unwrap_or(false)
}

/// Compute the ordered list of visible SortField values for the sort dialog.
fn sort_visible_fields(
    primary_on:       SortOn,
    primary_cat_id:   Option<usize>,
    secondary_on:     SortOn,
    secondary_cat_id: Option<usize>,
    cats:             &[Category],
) -> Vec<SortField> {
    let mut f = vec![SortField::SortNewItems, SortField::PrimaryOn];
    if primary_on != SortOn::None {
        f.push(SortField::PrimaryOrder);
        f.push(SortField::PrimaryNa);
    }
    if primary_on == SortOn::Category {
        f.push(SortField::PrimaryCategory);
        // Sequence is fixed to Date for Date categories — don't show the field.
        if primary_cat_id.is_some() && !cat_is_date(cats, primary_cat_id) {
            f.push(SortField::PrimarySequence);
        }
    }
    f.push(SortField::SecondaryOn);
    if secondary_on != SortOn::None {
        f.push(SortField::SecondaryOrder);
        f.push(SortField::SecondaryNa);
    }
    if secondary_on == SortOn::Category {
        f.push(SortField::SecondaryCategory);
        if secondary_cat_id.is_some() && !cat_is_date(cats, secondary_cat_id) {
            f.push(SortField::SecondarySequence);
        }
    }
    f
}

/// Remove and return the category at `path`.
/// Swap the category at `path` with its previous (go_up=true) or next (go_up=false) sibling.
/// The entire subtree moves with the category. Returns true if a swap was performed.
fn swap_cat_in_tree(cats: &mut Vec<Category>, path: &[usize], go_up: bool) -> bool {
    match path {
        [] => false,
        [i] => {
            let i = *i;
            if go_up {
                if i == 0 { return false; }
                cats.swap(i, i - 1); true
            } else {
                if i + 1 >= cats.len() { return false; }
                cats.swap(i, i + 1); true
            }
        }
        [first, rest @ ..] => {
            if let Some(cat) = cats.get_mut(*first) {
                swap_cat_in_tree(&mut cat.children, rest, go_up)
            } else { false }
        }
    }
}

fn take_cat(cats: &mut Vec<Category>, path: &[usize]) -> Category {
    let (&head, tail) = path.split_first().expect("empty path");
    if tail.is_empty() {
        cats.remove(head)
    } else {
        take_cat(&mut cats[head].children, tail)
    }
}

/// Insert `cat` as a child of the node at `parent_path`, at position `idx`.
/// An empty `parent_path` inserts into the top-level vec.
fn insert_at(cats: &mut Vec<Category>, parent_path: &[usize], idx: usize, cat: Category) {
    if parent_path.is_empty() {
        cats.insert(idx, cat);
        return;
    }
    let (&head, tail) = parent_path.split_first().unwrap();
    if tail.is_empty() {
        cats[head].children.insert(idx, cat);
    } else {
        insert_at(&mut cats[head].children, tail, idx, cat);
    }
}

/// Number of direct children of the node at `path`.
fn children_count(cats: &[Category], path: &[usize]) -> usize {
    let (&head, tail) = path.split_first().expect("empty path");
    if tail.is_empty() {
        cats[head].children.len()
    } else {
        children_count(&cats[head].children, tail)
    }
}

fn rename_cat(cats: &mut Vec<Category>, path: &[usize], name: String) {
    let (&head, tail) = path.split_first().expect("empty path");
    if tail.is_empty() {
        cats[head].name = name;
    } else {
        rename_cat(&mut cats[head].children, tail, name);
    }
}

// ── CatProps helpers (free functions) ─────────────────────────────────────────

/// Returns the parent's name, or `"(top level)"` if found at the top level.
pub fn find_cat_parent_name(cats: &[Category], target_id: usize, parent: Option<&str>) -> Option<String> {
    for cat in cats {
        if cat.id == target_id {
            return Some(parent.unwrap_or("(top level)").to_string());
        }
        if let Some(n) = find_cat_parent_name(&cat.children, target_id, Some(&cat.name)) {
            return Some(n);
        }
    }
    None
}

fn find_cat_by_id(cats: &[Category], id: usize) -> Option<&Category> {
    for cat in cats {
        if cat.id == id { return Some(cat); }
        if let Some(c) = find_cat_by_id(&cat.children, id) { return Some(c); }
    }
    None
}

fn find_cat_by_id_mut(cats: &mut Vec<Category>, id: usize) -> Option<&mut Category> {
    for cat in cats.iter_mut() {
        if cat.id == id { return Some(cat); }
        if let Some(c) = find_cat_by_id_mut(&mut cat.children, id) { return Some(c); }
    }
    None
}

// ── Note helpers (free functions) ─────────────────────────────────────────────

fn find_cat_note(cats: &[Category], id: usize) -> Option<String> {
    for cat in cats {
        if cat.id == id { return Some(cat.note.clone()); }
        if let Some(n) = find_cat_note(&cat.children, id) { return Some(n); }
    }
    None
}

fn find_cat_note_name(cats: &[Category], id: usize) -> Option<String> {
    for cat in cats {
        if cat.id == id { return Some(cat.name.clone()); }
        if let Some(n) = find_cat_note_name(&cat.children, id) { return Some(n); }
    }
    None
}

fn set_cat_note(cats: &mut Vec<Category>, id: usize, note: String) {
    for cat in cats.iter_mut() {
        if cat.id == id { cat.note = note; return; }
        set_cat_note(&mut cat.children, id, note.clone());
    }
}

/// Return the note indicator character for a category:
/// ♬ (U+266C) if an external note_file is set (takes priority),
/// ♪ (U+266A) if an inline note is set,
/// ""  if neither.
pub fn cat_note_indicator(cats: &[Category], id: usize) -> &'static str {
    for cat in cats {
        if cat.id == id {
            if !cat.note_file.is_empty() { return "\u{266C}"; }
            if !cat.note.is_empty()      { return "\u{266A}"; }
            return "";
        }
        let ind = cat_note_indicator(&cat.children, id);
        if !ind.is_empty() { return ind; }
    }
    ""
}

/// Return the note string for the category backing `cat_id`, or empty string.
pub fn cat_note_for_id(cats: &[Category], id: usize) -> String {
    find_cat_note(cats, id).unwrap_or_default()
}

// ── Datetime helpers ──────────────────────────────────────────────────────────

/// Now, as `YYYY-MM-DD HH:MM:SS` on the local clock -- the Entry and Done stamps.
///
/// Local, like `today`, and for the same reason.  The format is unchanged: a
/// .bwx file stores a date as a bare civil string with no zone, and that is not
/// something a bug fix gets to change.
pub fn now_datetime_string() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Parse `YYYY-MM-DD HH:MM:SS`, `YYYY-MM-DD HH:MM`, or `YYYY-MM-DD`.
/// Returns `(year, month, day, hour, min, sec)` or `None` if invalid.
pub fn parse_datetime(s: &str) -> Option<(i32, u32, u32, u32, u32, u32)> {
    let s = s.trim();
    let parts: Vec<&str> = s.splitn(2, ' ').collect();
    let date_nums: Vec<&str> = parts[0].split('-').collect();
    if date_nums.len() != 3 { return None; }
    let year  = date_nums[0].parse::<i32>().ok()?;
    let month = date_nums[1].parse::<u32>().ok()?;
    let day   = date_nums[2].parse::<u32>().ok()?;
    if !(1..=12).contains(&month) { return None; }
    if !(1..=31).contains(&day)   { return None; }
    let (hour, min, sec) = if parts.len() == 2 {
        let tnums: Vec<&str> = parts[1].split(':').collect();
        let h = tnums.first().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        let m = tnums.get(1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        let s = tnums.get(2).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        if h > 23 || m > 59 || s > 59 { return None; }
        (h, m, s)
    } else {
        (0, 0, 0)
    };
    Some((year, month, day, hour, min, sec))
}

/// Parse a time string such as "2300", "11pm", "11:30pm", "23:00", "9:30".
/// Returns (hour, min, sec) or None if unparseable/out-of-range.
fn parse_time_str(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim();
    if s.is_empty() { return None; }
    let sl = s.to_ascii_lowercase();
    // Strip am/pm suffix
    let (core, is_pm, is_am) =
        if sl.ends_with("pm") { (&s[..s.len()-2], true,  false) }
        else if sl.ends_with("am") { (&s[..s.len()-2], false, true)  }
        else if sl.ends_with('p')  { (&s[..s.len()-1], true,  false) }
        else if sl.ends_with('a')  { (&s[..s.len()-1], false, true)  }
        else                       { (s,               false, false) };
    let core = core.trim();
    if core.is_empty() { return None; }
    let (hour, min, sec) = if core.contains(':') {
        let parts: Vec<&str> = core.splitn(3, ':').collect();
        let h = parts[0].trim().parse::<u32>().ok()?;
        let m = parts.get(1).and_then(|x| x.trim().parse::<u32>().ok()).unwrap_or(0);
        let s = parts.get(2).and_then(|x| x.trim().parse::<u32>().ok()).unwrap_or(0);
        (h, m, s)
    } else {
        // Pure digits: 1–2 = HH, 3 = H:MM, 4 = HH:MM
        let digits: String = core.chars().filter(|c| c.is_ascii_digit()).collect();
        match digits.len() {
            1 | 2 => (digits.parse::<u32>().ok()?, 0, 0),
            3     => (digits[..1].parse::<u32>().ok()?, digits[1..].parse::<u32>().ok()?, 0),
            4     => (digits[..2].parse::<u32>().ok()?, digits[2..].parse::<u32>().ok()?, 0),
            _     => return None,
        }
    };
    let hour = if is_pm {
        if hour == 12 { 12 } else if hour < 12 { hour + 12 } else { return None }
    } else if is_am {
        if hour == 12 { 0  } else if hour <= 12 { hour }     else { return None }
    } else { hour };
    if hour > 23 || min > 59 || sec > 59 { return None; }
    Some((hour, min, sec))
}

/// Expand a 1–2 digit year to 4 digits (< 70 → 2000+, ≥ 70 → 1900+).
fn parse_year_str(s: &str) -> Option<i32> {
    let s = s.trim();
    let y = s.parse::<i32>().ok()?;
    Some(if s.len() <= 2 { if y < 70 { 2000 + y } else { 1900 + y } } else { y })
}

// ── Date arithmetic ───────────────────────────────────────────────────────────

/// Add (or subtract, if negative) `n` days to a date.
pub fn date_add_days(mut y: i32, mut m: u32, mut d: u32, n: i32) -> (i32, u32, u32) {
    if n > 0 {
        d += n as u32;
        loop {
            let dim = days_in_month(y, m);
            if d <= dim { break; }
            d -= dim;
            m += 1;
            if m > 12 { m = 1; y += 1; }
        }
    } else if n < 0 {
        let mut rem = (-n) as u32;
        while rem >= d {
            rem -= d;
            if m == 1 { m = 12; y -= 1; } else { m -= 1; }
            d = days_in_month(y, m);
        }
        d -= rem;
    }
    (y, m, d)
}

/// Add (or subtract, if negative) `n` months, clamping the day if needed.
fn date_add_months(y: i32, m: u32, d: u32, n: i32) -> (i32, u32, u32) {
    let total  = y * 12 + (m as i32 - 1) + n;
    let new_y  = total.div_euclid(12);
    let new_m  = (total.rem_euclid(12) + 1) as u32;
    let new_d  = d.min(days_in_month(new_y, new_m));
    (new_y, new_m, new_d)
}

/// Day of week using Tomohiko Sakamoto's algorithm. Returns 0=Sun … 6=Sat.
pub fn date_dow(y: i32, m: u32, d: u32) -> u32 {
    static T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    ((y + y/4 - y/100 + y/400 + T[(m as usize) - 1] + d as i32).rem_euclid(7)) as u32
}

// ── Natural-language date parser ──────────────────────────────────────────────

/// Per-language keyword table for natural-language date recognition.
/// Swap in a different table to support other locales without changing any logic.
pub struct NatLangTable {
    pub today:        &'static [&'static str],
    pub tomorrow:     &'static [&'static str],
    pub yesterday:    &'static [&'static str],
    /// Modifier meaning "the next occurrence after today".
    pub next:         &'static [&'static str],
    /// Modifier meaning "the most recent past occurrence".
    pub last:         &'static [&'static str],
    /// Weekday name lists, index 0 = Sunday … 6 = Saturday.
    pub weekdays:     [&'static [&'static str]; 7],
    pub day_units:    &'static [&'static str],
    pub week_units:   &'static [&'static str],
    pub month_units:  &'static [&'static str],
    pub year_units:   &'static [&'static str],
}

pub const ENGLISH_TABLE: NatLangTable = NatLangTable {
    today:        &["today", "now"],
    tomorrow:     &["tomorrow", "tmrw"],
    yesterday:    &["yesterday", "yday"],
    next:         &["next"],
    last:         &["last", "prev", "previous"],
    weekdays: [
        &["sunday",    "sun"],
        &["monday",    "mon"],
        &["tuesday",   "tue", "tues"],
        &["wednesday", "wed"],
        &["thursday",  "thu", "thur", "thurs"],
        &["friday",    "fri"],
        &["saturday",  "sat"],
    ],
    day_units:    &["day",   "days",   "d"],
    week_units:   &["week",  "weeks",  "wk",  "wks"],
    month_units:  &["month", "months", "mo",  "mos"],
    year_units:   &["year",  "years",  "yr",  "yrs"],
};

fn nat_matches(s: &str, words: &[&str]) -> bool {
    words.iter().any(|&w| w == s)
}

fn nat_weekday(s: &str, table: &NatLangTable) -> Option<u32> {
    table.weekdays.iter().enumerate()
        .find(|(_, names)| nat_matches(s, names))
        .map(|(i, _)| i as u32)
}

fn nat_next_weekday(y: i32, m: u32, d: u32, target: u32, force_future: bool) -> (i32, u32, u32) {
    let delta = (target as i32 - date_dow(y, m, d) as i32).rem_euclid(7) as i32;
    // force_future ("next X"): skip the current week entirely if already on target day
    let delta = if force_future && delta == 0 { 7 } else { delta };
    date_add_days(y, m, d, delta)
}

fn nat_prev_weekday(y: i32, m: u32, d: u32, target: u32) -> (i32, u32, u32) {
    let mut delta = (date_dow(y, m, d) as i32 - target as i32).rem_euclid(7) as i32;
    if delta == 0 { delta = 7; }  // "last friday" from a Friday = the Friday before
    date_add_days(y, m, d, -delta)
}

/// Attempt to interpret `s` as a natural-language date expression.
/// Returns `None` if the string does not match any known pattern, allowing
/// the caller to fall through to numeric parsing.
pub fn parse_natural_date(
    s: &str,
    table: &NatLangTable,
) -> Option<(i32, u32, u32, u32, u32, u32)> {
    let sl = s.trim().to_ascii_lowercase();
    let sl = sl.as_str();
    let (ty, tm, td) = today();

    // ── Single-keyword matches ────────────────────────────────────────────────
    if nat_matches(sl, table.today) {
        return Some((ty, tm, td, 0, 0, 0));
    }
    if nat_matches(sl, table.tomorrow) {
        let (y, m, d) = date_add_days(ty, tm, td, 1);
        return Some((y, m, d, 0, 0, 0));
    }
    if nat_matches(sl, table.yesterday) {
        let (y, m, d) = date_add_days(ty, tm, td, -1);
        return Some((y, m, d, 0, 0, 0));
    }
    // Plain weekday name → next occurrence, including today
    if let Some(dow) = nat_weekday(sl, table) {
        let (y, m, d) = nat_next_weekday(ty, tm, td, dow, false);
        return Some((y, m, d, 0, 0, 0));
    }

    // ── Two-token patterns ────────────────────────────────────────────────────
    let tokens: Vec<&str> = sl.splitn(3, ' ')
        .map(str::trim).filter(|t| !t.is_empty()).collect();

    if tokens.len() >= 2 {
        // "next <weekday>"
        if nat_matches(tokens[0], table.next) {
            if let Some(dow) = nat_weekday(tokens[1], table) {
                let (y, m, d) = nat_next_weekday(ty, tm, td, dow, true);
                return Some((y, m, d, 0, 0, 0));
            }
        }
        // "last <weekday>" / "prev <weekday>"
        if nat_matches(tokens[0], table.last) {
            if let Some(dow) = nat_weekday(tokens[1], table) {
                let (y, m, d) = nat_prev_weekday(ty, tm, td, dow);
                return Some((y, m, d, 0, 0, 0));
            }
        }
        // "<N> <unit>"  — N may be negative for "in the past"
        // Also accept "a"/"an" as 1.
        let n: Option<i32> = match tokens[0] {
            "a" | "an" => Some(1),
            t          => t.parse::<i32>().ok(),
        };
        if let Some(n) = n {
            let unit = tokens[1];
            if nat_matches(unit, table.day_units) {
                let (y, m, d) = date_add_days(ty, tm, td, n);
                return Some((y, m, d, 0, 0, 0));
            }
            if nat_matches(unit, table.week_units) {
                let (y, m, d) = date_add_days(ty, tm, td, n * 7);
                return Some((y, m, d, 0, 0, 0));
            }
            if nat_matches(unit, table.month_units) {
                let (y, m, d) = date_add_months(ty, tm, td, n);
                return Some((y, m, d, 0, 0, 0));
            }
            if nat_matches(unit, table.year_units) {
                let (y, m, d) = date_add_months(ty, tm, td, n * 12);
                return Some((y, m, d, 0, 0, 0));
            }
        }
    }

    None
}

/// Parse a date string that uses `/`, `.`, or `-` as a separator.
/// Uses `fmt_code` to determine MM/DD vs DD/MM field order.
/// Read the numbers of a typed date, in the order the file says they come.
///
/// The order used to be guessed from the *display* code, and only `DDMMYY`
/// of the twenty was read day-first -- so a file showing `DDMMYYYY` or
/// `YYYYMMDD` still had to be typed into month-first.  Agenda keeps the two
/// apart, in Input Format, and so does this now: how a date is written down
/// and how it is read back are different questions.
fn parse_date_fields(s: &str, input: &crate::model::InputFmt, default_year: i32)
    -> Option<(i32, u32, u32)>
{
    // The file's own separator first, then the others, so a file set to one
    // still reads a date typed with another rather than refusing it.
    let want = input.sep.as_str().chars().next();
    let sep = want.filter(|c| s.contains(*c))
                  .or_else(|| ['/', '.', '-', ','].into_iter().find(|c| s.contains(*c)))?;
    let parts: Vec<&str> = s.splitn(3, sep).collect();
    let (mi, di, yi) = input.order.slots();
    let num = |i: usize| -> Option<u32> { parts.get(i)?.trim().parse::<u32>().ok() };
    let (month, day, year) = match parts.len() {
        // Two numbers: the year is missing, so the two that are there are
        // whichever of month and day come first in the order.
        2 => {
            let (first, second) = (num(0)?, num(1)?);
            let (m, d) = if mi < di { (first, second) } else { (second, first) };
            (m, d, default_year)
        }
        3 => (num(mi)?, num(di)?, parse_year_str(parts.get(yi)?)?),
        _ => return None,
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) { return None; }
    Some((year, month, day))
}

/// Smart date/time input parser.
///
/// Accepts full ISO (`YYYY-MM-DD HH:MM:SS`), partial dates (`M/D`, `M/D/YY`),
/// pure times (`HHMM`, `NNpm`, `HH:MM`), and combinations (`4/2 11pm`).
/// `fmt_code` controls MM/DD vs DD/MM ordering for two-field date inputs.
/// A token date: an anchor letter and an optional signed offset.
///
/// | token | means | `t+1` from Sun 27 Dec 2026 |
/// |---|---|---|
/// | `t`  | today, offset in days   | `t+1` 28 Dec, `t-7` 20 Dec |
/// | `w`  | offset in weeks         | `w+2` 10 Jan, `w-1` 20 Dec |
/// | `m`  | offset in months        | `m+5` 27 May, `m-3` 27 Sep |
/// | `y`  | offset in years         | `y+1` 2027, `y-1` 2025 |
/// | `mb` | 1st of the month        | `mb` 1 Dec, `mb+1` 1 Jan |
/// | `me` | last day of the month   | `me` 31 Dec, `me-1` 30 Nov |
///
/// `t`, `mb` and `me` may stand alone; `w`, `m` and `y` must carry an offset,
/// there being no reason to write `w` for today when `t` says it, and four
/// spellings of one date being worse than one.  The sign is required -- `t7`
/// is not an offset -- which keeps these clear of a bare `7`, still a time.
///
/// `mb` and `me` step whole months from the first of this one, so neither
/// inherits `date_add_months`' day-clamping: `mb+1` from 31 January is 1
/// February, not the 28th walked back to the 1st.
///
/// This has to be read before the separator heuristics in `parse_date_input`,
/// which would take the digits of `t-7` for a time and answer 07:00 -- the
/// same silent misreading `+7d` still gets there.
fn parse_date_token(s: &str) -> Option<(i32, u32, u32)> {
    if !s.is_ascii() { return None; }
    let s = s.trim().to_ascii_lowercase();
    // Longest anchor first, or `mb` matches `m` and leaves `b` for the offset.
    let (anchor, rest) = ["mb", "me", "t", "w", "m", "y"].iter()
        .find_map(|a| s.strip_prefix(*a).map(|r| (*a, r)))?;
    let n: i32 = if rest.is_empty() {
        if matches!(anchor, "w" | "m" | "y") { return None; }
        0
    } else {
        let sign: i32 = match rest.as_bytes()[0] { b'+' => 1, b'-' => -1, _ => return None };
        let digits = &rest[1..];
        if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) { return None; }
        sign.checked_mul(digits.parse::<i32>().ok()?)?
    };
    let (y, m, d) = today();
    Some(match anchor {
        "t"  => date_add_days(y, m, d, n),
        "w"  => date_add_days(y, m, d, n.checked_mul(7)?),
        "m"  => date_add_months(y, m, d, n),
        "y"  => date_add_months(y, m, d, n.checked_mul(12)?),
        "mb" => { let (yy, mm, _) = date_add_months(y, m, 1, n); (yy, mm, 1) }
        "me" => { let (yy, mm, _) = date_add_months(y, m, 1, n);
                  (yy, mm, days_in_month(yy, mm)) }
        _    => return None,
    })
}

pub fn parse_date_input(s: &str, fmt_code: &DateFmtCode,
                        g: &crate::model::DateGlobals)
    -> Option<(i32, u32, u32, u32, u32, u32)>
{
    let _ = fmt_code;
    // `morning`, `afternoon`, `evening` -- the words resolve to the times
    // the file says they mean, on today unless a date comes with them.
    {
        let lower = s.trim().to_ascii_lowercase();
        let (dpart, wpart) = match lower.rsplit_once(' ') {
            Some((d, w)) => (Some(d.trim().to_string()), w.to_string()),
            None         => (None, lower.clone()),
        };
        let word_time = match wpart.as_str() {
            "morning"   => Some(g.morning),
            "afternoon" => Some(g.afternoon),
            "evening"   => Some(g.evening),
            _ => None,
        };
        if let Some(t) = word_time {
            let (y, mo, d) = match dpart {
                // `3/4 evening` dates the word; a bare word means today.
                Some(ref dp) if !dp.is_empty() =>
                    parse_date_input(dp, fmt_code, g).map(|(y, mo, d, ..)| (y, mo, d))?,
                _ => today(),
            };
            return Some((y, mo, d, t.hour, t.min, 0));
        }
    }
    // A month on its own means the day of it the file says it means.
    {
        let lower = s.trim().to_ascii_lowercase();
        if let Some(mi) = MON_ABBR.iter().position(|m| {
            let m = m.to_ascii_lowercase();
            lower == m || (lower.len() > 3 && lower.starts_with(&m))
        }) {
            use crate::model::MonthAlone;
            let (ty, _, _) = today();
            let month = mi as u32 + 1;
            let day = match g.month_alone {
                MonthAlone::FirstDay => 1,
                MonthAlone::LastDay  => days_in_month(ty, month),
                MonthAlone::NthDay   => g.month_day.min(days_in_month(ty, month)),
            };
            return Some((ty, month, day, 0, 0, 0));
        }
    }
    let s = s.trim();
    if s.is_empty() { return None; }
    // Full ISO datetime/date takes priority
    if let Some(r) = parse_datetime(s) { return Some(r); }
    // Natural-language expressions ("tomorrow", "next friday", "2 weeks", …)
    if let Some(r) = parse_natural_date(s, &ENGLISH_TABLE) { return Some(r); }
    // Token dates (`t+1`, `w-2`, `mb`, `me-1`), which take a time after them
    // the way a written date does.  Below the natural-language table so the
    // words keep their meaning, and above everything else so that the digits
    // of `t-7` are not read as an hour.
    {
        let (dpart, tpart) = match s.find(' ') {
            Some(p) => (s[..p].trim(), Some(s[p..].trim())),
            None    => (s, None),
        };
        if let Some((y, mo, d)) = parse_date_token(dpart) {
            let (h, mi, sec) = tpart.and_then(parse_time_str).unwrap_or((0, 0, 0));
            return Some((y, mo, d, h, mi, sec));
        }
    }
    let (today_y, today_m, today_d) = today();
    // Split on first space → potential "date time" pair
    let (date_part, time_part) = match s.find(' ') {
        Some(pos) => { let (d, t) = s.split_at(pos); (d.trim(), Some(t.trim())) }
        None      => (s, None),
    };
    let has_slash_dot = date_part.contains('/') || date_part.contains('.');
    let has_dash      = date_part.contains('-');
    if !has_slash_dot && !has_dash && time_part.is_none() {
        // No date separators → treat entirely as a time, use today's date
        let (h, m, sec) = parse_time_str(date_part)?;
        return Some((today_y, today_m, today_d, h, m, sec));
    }
    if !has_slash_dot && has_dash && time_part.is_none() {
        // Dash-only: try as M-D date
        if let Some((y, mo, d)) = parse_date_fields(date_part, &g.input, today_y) {
            return Some((y, mo, d, 0, 0, 0));
        }
        // Fall back to treating it as a time
        let (h, m, sec) = parse_time_str(date_part)?;
        return Some((today_y, today_m, today_d, h, m, sec));
    }
    // Slash or dot → definite date part
    let (year, month, day) = parse_date_fields(date_part, &g.input, today_y)?;
    let (h, m, sec) = time_part.and_then(parse_time_str).unwrap_or((0, 0, 0));
    Some((year, month, day, h, m, sec))
}

/// Format a stored `YYYY-MM-DD HH:MM:SS` string according to a `DateFmt`.
/// Returns `stored.to_string()` if the value cannot be parsed.
pub fn format_date_value(stored: &str, fmt: &DateFmt) -> String {
    let Some((year, month, day, hour, min, _sec)) = parse_datetime(stored) else {
        return stored.to_string();
    };
    // A pattern says the whole cell, so none of the assembly below applies
    // to it: not the separators, not the clock, not the day of week.  That
    // is the point of the setting, and why it sits on `Display date and/or
    // time` rather than under `Date format`.
    if let DateDisplay::Custom(pat) = &fmt.display {
        return format_custom(year, month, day, hour, min, pat);
    }
    let date_str = format_date_part(year, month, day, &fmt.code, fmt.date_sep);
    let time_str = format_time_part(hour, min, fmt);
    let body = match fmt.display {
        DateDisplay::DateOnly => date_str,
        DateDisplay::TimeOnly => time_str,
        DateDisplay::DateTime => format!("{} {}", date_str, time_str),
        // Agenda's `Time Date`...12:15pm 11/30/90, which beeswax could not
        // say at all while DateDisplay had three variants.
        DateDisplay::TimeDate => format!("{} {}", time_str, date_str),
        // Returned above, before any of this was assembled.
        DateDisplay::Custom(_) => unreachable!("a pattern is rendered on its own"),
    };
    if fmt.show_dow && !matches!(fmt.display, DateDisplay::TimeOnly) {
        format!("{} {}", DOW_ABBR[date_dow(year, month, day) as usize], body)
    } else {
        body
    }
}

static DOW_ABBR: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
static MON_ABBR: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun",
                               "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The day of the year, 1 for 1 January.
pub fn day_of_year(year: i32, month: u32, day: u32) -> u32 {
    (1..month).map(|m| days_in_month(year, m)).sum::<u32>() + day
}

/// The week of the year as Agenda counts it: whole weeks elapsed.
///
/// The help file's one worked example is 30 Nov 1990, day 334, `Week 47`.
/// 334 / 7 is 47 and (334 - 1) / 7 + 1 is 48, so Agenda is counting complete
/// weeks rather than numbering them -- which means the first six days of
/// January come out as week 0.  That falls out of the only example there is;
/// it is worth checking against the real program.
pub fn week_of_year(year: i32, month: u32, day: u32) -> u32 {
    day_of_year(year, month, day) / 7
}

/// How the date half is written, for one of the twenty codes or a pattern.
pub fn format_date_part(year: i32, month: u32, day: u32,
                        code: &DateFmtCode, sep: DateSep) -> String {
    let yy  = year.rem_euclid(100);
    let mon = MON_ABBR[(month as usize).clamp(1, 12) - 1];
    let ds  = sep.as_str();
    let three = |a: String, b: String, c: String| format!("{a}{ds}{b}{ds}{c}");
    match code {
        DateFmtCode::MMDDYY    => three(format!("{month:02}"), format!("{day:02}"), format!("{yy:02}")),
        DateFmtCode::MMDDYYYY  => three(format!("{month:02}"), format!("{day:02}"), format!("{year:04}")),
        DateFmtCode::DDMMYY    => three(format!("{day:02}"), format!("{month:02}"), format!("{yy:02}")),
        DateFmtCode::DDMMYYYY  => three(format!("{day:02}"), format!("{month:02}"), format!("{year:04}")),
        DateFmtCode::YYMMDD    => three(format!("{yy:02}"), format!("{month:02}"), format!("{day:02}")),
        DateFmtCode::YYYYMMDD  => three(format!("{year:04}"), format!("{month:02}"), format!("{day:02}")),
        DateFmtCode::YYDDMM    => three(format!("{yy:02}"), format!("{day:02}"), format!("{month:02}")),
        DateFmtCode::YYYYDDMM  => three(format!("{year:04}"), format!("{day:02}"), format!("{month:02}")),
        DateFmtCode::MMMDD     => format!("{mon}{ds}{day:02}"),
        DateFmtCode::MMMDDYY   => three(mon.to_string(), format!("{day:02}"), format!("{yy:02}")),
        DateFmtCode::MMMDDYYYY => three(mon.to_string(), format!("{day:02}"), format!("{year:04}")),
        DateFmtCode::DDMMM     => format!("{day:02}{ds}{mon}"),
        DateFmtCode::DDMMMYY   => three(format!("{day:02}"), mon.to_string(), format!("{yy:02}")),
        DateFmtCode::DDMMMYYYY => three(format!("{day:02}"), mon.to_string(), format!("{year:04}")),
        DateFmtCode::DayNumBare  => format!("{}", day_of_year(year, month, day)),
        DateFmtCode::DayNum      => format!("Day {}", day_of_year(year, month, day)),
        DateFmtCode::WeekNumBare => format!("{}", week_of_year(year, month, day)),
        DateFmtCode::WeekNum     => format!("Week {}", week_of_year(year, month, day)),
        DateFmtCode::Relative    => format_relative(year, month, day, false),
        DateFmtCode::RelativeNum => format_relative(year, month, day, true),
    }
}

/// A date told against today, bare (`7 days`) or in words (`next Fri`).
///
/// Agenda's examples are `Relative`...next Fri and `Relative#`...7 days, so
/// the numbered form counts days and the worded one names the day.
pub fn format_relative(year: i32, month: u32, day: u32, numbered: bool) -> String {
    use chrono::NaiveDate;
    let (ty, tm, td) = today();
    let (Some(then), Some(now)) = (NaiveDate::from_ymd_opt(year, month, day),
                                   NaiveDate::from_ymd_opt(ty, tm, td))
    else {
        return format!("{month:02}/{day:02}/{:02}", year.rem_euclid(100));
    };
    let diff = (then - now).num_days();
    if numbered {
        return match diff {
            0 => "today".to_string(),
            d if d > 0 => format!("{d} day{}", if d == 1 { "" } else { "s" }),
            d => format!("{} day{} ago", -d, if d == -1 { "" } else { "s" }),
        };
    }
    let dow = DOW_ABBR[date_dow(year, month, day) as usize];
    match diff {
        0            => "today".to_string(),
        1            => "tomorrow".to_string(),
        -1           => "yesterday".to_string(),
        2..=7        => format!("next {dow}"),
        -7..=-2      => format!("last {dow}"),
        // Past a week either way the day name stops locating it, so fall
        // back to a date rather than saying "next Fri" about next year.
        d if d > 0   => format!("in {d} days"),
        d            => format!("{} days ago", -d),
    }
}

/// beeswax's own pattern, for what Agenda's settings cannot say.
///
/// The spelling is Unicode CLDR's, which is what Java, ICU and JavaScript's
/// `Intl` all use, so it is the one most people have already met:
///
/// | | | | |
/// |---|---|---|---|
/// | `yyyy` `yy` | year | `HH` `H` | hour, 0-23 |
/// | `MMM` `MM` `M` | month, as `Nov` / `11` / `11` | `hh` `h` | hour, 1-12 |
/// | `dd` `d` | day of the month | `mm` `m` | minute |
/// | `EEE` | day of the week, `Fri` | `ss` `s` | second |
/// | `D` | day of the year | `a` `A` | `am` / `AM` |
/// | `w` | week of the year | | |
///
/// Case matters, and that is the point: `MM` is the month and `mm` the
/// minute.  Spreadsheet formats spell both `mm` and tell them apart by what
/// precedes them, which is the one thing about that syntax worth not
/// copying.  Text in single quotes is kept as it stands, `''` is a literal
/// quote, and anything else passes through.  Longer tokens are matched
/// first, so `MMM` never reads as `MM` and a stray `M`.
pub fn format_custom(year: i32, month: u32, day: u32,
                     hour: u32, min: u32, pat: &str) -> String {
    let h12 = if hour % 12 == 0 { 12 } else { hour % 12 };
    let mon = MON_ABBR[(month as usize).clamp(1, 12) - 1];
    let dow = DOW_ABBR[date_dow(year, month, day) as usize];
    let out_for = |tok: &str| -> Option<String> { Some(match tok {
        "yyyy" => format!("{year:04}"),
        "yy"   => format!("{:02}", year.rem_euclid(100)),
        "MMM"  => mon.to_string(),
        "MM"   => format!("{month:02}"),
        "M"    => format!("{month}"),
        "dd"   => format!("{day:02}"),
        "d"    => format!("{day}"),
        "EEE"  => dow.to_string(),
        "D"    => format!("{}", day_of_year(year, month, day)),
        "w"    => format!("{}", week_of_year(year, month, day)),
        "HH"   => format!("{hour:02}"),
        "H"    => format!("{hour}"),
        "hh"   => format!("{h12:02}"),
        "h"    => format!("{h12}"),
        "mm"   => format!("{min:02}"),
        "m"    => format!("{min}"),
        // Seconds are not kept on a stored value, so they are always nought
        // rather than silently showing the minute again.
        "ss"   => "00".to_string(),
        "s"    => "0".to_string(),
        "a"    => (if hour < 12 { "am" } else { "pm" }).to_string(),
        "A"    => (if hour < 12 { "AM" } else { "PM" }).to_string(),
        _      => return None,
    })};

    const TOKENS: [&str; 20] = ["yyyy", "yy", "MMM", "MM", "M", "dd", "d", "EEE",
                                "D", "w", "HH", "H", "hh", "h", "mm", "m",
                                "ss", "s", "a", "A"];
    let cs: Vec<char> = pat.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '\'' {
            i += 1;
            // '' inside a quoted run, or on its own, is one literal quote.
            if i < cs.len() && cs[i] == '\'' { out.push('\''); i += 1; continue; }
            while i < cs.len() && cs[i] != '\'' { out.push(cs[i]); i += 1; }
            i += 1;
            continue;
        }
        let rest: String = cs[i..].iter().collect();
        match TOKENS.iter().find(|t| rest.starts_with(**t)) {
            Some(t) => { out.push_str(&out_for(t).unwrap_or_default()); i += t.chars().count(); }
            None    => { out.push(cs[i]); i += 1; }
        }
    }
    out
}

/// How the time half is written.
fn format_time_part(hour: u32, min: u32, fmt: &DateFmt) -> String {
    let (h, suffix) = match fmt.clock {
        Clock::Hr24 => (format!("{hour:02}"), ""),
        Clock::Hr12 => {
            let h12 = if hour == 0 { 12 } else if hour > 12 { hour - 12 } else { hour };
            (format!("{h12}"), if !fmt.show_ampm { "" }
                               else if hour < 12 { "am" } else { "pm" })
        }
    };
    match fmt.time_sep {
        TimeSep::Colon => format!("{h}:{min:02}{suffix}"),
        TimeSep::Dot   => format!("{h}.{min:02}{suffix}"),
        TimeSep::None  => format!("{h}{min:02}{suffix}"),
        // Agenda's `hm`...1h30m.  This one takes a space before am/pm, where
        // the others run straight on: `5h29m pm`, not `5h29mpm`, which is
        // what composing them literally gave and read as one word.
        TimeSep::HM if suffix.is_empty() => format!("{h}h{min:02}m"),
        TimeSep::HM    => format!("{h}h{min:02}m {suffix}"),
    }
}

/// Build id→parent and id→name lookup maps from the category tree.
fn build_cat_maps(
    cats:       &[Category],
    parent:     Option<usize>,
    parent_map: &mut std::collections::HashMap<usize, Option<usize>>,
    name_map:   &mut std::collections::HashMap<usize, String>,
) {
    for cat in cats {
        parent_map.insert(cat.id, parent);
        name_map.insert(cat.id, cat.name.clone());
        build_cat_maps(&cat.children, Some(cat.id), parent_map, name_map);
    }
}

/// Compute the display string for a standard-format column cell.
/// For Date columns use `format_date_value` instead.
pub fn col_display_value(
    item_values: &std::collections::HashMap<usize, String>,
    col_cat_id:  usize,
    col_format:  ColFormat,
    cats:        &[Category],
) -> String {
    let mut parent_map = std::collections::HashMap::new();
    let mut name_map   = std::collections::HashMap::new();
    build_cat_maps(cats, None, &mut parent_map, &mut name_map);

    // Check whether a cat_id is at or under the column head
    let is_at_or_under = |mut id: usize| -> bool {
        loop {
            if id == col_cat_id { return true; }
            match parent_map.get(&id) {
                Some(Some(p)) => id = *p,
                _             => return false,
            }
        }
    };

    // Collect assigned cat_ids that are under the column head
    let matches: Vec<usize> = item_values.keys().copied()
        .filter(|&id| is_at_or_under(id))
        .collect();

    if matches.is_empty() {
        return match col_format {
            ColFormat::YesNo => "N".to_string(),
            _                => String::new(),
        };
    }

    match col_format {
        ColFormat::NameOnly => matches.iter()
            .filter_map(|&id| name_map.get(&id).cloned())
            .collect::<Vec<_>>().join(" "),

        ColFormat::ParentCategory => matches.iter().map(|&id| {
            let name   = name_map.get(&id).cloned().unwrap_or_default();
            let parent = parent_map.get(&id).and_then(|p| *p);
            match parent.filter(|&p| p != col_cat_id) {
                Some(pid) => {
                    let pname = name_map.get(&pid).cloned().unwrap_or_default();
                    format!("{}:{}", pname, name)
                }
                _ => name,
            }
        }).collect::<Vec<_>>().join(" "),

        ColFormat::Ancestor => {
            let mut seen   = std::collections::HashSet::new();
            let mut result = Vec::new();
            for &id in &matches {
                if id == col_cat_id { continue; }
                // Walk up to find the immediate child of col_cat_id
                let mut cur = id;
                loop {
                    match parent_map.get(&cur).and_then(|p| *p) {
                        Some(p) if p == col_cat_id => {
                            let n = name_map.get(&cur).cloned().unwrap_or_default();
                            if seen.insert(cur) { result.push(n); }
                            break;
                        }
                        Some(p) => cur = p,
                        None    => break,
                    }
                }
            }
            result.join(" ")
        }

        ColFormat::Star         => "*".to_string(),
        ColFormat::YesNo        => "Y".to_string(),
        ColFormat::CategoryNote => String::new(),  // notes not yet implemented
    }
}

/// Cycle ColFormat forward.
pub fn col_format_next(f: ColFormat) -> ColFormat {
    match f {
        ColFormat::NameOnly       => ColFormat::ParentCategory,
        ColFormat::ParentCategory => ColFormat::Ancestor,
        ColFormat::Ancestor       => ColFormat::Star,
        ColFormat::Star           => ColFormat::YesNo,
        ColFormat::YesNo          => ColFormat::CategoryNote,
        ColFormat::CategoryNote   => ColFormat::NameOnly,
    }
}

/// Cycle ColFormat backward.
pub fn col_format_prev(f: ColFormat) -> ColFormat {
    match f {
        ColFormat::NameOnly       => ColFormat::CategoryNote,
        ColFormat::ParentCategory => ColFormat::NameOnly,
        ColFormat::Ancestor       => ColFormat::ParentCategory,
        ColFormat::Star           => ColFormat::Ancestor,
        ColFormat::YesNo          => ColFormat::Star,
        ColFormat::CategoryNote   => ColFormat::YesNo,
    }
}

/// Return individual display strings for a standard column cell (one per assignment).
/// For NameOnly format returns one entry per assigned subcategory; other formats return one entry.
pub fn col_display_values(
    item_values: &HashMap<usize, String>,
    col_cat_id:  usize,
    col_format:  ColFormat,
    cats:        &[Category],
) -> Vec<String> {
    if col_format != ColFormat::NameOnly {
        let s = col_display_value(item_values, col_cat_id, col_format, cats);
        return if s.is_empty() { vec![] } else { vec![s] };
    }
    let (ids, name_map) = col_assigned_ids_and_names(item_values, col_cat_id, cats);
    ids.iter().filter_map(|id| name_map.get(id).cloned()).collect()
}

/// The categories at or under `col_cat_id` that the item is assigned to, in the
/// order their sub-rows appear, along with the name map for rendering them.
///
/// Sub-rows follow category tree order, so they read the same way as the category
/// hierarchy itself. `item_values` is a HashMap whose iteration order is arbitrary
/// and can differ between runs, so ordering here is also what makes the rows stable
/// and lets `sub_row` mean the same thing to the renderer and to the code acting
/// on it.
fn col_assigned_ids_and_names(
    item_values: &HashMap<usize, String>,
    col_cat_id:  usize,
    cats:        &[Category],
) -> (Vec<usize>, HashMap<usize, String>) {
    let mut parent_map = HashMap::new();
    let mut name_map   = HashMap::new();
    build_cat_maps(cats, None, &mut parent_map, &mut name_map);
    let is_at_or_under = |mut id: usize| -> bool {
        loop {
            if id == col_cat_id { return true; }
            match parent_map.get(&id) {
                Some(Some(p)) => id = *p,
                _             => return false,
            }
        }
    };
    let mut ids: Vec<usize> = item_values.keys().copied()
        .filter(|&id| is_at_or_under(id))
        .collect();
    // Depth-first position in the tree; ids not found sort last, by id, so the
    // order stays total no matter what is in `item_values`.
    let rank: HashMap<usize, usize> = flatten_cats(cats).into_iter().enumerate()
        .map(|(i, c)| (c.id, i)).collect();
    ids.sort_by_key(|id| (rank.get(id).copied().unwrap_or(usize::MAX), *id));
    (ids, name_map)
}

/// Reorder a view's sections per its own Section sorting setting. `None` leaves
/// the manual order (set with Move) alone.
///
/// This has to run whenever the section list or the category tree changes, not
/// just when the setting is edited — otherwise a section added later lands at the
/// end and stays there.
pub fn sort_view_sections(view: &mut View, cats: &[Category]) {
    let desc = view.section_sort_order == SortOrder::Descending;
    let dir  = |c: std::cmp::Ordering| if desc { c.reverse() } else { c };
    match view.section_sort_method {
        SectionSortMethod::None => {}
        SectionSortMethod::Alphabetic => view.sections.sort_by(|a, b| {
            dir(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        }),
        SectionSortMethod::CategoryOrder => {
            let rank: HashMap<usize, usize> = flatten_cats(cats).into_iter().enumerate()
                .map(|(i, c)| (c.id, i)).collect();
            let pos = |s: &Section| rank.get(&s.cat_id).copied().unwrap_or(usize::MAX);
            view.sections.sort_by(|a, b| dir(pos(a).cmp(&pos(b))));
        }
        SectionSortMethod::Numeric => view.sections.sort_by(|a, b| {
            dir(section_numeric_key(&a.name).cmp(&section_numeric_key(&b.name)))
        }),
    }
}

/// Sort key for Numeric section sorting: the leading number in the name.
/// Names without one sort after every numbered name.
fn section_numeric_key(name: &str) -> (u8, i64, String) {
    let t   = name.trim();
    let neg = t.starts_with('-');
    let digits: String = t.trim_start_matches('-')
        .chars().take_while(|c| c.is_ascii_digit()).collect();
    match digits.parse::<i64>() {
        Ok(n)  => (0, if neg { -n } else { n }, t.to_lowercase()),
        Err(_) => (1, 0, t.to_lowercase()),
    }
}

/// Return the category IDs of sub-categories under `col_cat_id` that the item is
/// assigned to, in sub-row order. Indexed by `sub_row`.
pub fn item_col_assigned_cat_ids(
    item_values: &HashMap<usize, String>,
    col_cat_id:  usize,
    cats:        &[Category],
) -> Vec<usize> {
    col_assigned_ids_and_names(item_values, col_cat_id, cats).0
}

/// Find a descendant of the category with `head_id` whose name starts with `prefix`
/// (case-insensitive). Returns `(id, full_name)` of the first match.
pub fn col_autocomplete_match(cats: &[Category], head_id: usize, prefix: &str) -> Option<(usize, String)> {
    if prefix.is_empty() { return None; }
    let lower = prefix.to_lowercase();
    find_autocomplete_in(cats, head_id, &lower, false)
}

fn find_autocomplete_in(cats: &[Category], head_id: usize, lower: &str, in_subtree: bool) -> Option<(usize, String)> {
    for cat in cats {
        if in_subtree {
            if cat.name.to_lowercase().starts_with(lower) {
                return Some((cat.id, cat.name.clone()));
            }
            if let Some(m) = find_autocomplete_in(&cat.children, head_id, lower, true) {
                return Some(m);
            }
        } else if cat.id == head_id {
            return find_autocomplete_in(&cat.children, head_id, lower, true);
        } else if let Some(m) = find_autocomplete_in(&cat.children, head_id, lower, false) {
            return Some(m);
        }
    }
    None
}

/// Add a new direct child category under the category with `head_id`.
/// Returns true if the parent was found and the child was inserted.
pub fn add_child_to_cat(cats: &mut Vec<Category>, head_id: usize, new_id: usize, name: &str) -> bool {
    for cat in cats.iter_mut() {
        if cat.id == head_id {
            cat.children.push(Category {
                id: new_id, name: name.to_string(),
                kind: CategoryKind::Standard, children: vec![], note: String::new(),
                short_name: String::new(), also_match: String::new(), note_file: String::new(),
                excl_children: false, match_cat_name: true, match_short_name: true,
            });
            return true;
        }
        if add_child_to_cat(&mut cat.children, head_id, new_id, name) {
            return true;
        }
    }
    false
}

/// Compute the number of display rows an item occupies given the current columns.
/// For standard columns with multiple subcategory assignments, each assignment takes one row.
fn item_n_rows(item: &Item, columns: &[Column], cats: &[Category]) -> usize {
    columns.iter()
        .map(|c| {
            if c.date_fmt.is_some() {
                1
            } else {
                col_display_values(&item.values, c.cat_id, c.format, cats).len().max(1)
            }
        })
        .max()
        .unwrap_or(1)
}

/// Today's date on the local clock.
///
/// Local, not UTC, because every date in a .bwx file is a civil date: the one
/// the user typed, or the one their wall clock read when the item was entered.
/// Nothing converts a stored date on the way back out -- `format_date_value`
/// reprints the same numbers in another layout -- so a date written by one
/// clock and read by another is simply wrong by the difference between them.
///
/// This and `now_datetime_string` read epoch seconds straight, with no zone
/// offset, until this commit, while the date filters read `Local::now`.  So in
/// EST, between 7pm and midnight, an item was stamped with tomorrow's date, the
/// calendar opened on tomorrow, "tomorrow" in a date field meant the day after
/// -- and a filter for "entered today" did not match the item just entered.
///
/// `pub` because the calendar renderer needs it too; it had a copy of the body.
pub fn today() -> (i32, u32, u32) {
    use chrono::Datelike;
    let d = chrono::Local::now().date_naive();
    (d.year(), d.month(), d.day())
}

// ── Calendar cursor movement ─────────────────────────────────────────────────
// Shared by the column date picker and the Date Filter dialog's Start/End fields.

/// One step of calendar movement.
///
/// The last three are jumps rather than steps, and two of them are Agenda's:
/// its pop-up calendar documents HOME and END as the first and last day of the
/// month on show.  `Today` is not Agenda's -- its calendar has no key for the
/// current day, the nearest thing being ALT-C, which opens the box on the
/// current month with today highlighted and is beeswax's Category menu.
#[derive(Clone, Copy, PartialEq)]
pub enum CalStep {
    PrevDay, NextDay, PrevWeek, NextWeek, PrevMonth, NextMonth, PrevYear, NextYear,
    MonthStart, MonthEnd, Today,
}

/// Move a (year, month, day) triple by one step, rolling over month and year
/// boundaries. Month and year steps clamp the day into the target month.
///
/// `Today` is the one step that reads the clock, through the same `today()`
/// every other part of this file uses, so a calendar jumping to today and an
/// item stamped the same second agree about the date.  It is the only step
/// that can leave the month the cursor is in without being asked to.
pub fn cal_step(year: &mut i32, month: &mut u32, day: &mut u32, step: CalStep) {
    match step {
        CalStep::PrevDay => {
            if *day > 1 { *day -= 1; }
            else if *month > 1 { *month -= 1; *day = days_in_month(*year, *month); }
            else { *year -= 1; *month = 12; *day = 31; }
        }
        CalStep::NextDay => {
            if *day < days_in_month(*year, *month) { *day += 1; }
            else if *month < 12 { *month += 1; *day = 1; }
            else { *year += 1; *month = 1; *day = 1; }
        }
        CalStep::PrevWeek => for _ in 0..7 { cal_step(year, month, day, CalStep::PrevDay); },
        CalStep::NextWeek => for _ in 0..7 { cal_step(year, month, day, CalStep::NextDay); },
        CalStep::PrevMonth => {
            if *month > 1 { *month -= 1; } else { *year -= 1; *month = 12; }
            *day = (*day).min(days_in_month(*year, *month));
        }
        CalStep::NextMonth => {
            if *month < 12 { *month += 1; } else { *year += 1; *month = 1; }
            *day = (*day).min(days_in_month(*year, *month));
        }
        CalStep::PrevYear => {
            *year -= 1;
            *day = (*day).min(days_in_month(*year, *month));
        }
        CalStep::NextYear => {
            *year += 1;
            *day = (*day).min(days_in_month(*year, *month));
        }
        CalStep::MonthStart => *day = 1,
        CalStep::MonthEnd   => *day = days_in_month(*year, *month),
        CalStep::Today      => {
            let (y, m, d) = today();
            *year = y; *month = m; *day = d;
        }
    }
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11               => 30,
        2 => if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) { 29 } else { 28 },
        _ => 30,
    }
}

// ── App impl ──────────────────────────────────────────────────────────────────

impl App {
    pub fn new() -> Self {
        let section = Section {
            id:               1,
            name:             "Initial Section".to_string(),
            cat_id:           6,
            auto:             false,
            sort_new:         SortNewItems::OnLeavingSection,
            primary_on:       SortOn::None,   primary_order:   SortOrder::Ascending,  primary_na:   SortNa::Bottom,
            primary_cat_id:   None,           primary_seq:     SortSeq::CategoryHierarchy,
            secondary_on:     SortOn::None,   secondary_order: SortOrder::Ascending,  secondary_na: SortNa::Bottom,
            secondary_cat_id: None,           secondary_seq:   SortSeq::CategoryHierarchy,
            filter:           vec![],
            date_filter:      None,
            columns:          vec![],
            left_count:       0,
        };
        let view = View {
            id:         1,
            name:       "Initial View".to_string(),
            sections:   vec![section],
            columns:    Vec::new(),
            left_count: 0,
            hide_empty_sections: false, hide_done_items: false, hide_dependent_items: false,
            hide_inherited_items: false, hide_column_heads: false, section_separators: false,
            number_items: false,
            section_sort_method: SectionSortMethod::None, section_sort_order: SortOrder::Ascending,
            cursor_section: 0, cursor_item: None, cursor_col: 0,
            sec_subs: vec![], sec_all: vec![],
            sort_new: SortNewItems::OnDemand,
            sort_primary_on: SortOn::None,       sort_primary_order: SortOrder::Ascending,
            sort_primary_na: SortNa::Bottom,     sort_primary_cat_id: None,
            sort_primary_seq: SortSeq::CategoryHierarchy,
            sort_secondary_on: SortOn::None,     sort_secondary_order: SortOrder::Ascending,
            sort_secondary_na: SortNa::Bottom,   sort_secondary_cat_id: None,
            sort_secondary_seq: SortSeq::CategoryHierarchy,
            filter: vec![], date_filter: None,
        };

        fn date(id: usize, name: &str) -> Category {
            Category { id, name: name.to_string(), kind: CategoryKind::Date, children: vec![], note: String::new(),
                short_name: String::new(), also_match: String::new(), note_file: String::new(),
                excl_children: false, match_cat_name: true, match_short_name: true }
        }
        fn std(id: usize, name: &str) -> Category {
            Category { id, name: name.to_string(), kind: CategoryKind::Standard, children: vec![], note: String::new(),
                short_name: String::new(), also_match: String::new(), note_file: String::new(),
                excl_children: false, match_cat_name: true, match_short_name: true }
        }

        let main_cat = Category {
            id:       2,
            name:     "MAIN".to_string(),
            kind:     CategoryKind::Standard,
            children: vec![
                date(3, "Entry"),
                date(4, "When"),
                date(5, "Done"),
                std(6, "Initial Section"),
            ],
            note:             String::new(),
            short_name:       String::new(),
            also_match:       String::new(),
            note_file:        String::new(),
            excl_children:    false,
            match_cat_name:   true,
            match_short_name: true,
        };

        let app = App {
            screen:     AppScreen::View,
            items:      vec![],
            view,
            inactive_views: vec![],
            view_order_idx: 0,
            cursor:     CursorPos::SectionHead(0),
            create_origin: None,
            mode:       Mode::Normal,
            categories: vec![main_cat],
            cat_state:  CatMgrState { cursor: 0, mode: CatMode::Normal, scroll_offset: std::cell::Cell::new(0), body_height: std::cell::Cell::new(0) },
            cat_move_start: None,
            item_props_start: None,
            vmgr_state:  ViewMgrState { cursor: 0, mode: ViewMgrMode::Normal },
            col_cursor:  0,
            col_goal:    0,
            col_mode:    ColMode::Normal,
            col_move_start: None,
            sub_row:     0,
            assign_mode: AssignMode::Normal,
            cat_search:  None,
            item_search: None,
            last_search: None,
            last_search_forward: true,
            sec_mode:    SectionMode::Normal,
            print_mode:     PrintMode::Normal,
            print_settings: crate::print::PrintSettings::default(),
            menu:         MenuState::Closed,
            about_open:   false,
            pending_note: None,
            file_path:        None,
            session_password: None,
            file_description: String::new(),
            date_defaults: DateFmt::default(),
            date_globals: Default::default(),
            dirty:            false,
            save_depth:       None,
            save_state:       SaveState::Idle,
            quit:         false,
            next_id:      7,
            item_wrap_width: std::cell::Cell::new(0),
            scroll_offset:   std::cell::Cell::new(0),
            cursor_line:     std::cell::Cell::new(0),
            body_height:     std::cell::Cell::new(0),
            list_view:       ListView::default(),
            line_map:        std::cell::RefCell::new(Vec::new()),
            vi_pending:      None,
            theme:           crate::theme::Theme::for_scheme(crate::theme::ColorScheme::GruvboxDark),
            undo_stack:      Vec::new(),
            redo_stack:      Vec::new(),
            customize_state: None,
            kill_buffer:     String::new(),
        };
        app
    }

    /// Build an App from loaded save data, with an optional file path and password.
    pub fn from_save(
        data:     persist::SaveData,
        path:     Option<PathBuf>,
        password: Option<String>,
    ) -> Self {
        let mut all_views = data.views;
        let idx = data.current_view.min(all_views.len().saturating_sub(1));
        let view = all_views.remove(idx);
        let inactive_views = all_views;
        let mut app = App {
            screen:     AppScreen::View,
            items:      data.items,
            view,
            inactive_views,
            view_order_idx: idx,
            cursor:     CursorPos::SectionHead(0),
            create_origin: None,
            mode:       Mode::Normal,
            categories: data.categories,
            cat_state:  CatMgrState { cursor: 0, mode: CatMode::Normal, scroll_offset: std::cell::Cell::new(0), body_height: std::cell::Cell::new(0) },
            cat_move_start: None,
            item_props_start: None,
            vmgr_state:  ViewMgrState { cursor: 0, mode: ViewMgrMode::Normal },
            col_cursor:  0,
            col_goal:    0,
            col_mode:    ColMode::Normal,
            col_move_start: None,
            sub_row:     0,
            assign_mode: AssignMode::Normal,
            cat_search:  None,
            item_search: None,
            last_search: None,
            last_search_forward: true,
            sec_mode:    SectionMode::Normal,
            print_mode:     PrintMode::Normal,
            print_settings: crate::print::PrintSettings::default(),
            menu:         MenuState::Closed,
            about_open:   false,
            pending_note: None,
            file_path:        path,
            session_password: password,
            file_description: data.file_description,
            date_defaults: data.date_defaults,
            date_globals: data.date_globals,
            dirty:            false,
            save_depth:       Some(0),  // undo stack is empty; current state matches disk
            save_state:       SaveState::Idle,
            quit:         false,
            next_id:      data.next_id,
            item_wrap_width: std::cell::Cell::new(0),
            scroll_offset:   std::cell::Cell::new(0),
            cursor_line:     std::cell::Cell::new(0),
            body_height:     std::cell::Cell::new(0),
            list_view:       ListView::default(),
            line_map:        std::cell::RefCell::new(Vec::new()),
            vi_pending:      None,
            theme:           crate::theme::Theme::for_scheme(crate::theme::ColorScheme::GruvboxDark),
            undo_stack:      Vec::new(),
            redo_stack:      Vec::new(),
            customize_state: None,
            kill_buffer:     String::new(),
        };
        // Every view, not just the active one: a section list is per section,
        // and switching views must not be the thing that fills it in.
        migrate_view_columns(&mut app.view);
        for v in &mut app.inactive_views { migrate_view_columns(v); }
        app.restore_cursor_from_view();
        app.sync_dynamic_sections();
        app
    }

    // ── Undo / Redo ───────────────────────────────────────────────────────────

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            items:          self.items.clone(),
            categories:     self.categories.clone(),
            view:           self.view.clone(),
            inactive_views: self.inactive_views.clone(),
            view_order_idx: self.view_order_idx,
            cursor:         self.cursor,
            col_cursor:     self.col_cursor,
            sub_row:        self.sub_row,
            next_id:        self.next_id,
        }
    }

    /// Call at the start of every mutation method. Saves current state for undo,
    /// clears the redo stack, and marks the file dirty.
    fn push_undo(&mut self) {
        // Sync live cursor into the view struct so snapshots capture the correct position.
        self.sync_cursor_to_view();
        let snap = self.snapshot();
        self.push_undo_snapshot(snap);
    }

    /// The bookkeeping half of `push_undo`, for the caller that cannot know
    /// whether there is an edit to record until after it has tried to make one
    /// and so has to take its snapshot early.  Hand-rolling this was how
    /// `cat_move_up` and `cat_move_down` came to skip the save-point check.
    fn push_undo_snapshot(&mut self, snap: Snapshot) {
        // If the save point was in the redo direction (we had undone past it),
        // branching now makes it permanently unreachable — invalidate it.
        if self.save_depth.map_or(false, |d| self.undo_stack.len() < d) {
            self.save_depth = None;
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
        if self.file_path.is_some() { self.dirty = true; }
    }

    pub fn undo(&mut self) {
        let Some(snap) = self.undo_stack.pop() else { return };
        self.redo_stack.push(self.snapshot());
        self.apply_snapshot(snap);
        // apply_snapshot marks dirty=true; override if we're back at the save point.
        if self.save_depth == Some(self.undo_stack.len()) {
            self.dirty = false;
        }
    }

    pub fn redo(&mut self) {
        let Some(snap) = self.redo_stack.pop() else { return };
        self.undo_stack.push(self.snapshot());
        self.apply_snapshot(snap);
    }

    fn apply_snapshot(&mut self, snap: Snapshot) {
        // What the Select Category picker is showing, read before the snapshot
        // overwrites the column list that `col_idx` indexes.  By id, because an
        // undo can renumber the columns.
        let picker = match &self.col_mode {
            ColMode::SubPick { col_idx, picker_cursor, picker_scroll } =>
                self.col_at(*col_idx)
                    .map(|c| (c.id, *picker_cursor, *picker_scroll)),
            _ => None,
        };

        self.items          = snap.items;
        self.categories     = snap.categories;
        self.view           = snap.view;
        self.inactive_views = snap.inactive_views;
        self.view_order_idx = snap.view_order_idx;
        self.cursor         = snap.cursor;
        // Through `set_col_cursor`, so the goal matches the restored column
        // rather than whatever the undone edit had aimed at.
        self.set_col_cursor(snap.col_cursor);
        self.sub_row        = snap.sub_row;
        self.next_id        = snap.next_id;
        // Cancel any in-progress UI state so it doesn't reference stale indices.
        // All of it: a View Properties dialog left open across an undo kept a
        // cursor that no longer named the same view, and confirming it wrote
        // the dialog's properties to whichever view had moved into that slot.
        self.mode      = Mode::Normal;
        self.col_mode  = ColMode::Normal;
        self.sec_mode  = SectionMode::Normal;
        self.vmgr_state.mode = ViewMgrMode::Normal;
        self.customize_state = None;
        // A Reposition in flight is holding a snapshot of the state being
        // replaced here.  Undoing out from under it would leave its Esc able to
        // put things back to before the undo, so the mode goes with the state it
        // belongs to.  `col_mode` is reset above already; the Category Manager's
        // is not, being a window rather than a dialog.
        if self.cat_move_start.take().is_some() {
            self.cat_state.mode = CatMode::Normal;
        }
        self.col_move_start = None;
        // Same hazard, same answer: the dialog is already closed by the reset
        // above, and its restore point describes state this snapshot has just
        // replaced.
        self.item_props_start = None;
        if self.file_path.is_some() { self.dirty = true; }

        // A window is not a dialog, though, and the screen is left as it was.
        // The Category Manager, the View Manager and the Select Category picker
        // are views onto a list, and undo is one of the verbs they offer; this
        // method closed them, so the one key that steps the list backwards also
        // threw away the view of it.  What they need instead is their cursor
        // clamped: the create that has just been undone leaves it one row past
        // the end of the list it indexes.
        let ncats = flatten_cats(&self.categories).len();
        self.cat_state.cursor  = self.cat_state.cursor.min(ncats.saturating_sub(1));
        self.vmgr_state.cursor = self.vmgr_state.cursor.min(self.inactive_views.len());

        // The picker reopens on the same column, found by id.  It stays shut if
        // that column is gone — a picker is one undo away from belonging to a
        // column that no longer exists — or if its head category is.
        if let Some((col_id, cursor, scroll)) = picker {
            if let Some(col_idx) = self.cur_cols().iter().position(|c| c.id == col_id) {
                let len = self.col_sub_cat_list(col_idx).len();
                if len > 0 {
                    self.set_col_cursor(col_idx + 1);
                    self.col_mode   = ColMode::SubPick {
                        col_idx,
                        picker_cursor: cursor.min(len - 1),
                        picker_scroll: scroll,
                    };
                }
            }
        }

        // The Assignment Profile is not reset above and so already survived an
        // undo; it needs the same clamp, and it closes if the item it is the
        // profile of has been undone away.
        if let AssignMode::Profile { gi, .. } = &self.assign_mode {
            let gi = *gi;
            if gi >= self.items.len() {
                self.assign_mode = AssignMode::Normal;
            } else {
                let rows = Self::assign_visual_rows(&self.categories, &self.items, gi).len();
                if let AssignMode::Profile { cursor, .. } = &mut self.assign_mode {
                    *cursor = (*cursor).min(rows.saturating_sub(1));
                }
            }
        }
    }

    /// Resolve a (section, local_item_pos) cursor to a global index into `view.items`.
    /// Uses the visible item list so cursor indices always match what is rendered.
    fn global_item_idx(&self, sec: usize, local: usize) -> Option<usize> {
        visible_item_indices(&self.items, &self.view, sec, &self.categories).get(local).copied()
    }

    /// First section index >= `from` that is not hidden by `hide_empty_sections`.
    /// After any mutation that may hide the cursor (delete, mark-done, filter change),
    /// clamp the cursor to the nearest visible position.
    fn clamp_cursor_to_visible(&mut self) {
        // Step 1: if cursor is on an item, clamp to visible items in that section.
        if let CursorPos::Item { section: s, item: i } = self.cursor {
            let visible = visible_item_indices(&self.items, &self.view, s, &self.categories);
            if i >= visible.len() {
                // Item no longer visible — move to last visible item or section head.
                self.cursor = if !visible.is_empty() {
                    CursorPos::Item { section: s, item: visible.len() - 1 }
                } else {
                    CursorPos::SectionHead(s)
                };
            }
        }
        // Step 2: if cursor is (now) on a section head, ensure that section is rendered.
        if let CursorPos::SectionHead(s) = self.cursor {
            if self.view.hide_empty_sections
                && visible_item_indices(&self.items, &self.view, s, &self.categories).is_empty()
            {
                // Section is hidden — find nearest visible section.
                let ns = self.next_visible_section_fwd(s + 1)
                    .or_else(|| self.next_visible_section_bwd(s.saturating_sub(1)));
                if let Some(ns) = ns {
                    self.cursor = CursorPos::SectionHead(ns);
                }
            }
        }
    }

    fn next_visible_section_fwd(&self, from: usize) -> Option<usize> {
        (from..self.view.sections.len()).find(|&s|
            !self.view.hide_empty_sections
                || !visible_item_indices(&self.items, &self.view, s, &self.categories).is_empty()
        )
    }

    /// Last section index <= `from` that is not hidden by `hide_empty_sections`.
    fn next_visible_section_bwd(&self, from: usize) -> Option<usize> {
        (0..=from).rev().find(|&s|
            !self.view.hide_empty_sections
                || !visible_item_indices(&self.items, &self.view, s, &self.categories).is_empty()
        )
    }

    fn alloc_id(&mut self) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    // ── View Add dialog ───────────────────────────────────────────────────────

    pub fn view_add_open(&mut self) {
        let view_id = self.alloc_id();
        let blank = View {
            id: view_id, name: String::new(), sections: vec![],
            columns: vec![], left_count: 0,
            hide_empty_sections: false, hide_done_items: false,
            hide_dependent_items: false, hide_inherited_items: false,
            hide_column_heads: false, section_separators: false, number_items: false,
            section_sort_method: SectionSortMethod::None, section_sort_order: SortOrder::Ascending,
            cursor_section: 0, cursor_item: None, cursor_col: 0,
            sec_subs: vec![], sec_all: vec![],
            sort_new: SortNewItems::OnDemand,
            sort_primary_on: SortOn::None,    sort_primary_order: SortOrder::Ascending,
            sort_primary_na: SortNa::Bottom,  sort_primary_cat_id: None,
            sort_primary_seq: SortSeq::CategoryHierarchy,
            sort_secondary_on: SortOn::None,  sort_secondary_order: SortOrder::Ascending,
            sort_secondary_na: SortNa::Bottom, sort_secondary_cat_id: None,
            sort_secondary_seq: SortSeq::CategoryHierarchy,
            filter: vec![], date_filter: None,
        };
        self.inactive_views.push(blank);
        // The new view is always appended last in the ordered list.
        self.vmgr_state.cursor = self.inactive_views.len();
        self.vmgr_state.mode = ViewMgrMode::Props {
            is_new: true,
            name_buf: String::new(), name_cur: 0, name_scroll: 0, name_editing: true,
            sec_cursor: 0, sec_return_field: None, filter_return_field: None,
            sort_state: SortState::Closed,
            sec_sort_method: SectionSortMethod::None, sec_sort_order: SortOrder::Ascending,
            sec_sort_picker: None, sec_add_picker: None,
            filter_state: FilterState::Closed, filter_scroll: 0, filter_cursor: 0,
            hide_empty_sections: false, hide_done_items: false,
            hide_dependent_items: false, hide_inherited_items: false,
            hide_column_heads: false, section_separators: false, number_items: false,
            active_field: ViewPropsField::Name, sec_scroll: 0,
            view_stats_open: false,
        };
    }

    // ── Note ──────────────────────────────────────────────────────────────────

    /// Set `pending_note` for the currently highlighted item or section-backing category.
    /// The main loop will suspend the TUI, open $EDITOR, and call `apply_note`.
    pub fn open_note(&mut self) {
        if matches!(self.mode, Mode::Edit { .. } | Mode::Create { .. }) { return; }

        // CatMgr: note for the currently selected category.
        if self.screen == AppScreen::CatMgr {
            let flat = flatten_cats(&self.categories);
            if let Some(entry) = flat.get(self.cat_state.cursor) {
                self.pending_note = Some(NoteTarget::Cat(entry.id));
            }
            return;
        }

        let target = if self.col_cursor > 0 {
            if let Some(col) = self.cur_col() {
                if col.date_fmt.is_some() {
                    // Date column: note belongs to the category itself.
                    Some(NoteTarget::Cat(col.cat_id))
                } else if let CursorPos::Item { section, item } = self.cursor {
                    // Non-date column on an item: note belongs to the specific sub-category
                    // the item is assigned to at sub_row.
                    let gi = self.global_item_idx(section, item);
                    let sub_cat_id = gi.and_then(|gi| {
                        let ids = item_col_assigned_cat_ids(
                            &self.items[gi].values, col.cat_id, &self.categories,
                        );
                        ids.get(self.sub_row).copied()
                    });
                    sub_cat_id.map(NoteTarget::Cat)
                } else {
                    // Non-date column on section head: note for the column's category.
                    Some(NoteTarget::Cat(col.cat_id))
                }
            } else {
                None
            }
        } else {
            match self.cursor {
                CursorPos::Item { section, item } => {
                    self.global_item_idx(section, item).map(NoteTarget::Item)
                }
                CursorPos::SectionHead(s) => {
                    self.view.sections.get(s).map(|sec| NoteTarget::Cat(sec.cat_id))
                }
            }
        };
        self.pending_note = target;
    }

    /// Return a short label (item text or category name) for use in a temp filename.
    pub fn get_note_label(&self, target: &NoteTarget) -> String {
        let raw = match target {
            NoteTarget::Item(gi) => {
                self.items.get(*gi).map(|i| i.text.as_str()).unwrap_or("item").to_string()
            }
            NoteTarget::Cat(cat_id) => {
                find_cat_note_name(&self.categories, *cat_id)
                    .unwrap_or_else(|| "category".to_string())
            }
        };
        // Sanitize: keep alphanumeric/hyphen/underscore, replace the rest with '_', cap at 32 chars.
        raw.chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .take(32)
            .collect::<String>()
            .trim_matches('_')
            .to_string()
    }

    /// Return the current note text for `target`.
    pub fn get_note_content(&self, target: &NoteTarget) -> String {
        match target {
            NoteTarget::Item(gi) => {
                self.items.get(*gi).map(|i| i.note.clone()).unwrap_or_default()
            }
            NoteTarget::Cat(cat_id) => {
                find_cat_note(&self.categories, *cat_id).unwrap_or_default()
            }
        }
    }

    /// Write the edited note back to the data model.
    pub fn apply_note(&mut self, target: NoteTarget, content: String) {
        self.push_undo();
        match target {
            NoteTarget::Item(gi) => {
                if let Some(item) = self.items.get_mut(gi) {
                    item.note = content;
                }
            }
            NoteTarget::Cat(cat_id) => {
                set_cat_note(&mut self.categories, cat_id, content);
            }
        }
    }

    // ── Screen toggle ─────────────────────────────────────────────────────────

    pub fn toggle_catmgr(&mut self) {
        self.cat_state.mode = CatMode::Normal;
        self.mode            = Mode::Normal;
        if self.screen == AppScreen::View {
            // Position the CatMgr cursor on the contextually relevant category.
            let cat_id = if self.col_cursor > 0 {
                self.cur_col().map(|c| c.cat_id)
            } else {
                match self.cursor {
                    CursorPos::SectionHead(s) =>
                        self.view.sections.get(s).map(|s| s.cat_id),
                    CursorPos::Item { section, .. } =>
                        self.view.sections.get(section).map(|s| s.cat_id),
                }
            };
            if let Some(id) = cat_id {
                let flat = flatten_cats(&self.categories);
                if let Some(pos) = flat.iter().position(|e| e.id == id) {
                    self.cat_state.cursor = pos;
                }
            }
        }
        self.screen = match self.screen {
            AppScreen::View    => AppScreen::CatMgr,
            AppScreen::CatMgr  => AppScreen::View,
            AppScreen::ViewMgr => AppScreen::CatMgr,
        };
    }

    // ── Menu ──────────────────────────────────────────────────────────────────

    /// Alt+letter: open the menu whose name starts with that letter.
    ///
    /// Returns whether a menu answered to it, so a chord that names no menu can
    /// go on to mean whatever else Alt means on this screen.
    ///
    /// It opens straight onto the menu's own entries rather than stopping at
    /// the bar: the bar is already on the screen with the letters marked, and a
    /// chord that only moved a highlight along it would be a slower F10.
    pub fn open_menu_at(&mut self, ch: char) -> bool {
        let want = ch.to_ascii_uppercase();
        let Some(i) = self.current_menu_items().iter().position(|t| {
            crate::menu::pick_letter(t.label) == Some(want)
        }) else {
            return false;
        };
        // Nothing is torn down to make room.  These two lines used to read
        // `self.mode = Mode::Normal; self.cat_state.mode = CatMode::Normal;`,
        // described as cancelling an in-progress edit -- which they could never
        // actually do, every caller being a handler the dispatcher only reaches
        // when both are already `Normal`.
        //
        // Now that Alt opens the bar from inside a dialog they would reach
        // plenty: `Mode::ItemProps` or `CatMode::Props` set back to `Normal` is
        // the dialog demolished under the panel that was meant to sit over it,
        // and `Mode::Edit` set back is a half-typed item silently dropped.  So
        // opening a menu is a look and nothing more -- Esc shuts the panel and
        // leaves what was underneath exactly as it was.  Nothing can be chosen
        // from over a dialog but Save, Exit and About in any case; see
        // `sub_enabled`.
        self.menu = MenuState::Sub { top: i, cursor: 0 };
        let flags = self.menu_enabled_flags();
        if let MenuState::Sub { cursor, .. } = &mut self.menu {
            *cursor = Self::first_enabled(&flags);
        }
        true
    }

    /// The bar, which is one bar on every screen.  Which entries under it can
    /// be chosen is `sub_enabled`'s business, not this one's.
    fn current_menu_items(&self) -> &'static [crate::menu::TopItem] {
        MENU_BAR
    }

    fn apply_menu_action(&mut self, action: MenuAction) {
        match action {
            MenuAction::Quit         => { self.trigger_quit(); }
            MenuAction::About        => { self.about_open = true; }
            MenuAction::ColumnAdd        => self.col_open_form(ColFormField::Head),
            // The same box F6 opens on a column, which is how Agenda has it:
            // "F10 View Column Properties ... SHORTCUT Highlight the column
            // head and press F6 (PROPS)".  This used to open `ColMode::Form`
            // with `is_add: false` -- a second, smaller box of the same name.
            MenuAction::ColumnProperties => self.col_open_props(),
            MenuAction::ColumnDelete     => self.col_ask_remove(),
            MenuAction::ColumnReposition => self.col_begin_move(),
            MenuAction::SectionAdd       => self.sec_open_add(SectionInsert::Below),
            MenuAction::SectionRemove    => self.sec_open_confirm_remove(),
            MenuAction::CategoryReposition => self.cat_begin_move(),
            // F9's own two steps, in F9's own order: from the View Manager the
            // key shuts the popup before it leaves, and shutting it first is
            // also what gives `toggle_catmgr` a View screen to read the cursor
            // from and so a category to open on.
            MenuAction::CategoryManager => {
                if self.screen == AppScreen::ViewMgr { self.close_view_mgr(); }
                self.toggle_catmgr();
            }
            MenuAction::ViewManager      => self.open_view_mgr(),
            MenuAction::ViewAdd          => self.view_add_open(),
            MenuAction::ViewProperties   => self.open_view_props(),
            MenuAction::FileSave                => { self.handle_file_save(); }
            MenuAction::FileProperties          => { self.open_file_props(); }
            MenuAction::PrintFinal              => { self.print_open_final(); }
            MenuAction::Customize => { self.open_customize(); return; }
            // The Edit menu.  Each of these is the same verb its key column
            // names, asked of whatever the cursor is on; where the Category
            // Manager has a verb of its own, this is where the two part.
            MenuAction::Undo => self.undo(),
            MenuAction::Redo => self.redo(),
            MenuAction::Edit => {
                // Over Item Properties the verb belongs to the dialog, not to
                // the view behind it; the gate above has already answered for
                // the row, so this is the same call F2 makes.
                if matches!(self.mode, Mode::ItemProps { .. }) {
                    self.item_props_edit();
                } else if matches!(self.cat_state.mode, CatMode::Props { .. }) {
                    self.cat_props_open_editor();
                } else {
                    match self.screen {
                        AppScreen::CatMgr  => self.cat_begin_edit(),
                        AppScreen::ViewMgr => self.vmgr_begin_rename(),
                        AppScreen::View    => self.begin_edit(),
                    }
                }
            }
            // Already knows which screen it is on, and which of an item or a
            // category the note belongs to.  Dimmed on the View Manager, a view
            // having no note; again the arm is the second lock.
            // x and Delete, through the one dispatch they share.
            MenuAction::Delete => match self.screen {
                AppScreen::CatMgr  => self.cat_open_confirm_delete(),
                AppScreen::ViewMgr => self.vmgr_open_confirm_delete(),
                AppScreen::View    => self.delete_at_cursor(),
            },
            // Dimmed anywhere a copy would have to be guessed at; the arms for
            // those screens are the second lock.
            MenuAction::Duplicate => match self.screen {
                AppScreen::ViewMgr => self.vmgr_duplicate(),
                AppScreen::CatMgr  => {}
                AppScreen::View    => self.item_duplicate(),
            },
            // Three verbs that were written long before they had a name on
            // screen, each reachable only by a key nothing advertised: F3,
            // Shift+Del and Del.  Agenda's own split, which beeswax already
            // matched -- DEL broke the assignment to the section head, ALT-F4
            // discarded the item from the file -- so BrkAssign and Edit's
            // Delete are deliberately the same dialog on an item.
            MenuAction::Reposition => self.item_begin_move(),
            // The same verb F3 is, and through the same method, so the key and
            // the entry cannot drift apart.
            MenuAction::Choices    => {
                if matches!(self.mode, Mode::ItemProps { .. }) {
                    self.item_props_choices();
                } else if matches!(self.cat_state.mode, CatMode::Props { .. }) {
                    self.cat_props_open_editor();
                } else if matches!(self.col_mode, ColMode::Props { .. }) {
                    self.col_props_head_pick_open();
                } else if matches!(self.sec_mode, SectionMode::Props { .. }) {
                    self.sec_props_head_pick_open();
                } else {
                    self.choices_open();
                }
            }
            MenuAction::MarkDone   => self.item_mark_done(),
            MenuAction::Discard    => self.item_open_confirm_discard(),
            MenuAction::BrkAssign  => self.item_open_confirm_delete(),
            MenuAction::Note => match self.screen {
                AppScreen::ViewMgr => {}
                _                  => self.open_note(),
            },
            // Dimmed on the View Manager, which has no search; the arm is the
            // second lock rather than the first, and says so where it is read.
            MenuAction::Find => match self.screen {
                AppScreen::CatMgr  => self.cat_search_open(),
                AppScreen::ViewMgr => {}
                AppScreen::View    => self.search_open(),
            },
            // What F6 does, and for the same reason: there is no one
            // Properties dialog, there are four, and the cursor picks.
            MenuAction::Properties => match self.screen {
                AppScreen::CatMgr  => self.cat_open_props(),
                AppScreen::ViewMgr => self.vmgr_begin_props(),
                AppScreen::View => {
                    if self.col_cursor == 0 {
                        match self.cursor {
                            CursorPos::SectionHead(_) => self.sec_open_props(),
                            CursorPos::Item { .. }    => self.item_open_props(),
                        }
                    } else {
                        self.col_open_props();
                    }
                }
            },
            MenuAction::Noop => {}
        }
        self.menu = MenuState::Closed;
    }

    /// Whether an entry is one that can be chosen.
    ///
    /// An entry with no action and no children is a name for something beeswax
    /// does not do yet.  It is still drawn, dimmed, because the menus are also
    /// a map of what Agenda had; it is simply not somewhere the cursor stops.
    ///
    /// Some entries mean something on one screen and nothing on another, which
    /// is why this takes `&self`, and why it carries more weight than it used
    /// to: there is one bar now, the same seven menus on all three screens, so
    /// everything that used to be said by giving a screen a bar of its own has
    /// to be said here instead.
    ///
    /// The View Manager has always needed it, being a popup that wears the bar
    /// of the screen behind it.  Only two of the Edit menu's verbs hold there,
    /// F2 renaming a view and F6 opening its properties.  The rest are dimmed
    /// rather than left quietly inert: Undo and Redo because the popup swallows
    /// `Ctrl+Z` and `Ctrl+R` -- undo is on bare `u` on this screen, so the
    /// right-hand column would be naming a key that does nothing here -- and
    /// Note and Find because a view has no note and the list has no search.
    fn sub_enabled(&self, item: &crate::menu::SubItem) -> bool {
        // Over a dialog, almost nothing.  Alt opens the bar from inside one
        // now, and it has to, the bar being drawn across the top of every
        // screen -- but what the menus act on is the view behind the box, and
        // the reader is looking at the box.  An entry that moved the cursor's
        // item while Column Properties was up would be answering a question
        // nobody asked.
        //
        // Three hold, and they are exactly the three that already worked from
        // inside a dialog before the bar opened there: `Ctrl+S` and `Ctrl+Q`
        // are handled at the top of `handle_event`, above every dialog in the
        // chain, and About is a statement that any key dismisses, with the
        // dialog still underneath when it goes.
        //
        // The rest dim rather than disappear, which is this bar's one rule --
        // the menus keep their shape and the entries change state, so a reader
        // who has learned where a thing lives finds it in the same place with
        // the reason it cannot be chosen showing.  The dialog keys themselves
        // are not named here yet: F2, F3 and F6 inside a dialog are not one
        // verb apiece but eighteen between them, chosen by which field the
        // cursor is on, so naming them wants an entry point per dialog first.
        //
        // Item Properties is the first dialog to name its own, and it names
        // them through the predicates its key and its bar already read.
        if self.overlay_open() {
            match item.action {
                MenuAction::Edit    if self.edit_field_available()    => return true,
                MenuAction::Choices if self.choices_field_available() => return true,
                _ => {}
            }
            return matches!(item.action,
                MenuAction::FileSave | MenuAction::Quit | MenuAction::About);
        }
        // Some entries read the cursor and not just the screen, which they can
        // because the cursor cannot move while a panel is open.
        //
        // The Item menu's live verbs want what their keys want: the cursor on
        // an item, in the item column.  F3, Shift+Del and Del all return early
        // otherwise, so without this they would be entries that can be chosen
        // and then do nothing.  The screen test is not redundant: this menu is on
        // the bar of all three screens, and none of its verbs mean anything to a
        // view in the View Manager or to a category in the Category Manager.
        let on_an_item = self.screen == AppScreen::View
            && self.col_cursor == 0
            && matches!(self.cursor, CursorPos::Item { .. });
        if matches!(item.action, MenuAction::Discard | MenuAction::BrkAssign) {
            return on_an_item;
        }
        // Done wants an item too, and one thing more: somewhere to put the
        // timestamp.  `item_mark_done` finds the category by name and returns
        // quietly when there is none, which a user who has renamed or discarded
        // Done can arrange -- and an entry that can be chosen and then does
        // nothing is what these flags exist to prevent.
        if item.action == MenuAction::MarkDone {
            return on_an_item
                && flatten_cats(&self.categories).iter().any(|c| c.name == "Done");
        }
        // Choices is F3, which is three pickers and picks by the column the
        // cursor is in.  It means nothing off the View screen -- F3 is unbound
        // in both managers -- nothing on a section head, and nothing on a
        // column whose category has no children to choose among.  The entry
        // dims wherever the key is inert, which is the same set of tests the
        // three verbs make for themselves.
        if item.action == MenuAction::Choices {
            if self.screen != AppScreen::View { return false; }
            if !matches!(self.cursor, CursorPos::Item { .. }) { return false; }
            if self.col_cursor == 0 { return true; }
            let Some(col) = self.cur_col() else {
                return false;
            };
            return col.date_fmt.is_some()
                || !self.col_sub_cat_list(self.col_cursor - 1).is_empty();
        }
        // The two Managers, and the Reposition that belongs to one of them.
        //
        // Each Manager entry is live everywhere except on the screen it opens,
        // where its key shuts that screen instead: an entry naming F8 or F9 and
        // meaning "open" would be the shortcut column telling a lie, which is
        // why Undo and Redo are dimmed on the View Manager too.  The way back
        // is not named at all now -- a Return menu holding one entry said what
        // the same key and Esc both already do.
        //
        // Reposition is the Category Manager's own verb and reaches a tree no
        // other screen is showing, so the gate is the first lock and
        // `cat_begin_move` -- which would otherwise set the mode behind the
        // View screen -- never sees it.
        // `== View`, not `!= ViewMgr`: this arm returns, so it has to answer for
        // the Category Manager as well, where the whole View menu is dim.
        if item.action == MenuAction::ViewManager {
            return self.screen == AppScreen::View;
        }
        if item.action == MenuAction::CategoryManager {
            return self.screen != AppScreen::CatMgr;
        }
        if item.action == MenuAction::CategoryReposition {
            return self.screen == AppScreen::CatMgr;
        }
        // The whole View menu on the Category Manager.  Every one of its
        // entries acts on a view that screen is not showing, and not one of
        // the keys beside them does anything there.  `children.is_some()`
        // catches Column and Section, which are the only entries on the bar
        // that open a nested panel and both belong to this menu.
        if self.screen == AppScreen::CatMgr
            && (item.children.is_some()
                || matches!(item.action, MenuAction::ViewProperties
                                       | MenuAction::ViewAdd))
        {
            return false;
        }
        // Reposition wants one thing more: somewhere to go.  A section holding
        // a single visible item offers no move, and an entry that can be chosen
        // and then does nothing is the thing these flags exist to prevent.
        if item.action == MenuAction::Reposition {
            if !on_an_item { return false; }
            let CursorPos::Item { section, .. } = self.cursor else { return false };
            return visible_item_indices(&self.items, &self.view, section,
                                        &self.categories).len() > 1;
        }
        // An item and a view have a plain copy; a second section backed by one
        // category does not.  Nor, for now, does a category: Agenda had no
        // category copy at all, its one category ALT-F9 being Copy
        // Conditions/Actions, which writes a definition into a category that
        // already exists.  Dimmed there until beeswax decides what its own
        // category copy should be.
        if item.action == MenuAction::Duplicate {
            return match self.screen {
                AppScreen::ViewMgr => true,
                AppScreen::CatMgr  => false,
                AppScreen::View    => on_an_item,
            };
        }
        if self.screen == AppScreen::ViewMgr
            && matches!(item.action, MenuAction::Undo | MenuAction::Redo
                                   | MenuAction::Note | MenuAction::Find)
        {
            return false;
        }
        item.children.is_some() || item.action != MenuAction::Noop
    }

    /// The entries of whichever panel is open, as a row of "can this be
    /// chosen" flags.  Empty when nothing is open.
    fn menu_enabled_flags(&self) -> Vec<bool> {
        let items = self.current_menu_items();
        match self.menu {
            MenuState::Closed => Vec::new(),
            MenuState::Sub { top, .. } =>
                items[top].sub.iter().map(|s| self.sub_enabled(s)).collect(),
            MenuState::SubSub { top, sub, .. } =>
                items[top].sub[sub].children.unwrap_or(&[]).iter()
                    .map(|c| c.action != MenuAction::Noop).collect(),
        }
    }

    /// The first entry the cursor may rest on, or nought when a menu holds
    /// nothing that can be chosen at all -- which is true of Item and Category
    /// today, and says so plainly by dimming every line.
    fn first_enabled(flags: &[bool]) -> usize {
        flags.iter().position(|&on| on).unwrap_or(0)
    }

    /// Step the cursor over the entries that cannot be chosen, wrapping, and
    /// stay put when there is nowhere else to go.
    fn step_enabled(flags: &[bool], from: usize, down: bool) -> usize {
        let n = flags.len();
        if n == 0 {
            return 0;
        }
        let mut i = from;
        for _ in 0..n {
            i = if down {
                (i + 1) % n
            } else {
                (i + n - 1) % n
            };
            if flags[i] {
                return i;
            }
        }
        from
    }

    pub fn menu_down(&mut self) {
        let flags = self.menu_enabled_flags();
        match &mut self.menu {
            MenuState::Sub { cursor, .. } | MenuState::SubSub { cursor, .. } =>
                *cursor = Self::step_enabled(&flags, *cursor, true),
            MenuState::Closed => {}
        }
    }

    pub fn menu_up(&mut self) {
        let flags = self.menu_enabled_flags();
        match &mut self.menu {
            MenuState::Sub { cursor, .. } | MenuState::SubSub { cursor, .. } =>
                *cursor = Self::step_enabled(&flags, *cursor, false),
            MenuState::Closed => {}
        }
    }

    /// Open the panel of the menu `step` along the bar from the one that is
    /// open, wrapping at either end.
    fn menu_sideways(&mut self, forward: bool) {
        let n = self.current_menu_items().len();
        if n == 0 {
            return;
        }
        let (MenuState::Sub { top, .. } | MenuState::SubSub { top, .. }) = self.menu else {
            return;
        };
        let top = if forward { (top + 1) % n } else { (top + n - 1) % n };
        self.menu = MenuState::Sub { top, cursor: 0 };
        let flags = self.menu_enabled_flags();
        if let MenuState::Sub { cursor, .. } = &mut self.menu {
            *cursor = Self::first_enabled(&flags);
        }
    }

    /// LEFT: shut a nested panel if one is open, and otherwise move to the
    /// menu before this one.
    pub fn menu_left(&mut self) {
        if let MenuState::SubSub { top, sub, .. } = self.menu {
            self.menu = MenuState::Sub { top, cursor: sub };
            return;
        }
        self.menu_sideways(false);
    }

    /// RIGHT: open the nested panel where the cursor is on an entry that has
    /// one, and otherwise move to the menu after this one.
    pub fn menu_right(&mut self) {
        if let MenuState::Sub { top, cursor } = self.menu {
            let item = &self.current_menu_items()[top].sub[cursor];
            if item.children.is_some() {
                self.menu = MenuState::SubSub { top, sub: cursor, cursor: 0 };
                return;
            }
        }
        self.menu_sideways(true);
    }

    pub fn menu_enter(&mut self) {
        match self.menu {
            MenuState::Sub { top, cursor } => {
                let item = &self.current_menu_items()[top].sub[cursor];
                if item.children.is_some() {
                    self.menu = MenuState::SubSub { top, sub: cursor, cursor: 0 };
                } else if self.sub_enabled(item) {
                    let action = item.action;
                    self.apply_menu_action(action);
                }
            }
            MenuState::SubSub { top, sub, cursor } => {
                let items = self.current_menu_items();
                let children = items[top].sub[sub].children.unwrap_or(&[]);
                match children.get(cursor) {
                    Some(c) if c.action != MenuAction::Noop => {
                        let action = c.action;
                        self.apply_menu_action(action);
                    }
                    _ => {}
                }
            }
            MenuState::Closed => {}
        }
    }

    /// ESC: shut the nested panel, or shut the menu.
    pub fn menu_esc(&mut self) {
        self.menu = match self.menu {
            MenuState::SubSub { top, sub, .. } => MenuState::Sub { top, cursor: sub },
            MenuState::Sub { .. } | MenuState::Closed => MenuState::Closed,
        };
    }

    /// A letter chooses the entry of the open panel that starts with it.
    ///
    /// Every menu's entries start with a different letter today, so one letter
    /// is never ambiguous; nothing but this comment holds them to it, which is
    /// what the test that comes with the shortcut column is for.  An entry that
    /// cannot be chosen does not answer to its letter either.
    pub fn menu_char(&mut self, ch: char) {
        let want = ch.to_ascii_uppercase();
        let starts = |label: &str| crate::menu::pick_letter(label) == Some(want);
        match self.menu {
            MenuState::Sub { top, .. } => {
                let items = self.current_menu_items();
                let pos = items[top].sub.iter()
                    .position(|s| starts(s.label) && self.sub_enabled(s));
                if let Some(i) = pos {
                    let item = &items[top].sub[i];
                    if item.children.is_some() {
                        self.menu = MenuState::SubSub { top, sub: i, cursor: 0 };
                    } else {
                        let action = item.action;
                        self.apply_menu_action(action);
                    }
                }
            }
            MenuState::SubSub { top, sub, .. } => {
                let items = self.current_menu_items();
                let children = items[top].sub[sub].children.unwrap_or(&[]);
                let pos = children.iter()
                    .position(|c| starts(c.label) && c.action != MenuAction::Noop);
                if let Some(i) = pos {
                    let action = children[i].action;
                    self.apply_menu_action(action);
                }
            }
            MenuState::Closed => {}
        }
    }

    // ── View navigation ───────────────────────────────────────────────────────

    pub fn cursor_up(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        if self.col_cursor > 0 && self.sub_row > 0 {
            self.sub_row -= 1;
            return;
        }
        let old_sec = match &self.cursor {
            CursorPos::SectionHead(s)       => *s,
            CursorPos::Item { section, .. } => *section,
        };
        let new_cursor = match &self.cursor {
            CursorPos::SectionHead(s) => {
                let s = *s;
                if s == 0 { CursorPos::SectionHead(0) }
                else {
                    match self.next_visible_section_bwd(s - 1) {
                        Some(prev) => {
                            let n = visible_item_indices(&self.items, &self.view, prev, &self.categories).len();
                            if n == 0 { CursorPos::SectionHead(prev) }
                            else      { CursorPos::Item { section: prev, item: n - 1 } }
                        }
                        None => CursorPos::SectionHead(s),
                    }
                }
            }
            CursorPos::Item { section, item: 0 } => CursorPos::SectionHead(*section),
            CursorPos::Item { section, item }    => CursorPos::Item { section: *section, item: item - 1 },
        };
        let new_sec = match &new_cursor {
            CursorPos::SectionHead(s)       => *s,
            CursorPos::Item { section, .. } => *section,
        };
        if new_sec != old_sec {
            if let Some(sec) = self.view.sections.get(old_sec) {
                let eff_sort_new = effective_sort(sec, &self.view).0;
                if eff_sort_new == SortNewItems::OnLeavingSection {
                    self.apply_section_sort(old_sec);
                }
            }
        }
        if self.col_cursor > 0 {
            if let CursorPos::Item { section: s, item: i } = new_cursor {
                if let Some(gi) = visible_item_indices(&self.items, &self.view, s, &self.categories).get(i).copied() {
                    let n = item_n_rows(&self.items[gi], self.sec_cols(s), &self.categories);
                    self.sub_row = n.saturating_sub(1);
                } else {
                    self.sub_row = 0;
                }
            } else {
                self.sub_row = 0;
            }
        }
        self.cursor = new_cursor;
        // Sections can show different column lists, so a row move that lands
        // in another section has to re-read which column its slot names.
        self.carry_col_cursor();
    }

    pub fn cursor_down(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        if self.col_cursor > 0 {
            if let CursorPos::Item { section: s, item: i } = &self.cursor {
                let (s, i) = (*s, *i);
                if let Some(gi) = visible_item_indices(&self.items, &self.view, s, &self.categories).get(i).copied() {
                    let n = item_n_rows(&self.items[gi], self.sec_cols(s), &self.categories);
                    if self.sub_row + 1 < n {
                        self.sub_row += 1;
                        return;
                    }
                }
            }
        }
        self.sub_row = 0;
        let old_sec = match &self.cursor {
            CursorPos::SectionHead(s)       => *s,
            CursorPos::Item { section, .. } => *section,
        };
        let new_cursor = match &self.cursor {
            CursorPos::SectionHead(s) => {
                let s = *s;
                let n = visible_item_indices(&self.items, &self.view, s, &self.categories).len();
                if n == 0 {
                    match self.next_visible_section_fwd(s + 1) {
                        Some(next) => CursorPos::SectionHead(next),
                        None       => CursorPos::SectionHead(s),
                    }
                } else {
                    CursorPos::Item { section: s, item: 0 }
                }
            }
            CursorPos::Item { section, item } => {
                let s = *section;
                let i = *item;
                let num_visible = visible_item_indices(&self.items, &self.view, s, &self.categories).len();
                if i + 1 < num_visible {
                    CursorPos::Item { section: s, item: i + 1 }
                } else {
                    match self.next_visible_section_fwd(s + 1) {
                        Some(next) => CursorPos::SectionHead(next),
                        None       => CursorPos::Item { section: s, item: i },
                    }
                }
            }
        };
        let new_sec = match &new_cursor {
            CursorPos::SectionHead(s)       => *s,
            CursorPos::Item { section, .. } => *section,
        };
        if new_sec != old_sec {
            if let Some(sec) = self.view.sections.get(old_sec) {
                let eff_sort_new = effective_sort(sec, &self.view).0;
                if eff_sort_new == SortNewItems::OnLeavingSection {
                    self.apply_section_sort(old_sec);
                }
            }
        }
        self.cursor = new_cursor;
        // Sections can show different column lists, so a row move that lands
        // in another section has to re-read which column its slot names.
        self.carry_col_cursor();
    }

    /// PgUp/PgDn and Ctrl+B/Ctrl+F on the View screen -- one window, measured in
    /// screen rows.
    ///
    /// Counting cursor stops is not the same as counting rows, and this used to
    /// count stops: `body_height` calls to `cursor_down`. A section head is a row
    /// and the cursor stops on it, but the blank line between two sections is a
    /// row it never stops on, and an item whose text wraps or whose columns stack
    /// is several rows for one stop. So a page travelled a window *plus* whatever
    /// chrome lay in the way -- on four ten-item sections in a 20-row terminal it
    /// moved 17 rows for a 16-row body, and two pages moved 34, scrolling content
    /// past unread.
    ///
    /// `line_map` is the renderer's own answer to which row each stop is on, so
    /// stepping until that row is a window away makes the keys agree with what is
    /// on screen. Stepping rather than jumping keeps the sort-on-leaving-section
    /// hook and the sub-row walk inside a tall item, which a direct assignment to
    /// `self.cursor` would skip.
    fn cursor_page(&mut self, down: bool) {
        if !matches!(self.mode, Mode::Normal) { return; }
        let n = self.body_height.get().max(1);
        let row = |me: &Self| {
            let at = me.cursor;
            me.line_map.borrow().iter()
                .find(|(pos, _, _)| *pos == at)
                .map(|(_, first, _)| *first)
        };
        let start = match row(self) { Some(r) => r, None => return };
        loop {
            let before = (self.cursor, self.sub_row);
            if down { self.cursor_down(); } else { self.cursor_up(); }
            if (self.cursor, self.sub_row) == before { return; }   // an end of the view
            match row(self) {
                // The first stop a window away, so the overshoot is at most the
                // height of the item landed on and no row is ever skipped past.
                Some(r) if down  => if r >= start + n { return; }
                Some(r)          => if r + n <= start { return; }
                None             => return,
            }
        }
    }

    pub fn cursor_pgup(&mut self) { self.cursor_page(false); }
    pub fn cursor_pgdn(&mut self) { self.cursor_page(true); }

    /// zz / z. — center scroll so the cursor row is in the middle of the body.
    pub fn scroll_center(&mut self) {
        let half = self.body_height.get() / 2;
        self.scroll_offset.set(self.cursor_line.get().saturating_sub(half));
    }

    /// z<Enter> — scroll so the cursor row is at the top of the body.
    pub fn scroll_to_top(&mut self) {
        self.scroll_offset.set(self.cursor_line.get());
    }

    /// z- — scroll so the cursor row is at the bottom of the body.
    pub fn scroll_to_bottom(&mut self) {
        let bottom_off = self.body_height.get().saturating_sub(1);
        self.scroll_offset.set(self.cursor_line.get().saturating_sub(bottom_off));
    }

    /// H — move cursor to the first visible row on screen.
    pub fn cursor_screen_top(&mut self) {
        let off = self.scroll_offset.get();
        let pos = self.line_map.borrow().iter()
            .find(|(_, _, last)| *last >= off)
            .map(|(p, _, _)| *p);
        if let Some(p) = pos { self.cursor = p; }
    }

    /// L — move cursor to the last visible row on screen.
    pub fn cursor_screen_bottom(&mut self) {
        let last_vis = self.scroll_offset.get() + self.body_height.get().saturating_sub(1);
        let pos = self.line_map.borrow().iter().rev()
            .find(|(_, first, _)| *first <= last_vis)
            .map(|(p, _, _)| *p);
        if let Some(p) = pos { self.cursor = p; }
    }

    /// M — move cursor to the middle visible row on screen.
    /// If less than a full screen of data is shown, uses the middle of the
    /// actual content rather than the middle of the screen height.
    pub fn cursor_screen_middle(&mut self) {
        let off      = self.scroll_offset.get();
        let last_vis = off + self.body_height.get().saturating_sub(1);
        let lmap = self.line_map.borrow();
        let visible: Vec<_> = lmap.iter()
            .filter(|(_, first, last)| *last >= off && *first <= last_vis)
            .collect();
        let pos = visible.get(visible.len() / 2).map(|(p, _, _)| *p);
        drop(lmap);
        if let Some(p) = pos { self.cursor = p; }
    }

    /// Home: move to the current section head (preserving col_cursor).
    /// If already on a section head, move to the previous section head.
    pub fn cursor_home(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        self.sub_row = 0;
        match self.cursor {
            CursorPos::Item { section, .. } => {
                self.cursor = CursorPos::SectionHead(section);
            }
            CursorPos::SectionHead(s) => {
                if s > 0 {
                    if let Some(prev) = self.next_visible_section_bwd(s - 1) {
                        self.cursor = CursorPos::SectionHead(prev);
                    }
                }
            }
        }
    }

    /// End: move to the last item of the current section (preserving col_cursor).
    /// If already on the last item, move to the last item of the next section.
    pub fn cursor_end(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        self.sub_row = 0;
        match self.cursor {
            CursorPos::SectionHead(s) => {
                let n = visible_item_indices(&self.items, &self.view, s, &self.categories).len();
                if n > 0 {
                    self.cursor = CursorPos::Item { section: s, item: n - 1 };
                } else {
                    self.end_next_section_last(s);
                }
            }
            CursorPos::Item { section, item } => {
                let n = visible_item_indices(&self.items, &self.view, section, &self.categories).len();
                if item + 1 >= n {
                    // Already at last item — jump to last item of next section.
                    self.end_next_section_last(section);
                } else {
                    self.cursor = CursorPos::Item { section, item: n - 1 };
                }
            }
        }
    }

    /// Ctrl+Home / gg — the first row of the view: the head of the first section
    /// not hidden by `hide_empty_sections` (col unchanged).
    pub fn cursor_first(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        self.sub_row = 0;
        if let Some(s) = self.next_visible_section_fwd(0) {
            self.cursor = CursorPos::SectionHead(s);
        }
    }

    /// Ctrl+End / G — the last row of the view: the last item of the last visible
    /// section, or that section's head when it has no items (col unchanged).
    pub fn cursor_last(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        self.sub_row = 0;
        let n = self.view.sections.len();
        if n == 0 { return; }
        if let Some(s) = self.next_visible_section_bwd(n - 1) {
            let count = visible_item_indices(&self.items, &self.view, s, &self.categories).len();
            self.cursor = if count > 0 {
                CursorPos::Item { section: s, item: count - 1 }
            } else {
                CursorPos::SectionHead(s)
            };
        }
    }

    /// Shift+End: head of the next visible section. Position within the current
    /// section does not matter, and it is a no-op on the last section.
    pub fn cursor_section_next(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        let s = match self.cursor {
            CursorPos::SectionHead(s)       => s,
            CursorPos::Item { section, .. } => section,
        };
        if let Some(n) = self.next_visible_section_fwd(s + 1) {
            self.sub_row = 0;
            self.cursor = CursorPos::SectionHead(n);
        }
    }

    /// Shift+Home: head of the previous visible section. Position within the
    /// current section does not matter, and it is a no-op on the first section.
    pub fn cursor_section_prev(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        let s = match self.cursor {
            CursorPos::SectionHead(s)       => s,
            CursorPos::Item { section, .. } => section,
        };
        if s == 0 { return; }
        if let Some(p) = self.next_visible_section_bwd(s - 1) {
            self.sub_row = 0;
            self.cursor = CursorPos::SectionHead(p);
        }
    }

    fn end_next_section_last(&mut self, from: usize) {
        if let Some(s) = self.next_visible_section_fwd(from + 1) {
            let n = visible_item_indices(&self.items, &self.view, s, &self.categories).len();
            self.cursor = if n > 0 {
                CursorPos::Item { section: s, item: n - 1 }
            } else {
                CursorPos::SectionHead(s)
            };
        }
    }

    // ── View buffer cursor ────────────────────────────────────────────────────

    pub fn edit_cursor_left(&mut self) {
        match &mut self.mode {
            Mode::Edit { cursor, .. } | Mode::Create { cursor, .. } => {
                if *cursor > 0 { *cursor -= 1; }
            }
            _ => {}
        }
    }

    pub fn edit_cursor_right(&mut self) {
        match &mut self.mode {
            Mode::Edit { buffer, cursor, .. } | Mode::Create { buffer, cursor } => {
                let len = buffer.chars().count();
                if *cursor < len { *cursor += 1; }
            }
            _ => {}
        }
    }

    pub fn edit_cursor_home(&mut self) {
        match &mut self.mode {
            Mode::Edit { cursor, .. } | Mode::Create { cursor, .. } => { *cursor = 0; }
            _ => {}
        }
    }

    pub fn edit_cursor_end(&mut self) {
        let w = self.item_wrap_width.get();
        match &mut self.mode {
            Mode::Edit { buffer, cursor, col, .. } if *col == 0 && w > 0 => {
                let buf = buffer.clone();
                let (lines, starts) = wrap_lines_for_nav(&buf, w);
                let (li, _) = find_wrap_cursor(&starts, &lines, *cursor);
                let line_end = starts[li] + lines[li].chars().count();
                if *cursor == line_end && li + 1 < lines.len() {
                    *cursor = starts[li + 1] + lines[li + 1].chars().count();
                } else {
                    *cursor = line_end;
                }
            }
            Mode::Create { buffer, cursor } if w > 0 => {
                let buf = buffer.clone();
                let (lines, starts) = wrap_lines_for_nav(&buf, w);
                let (li, _) = find_wrap_cursor(&starts, &lines, *cursor);
                let line_end = starts[li] + lines[li].chars().count();
                if *cursor == line_end && li + 1 < lines.len() {
                    *cursor = starts[li + 1] + lines[li + 1].chars().count();
                } else {
                    *cursor = line_end;
                }
            }
            Mode::Edit { buffer, cursor, .. } | Mode::Create { buffer, cursor } => {
                *cursor = buffer.chars().count();
            }
            _ => {}
        }
    }

    pub fn edit_word_left(&mut self) {
        let (buf, cur) = match &self.mode {
            Mode::Edit { buffer, cursor, .. } | Mode::Create { buffer, cursor } => (buffer.clone(), *cursor),
            _ => return,
        };
        let new_cur = buf_word_left(&buf, cur);
        match &mut self.mode {
            Mode::Edit { cursor, .. } | Mode::Create { cursor, .. } => { *cursor = new_cur; }
            _ => {}
        }
    }

    pub fn edit_word_right(&mut self) {
        let (buf, cur) = match &self.mode {
            Mode::Edit { buffer, cursor, .. } | Mode::Create { buffer, cursor } => (buffer.clone(), *cursor),
            _ => return,
        };
        let new_cur = buf_word_right(&buf, cur);
        match &mut self.mode {
            Mode::Edit { cursor, .. } | Mode::Create { cursor, .. } => { *cursor = new_cur; }
            _ => {}
        }
    }

    pub fn edit_cursor_line_up(&mut self) {
        let w = self.item_wrap_width.get();
        if w == 0 { return; }
        match &mut self.mode {
            Mode::Edit { buffer, cursor, col, .. } if *col == 0 => {
                let buf = buffer.clone();
                let (lines, starts) = wrap_lines_for_nav(&buf, w);
                let (li, col_in_line) = find_wrap_cursor(&starts, &lines, *cursor);
                if li > 0 {
                    *cursor = starts[li - 1] + col_in_line.min(lines[li - 1].chars().count());
                }
            }
            Mode::Create { buffer, cursor } => {
                let buf = buffer.clone();
                let (lines, starts) = wrap_lines_for_nav(&buf, w);
                let (li, col_in_line) = find_wrap_cursor(&starts, &lines, *cursor);
                if li > 0 {
                    *cursor = starts[li - 1] + col_in_line.min(lines[li - 1].chars().count());
                }
            }
            _ => {}
        }
    }

    pub fn edit_cursor_line_down(&mut self) {
        let w = self.item_wrap_width.get();
        if w == 0 { return; }
        match &mut self.mode {
            Mode::Edit { buffer, cursor, col, .. } if *col == 0 => {
                let buf = buffer.clone();
                let (lines, starts) = wrap_lines_for_nav(&buf, w);
                let (li, col_in_line) = find_wrap_cursor(&starts, &lines, *cursor);
                if li + 1 < lines.len() {
                    *cursor = starts[li + 1] + col_in_line.min(lines[li + 1].chars().count());
                }
            }
            Mode::Create { buffer, cursor } => {
                let buf = buffer.clone();
                let (lines, starts) = wrap_lines_for_nav(&buf, w);
                let (li, col_in_line) = find_wrap_cursor(&starts, &lines, *cursor);
                if li + 1 < lines.len() {
                    *cursor = starts[li + 1] + col_in_line.min(lines[li + 1].chars().count());
                }
            }
            _ => {}
        }
    }

    // ── View mode transitions ─────────────────────────────────────────────────

    /// Enter Create mode for a new main item. The create row is always in the items
    /// column, so focus moves there: otherwise ENTER and TAB would act on whichever
    /// column the cursor happened to be in when the item was started.
    fn enter_create_mode(&mut self, buffer: String, cursor: usize) {
        self.set_col_cursor(0);
        self.sub_row    = 0;
        self.create_origin = None;
        self.mode = Mode::Create { buffer, cursor };
    }

    pub fn begin_create_blank(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        self.enter_create_mode(String::new(), 0);
    }

    /// Vi-mode `O`: open a new item above the cursor row.
    /// Repositions cursor so `confirm`'s "insert after current" logic inserts before the
    /// original position, then enters Create mode.
    pub fn begin_create_above(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        let origin = self.cursor;
        let anchored = match self.cursor {
            CursorPos::SectionHead(_) => {
                // Already at section head — insert at start of section, same as 'o'.
                false
            }
            CursorPos::Item { section, item } => {
                self.cursor = if item == 0 {
                    // First item in section: anchor at the section head so the new item
                    // is inserted at position 0 (i.e., before the existing first item).
                    CursorPos::SectionHead(section)
                } else {
                    // Anchor one item above so the new item lands before the current one.
                    CursorPos::Item { section, item: item - 1 }
                };
                true
            }
        };
        self.enter_create_mode(String::new(), 0);
        // enter_create_mode clears the anchor, so record it afterwards.
        if anchored { self.create_origin = Some(origin); }
    }

    pub fn begin_edit(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        let col = self.col_cursor;
        let (original, can_edit) = if col == 0 {
            let orig = match &self.cursor {
                CursorPos::SectionHead(s)         => self.view.sections[*s].name.clone(),
                CursorPos::Item { section, item } => {
                    let gi = self.global_item_idx(*section, *item).unwrap_or(usize::MAX);
                    self.items.get(gi).map(|it| it.text.clone()).unwrap_or_default()
                }
            };
            (orig, true)
        } else {
            if col - 1 >= self.cur_col_count() {
                return;
            }
            match &self.cursor {
                CursorPos::SectionHead(_) => {
                    // Edit the column display name
                    match self.col_at(col - 1) {
                        Some(c) => (c.name.clone(), true),
                        None    => return,
                    }
                }
                CursorPos::Item { section, item } => {
                    let Some(cat_id) = self.col_at(col - 1).map(|c| c.cat_id) else { return };
                    let gi  = self.global_item_idx(*section, *item).unwrap_or(usize::MAX);
                    let val = self.items.get(gi)
                        .and_then(|it| it.values.get(&cat_id)).cloned().unwrap_or_default();
                    (val, true)
                }
            }
        };
        if !can_edit { return; }
        self.mode = Mode::Edit { buffer: original, cursor: 0, col };
    }

    // ── View input ────────────────────────────────────────────────────────────

    pub fn input_char(&mut self, ch: char) {
        let (buffer, cursor) = match &mut self.mode {
            Mode::Edit   { buffer, cursor, .. } => (buffer, cursor),
            Mode::Create { buffer, cursor }     => (buffer, cursor),
            _ => return,
        };
        let byte_pos = char_to_byte(buffer, *cursor);
        buffer.insert(byte_pos, ch);
        *cursor += 1;
    }

    pub fn input_backspace(&mut self) {
        let (buffer, cursor) = match &mut self.mode {
            Mode::Edit   { buffer, cursor, .. } => (buffer, cursor),
            Mode::Create { buffer, cursor }     => (buffer, cursor),
            _ => return,
        };
        if *cursor > 0 {
            *cursor -= 1;
            let byte_pos = char_to_byte(buffer, *cursor);
            buffer.remove(byte_pos);
        }
    }

    pub fn input_delete(&mut self) {
        let (buffer, cursor) = match &mut self.mode {
            Mode::Edit   { buffer, cursor, .. } => (buffer, cursor),
            Mode::Create { buffer, cursor }     => (buffer, cursor),
            _ => return,
        };
        let len = buffer.chars().count();
        if *cursor < len {
            let byte_pos = char_to_byte(buffer, *cursor);
            buffer.remove(byte_pos);
        }
    }

    pub fn confirm(&mut self) {
        self.push_undo();
        // Read before `self.mode` is borrowed below: a typed date is read
        // back in the order the file's Input Format says.
        let globals_for_parse = self.date_globals.clone();
        // Date validation: peek at mode before consuming it
        if let Mode::Edit { ref buffer, col, .. } = self.mode {
            if col > 0 {
                let col_idx = col - 1;
                if self.col_at(col_idx).is_some_and(|c| c.date_fmt.is_some())
                    && matches!(self.cursor, CursorPos::Item { .. })
                {
                    let trimmed  = buffer.trim();
                    let fmt_code = self.col_at(col_idx).and_then(|c| c.date_fmt.as_ref())
                        .map(|f| f.code.clone()).unwrap_or(DateFmtCode::MMDDYY);
                    if !trimmed.is_empty() && parse_date_input(trimmed, &fmt_code, &self.date_globals).is_none() {
                        return; // Stay in edit mode — invalid date
                    }
                }
            }
        }
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Create { buffer, .. } => {
                let text = buffer.clone();
                if text.is_empty() {
                    if let Some(origin) = self.create_origin.take() { self.cursor = origin; }
                    return;
                }
                let id = self.alloc_id();
                let (sec_idx, insert_after) = match &self.cursor {
                    CursorPos::SectionHead(s)         => (*s, None),
                    CursorPos::Item { section, item } => (*section, Some(*item)),
                };
                // Auto-stamp the Entry category with the creation datetime (conditional).
                let mut values    = HashMap::new();
                let mut cond_cats = std::collections::HashSet::new();
                let flat = flatten_cats(&self.categories);
                if let Some(entry) = flat.iter().find(|c| c.name == "Entry") {
                    values.insert(entry.id, now_datetime_string());
                    cond_cats.insert(entry.id);
                }
                // Auto-assign item to the section's backing category.
                values.entry(self.view.sections[sec_idx].cat_id).or_insert_with(String::new);
                // Determine global insert position: after local item `insert_after`, or before first.
                // Must use visible_item_indices — the cursor's `item` value is always relative to it.
                let indices = visible_item_indices(&self.items, &self.view, sec_idx, &self.categories);
                let global_pos = match insert_after {
                    Some(local) => indices.get(local).map(|&g| g + 1).unwrap_or(self.items.len()),
                    None        => indices.first().copied().unwrap_or(self.items.len()),
                };
                self.items.insert(global_pos, Item { id, text, values, cond_cats, note: String::new(), note_file: String::new() });
                // Local index is position within section after insertion (same visible basis).
                let new_local = visible_item_indices(&self.items, &self.view, sec_idx, &self.categories)
                    .iter().position(|&g| g == global_pos).unwrap_or(0);
                self.cursor = CursorPos::Item { section: sec_idx, item: new_local };
                self.create_origin = None;
            }
            Mode::Edit { buffer, col, .. } => {
                let text = buffer.clone();
                if col == 0 {
                    if text.is_empty() { return; }
                    match &self.cursor {
                        CursorPos::SectionHead(s) => { self.view.sections[*s].name = text; }
                        CursorPos::Item { section, item } => {
                            if let Some(gi) = self.global_item_idx(*section, *item) {
                                self.items[gi].text = text;
                            }
                        }
                    }
                } else if col - 1 < self.cur_col_count() {
                    match &self.cursor {
                        CursorPos::SectionHead(_) => {
                            if !text.is_empty() {
                                let sec = self.cur_sec();
                                let pos = col - 1;
                                let cat_id = self.col_at(pos).map(|c| c.cat_id).unwrap_or(0);
                                if let Some(c) = self.col_at_mut(pos) { c.name = text.clone(); }
                                // A head typed in place is a head change like
                                // any other, so it reaches the linked group.
                                self.propagate_linked(sec, pos, cat_id);
                                let flat = flatten_cats(&self.categories);
                                if let Some(e) = flat.iter().find(|c| c.id == cat_id) {
                                    let path = e.path.clone();
                                    rename_cat(&mut self.categories, &path, text);
                                }
                            }
                        }
                        CursorPos::Item { section, item } => {
                            let col_idx  = col - 1;
                            let Some(cell_col) = self.col_at(col_idx) else { return };
                            let cat_id   = cell_col.cat_id;
                            let is_date  = cell_col.date_fmt.is_some();
                            let fmt_code = cell_col.date_fmt.as_ref()
                                .map(|f| f.code.clone()).unwrap_or(DateFmtCode::MMDDYY);
                            let (s, i)   = (*section, *item);
                            let gi = self.global_item_idx(s, i);
                            if is_date {
                                // Normalize date values to YYYY-MM-DD HH:MM:SS
                                let final_text = if !text.is_empty() {
                                    if let Some((y, mo, d, h, mi, sec)) = parse_date_input(&text, &fmt_code, &globals_for_parse) {
                                        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", y, mo, d, h, mi, sec)
                                    } else {
                                        text.clone()
                                    }
                                } else {
                                    text.clone()
                                };
                                if let Some(gi) = gi {
                                    if final_text.is_empty() {
                                        self.items[gi].values.remove(&cat_id);
                                    } else {
                                        self.items[gi].values.insert(cat_id, final_text);
                                    }
                                }
                            } else if !text.is_empty() {
                                // Standard column: find existing subcategory or create new one
                                let sub_id = match col_autocomplete_match(&self.categories, cat_id, &text) {
                                    Some((mid, _)) => mid,
                                    None => {
                                        let new_id = self.alloc_id();
                                        add_child_to_cat(&mut self.categories, cat_id, new_id, &text);
                                        new_id
                                    }
                                };
                                if let Some(gi) = gi {
                                    self.items[gi].values.insert(sub_id, String::new());
                                }
                            }
                        }
                    }
                }
            }
            Mode::Normal | Mode::ItemMove { .. } | Mode::ConfirmDeleteItem { .. } | Mode::ConfirmDiscardItem { .. } | Mode::ItemProps { .. } => {}
        }
        self.sort_after_item_change();
    }

    pub fn cancel(&mut self) {
        // `O` anchors the cursor a row above where it really was; abandoning the
        // create has to undo that, or the cursor creeps upward.
        if matches!(self.mode, Mode::Create { .. }) {
            if let Some(origin) = self.create_origin.take() { self.cursor = origin; }
        }
        self.mode = Mode::Normal;
    }

    // ── Columns belong to sections ──────────────────────────────────────────
    //
    // Agenda gives every section its own columns, and two sections showing
    // "the same" column are really two columns that agree.  What keeps them
    // agreeing is `Column::linked`, and the help file's wording is the whole
    // definition: "Link this column to columns in other sections *with same
    // head*."  So the set an edit travels to is derived, each time, from the
    // head and the flag -- there is no group object, and no stored relation.
    //
    // That is why the columns are owned here rather than named by id from a
    // view-wide list.  Under shared ids "linked" would mean "is the same
    // column", which makes a linked edit free but makes unlinking a split and
    // re-linking a merge; and two columns that happen to share a head could
    // never join, which Agenda says they should.  Owning them inverts the
    // cost: unlinking is a flag, and it is the linked edit that has to be
    // carried out to the group, by `propagate_linked`.
    //
    // `col_cursor` is 0 on the item column and 1..=n on the columns of the
    // section the cursor is in -- not of the view, which no longer has any.

    /// The section the cursor is in, head row or item row alike.
    pub fn cur_sec(&self) -> usize {
        match self.cursor {
            CursorPos::SectionHead(s)       => s,
            CursorPos::Item { section, .. } => section,
        }
    }

    /// The columns a section shows, in the order it shows them.
    pub fn sec_cols(&self, sec: usize) -> &[Column] {
        self.view.sections.get(sec).map_or(&[][..], |s| s.columns.as_slice())
    }

    /// How many of a section's columns are drawn left of the main item column,
    /// clamped to the list so a stale count cannot slice past the end of it.
    pub fn sec_left_count(&self, sec: usize) -> usize {
        self.view.sections.get(sec).map_or(0, |s| s.left_count.min(s.columns.len()))
    }

    /// The columns of the section the cursor is in.
    pub fn cur_cols(&self) -> &[Column] { self.sec_cols(self.cur_sec()) }

    /// How many columns the cursor's section has.
    pub fn cur_col_count(&self) -> usize { self.cur_cols().len() }

    /// The column `col_cursor` names, or `None` on the item column.
    pub fn cur_col(&self) -> Option<&Column> {
        self.cur_cols().get(self.col_cursor.checked_sub(1)?)
    }

    /// Carry an edit to `sections[sec].columns[pos]` out to its linked group.
    ///
    /// `old_head` is the head the column had *before* the edit, which is what
    /// identifies the group: changing a linked column's head changes the head
    /// of all of them, so the group has to be found by the head they shared
    /// rather than by the one the edited column has just taken.  Pass the
    /// current head when the edit left it alone.
    ///
    /// Does nothing if the edited column is unlinked -- that is what unlinked
    /// means -- and skips unlinked columns at the far end for the same reason.
    pub fn propagate_linked(&mut self, sec: usize, pos: usize, old_head: usize) {
        let Some(src) = self.sec_cols(sec).get(pos) else { return };
        if !src.linked { return; }
        let (name, cat_id, width, format, date_fmt) =
            (src.name.clone(), src.cat_id, src.width, src.format, src.date_fmt.clone());
        for (si, section) in self.view.sections.iter_mut().enumerate() {
            for (ci, col) in section.columns.iter_mut().enumerate() {
                if (si, ci) == (sec, pos) || !col.linked || col.cat_id != old_head { continue; }
                col.name     = name.clone();
                col.cat_id   = cat_id;
                col.width    = width;
                col.format   = format;
                col.date_fmt = date_fmt.clone();
            }
        }
    }

    /// How many columns of the cursor's section sit left of the item column.
    pub fn cur_left_count(&self) -> usize { self.sec_left_count(self.cur_sec()) }

    /// A column of the cursor's section by position, 0-based.
    pub fn col_at(&self, pos: usize) -> Option<&Column> { self.cur_cols().get(pos) }

    /// The same, to write to.  Follow a write with `propagate_linked` unless
    /// the edit is deliberately local to this section.
    pub fn col_at_mut(&mut self, pos: usize) -> Option<&mut Column> {
        let sec = self.cur_sec();
        self.view.sections.get_mut(sec)?.columns.get_mut(pos)
    }

    /// Where a new column goes, read off the cursor's section.
    ///
    /// Both Add paths -- the full box and the quick picker -- want the same
    /// answer, and getting it twice is how they came to disagree.
    fn col_add_anchor(&self, position: ColPos) -> ColAnchor {
        let sec    = self.cur_sec();
        let n_cols = self.sec_cols(sec).len();
        let lc     = self.sec_left_count(sec);
        if self.col_cursor == 0 || n_cols == 0 {
            // The item column is highlighted.  Every section has one, so there
            // is no head to carry: the new column goes against it, on the side
            // `Position` names.
            ColAnchor { head: None, after: false, left_side: position == ColPos::Left }
        } else {
            let cur = (self.col_cursor - 1).min(n_cols - 1);
            ColAnchor {
                head:      self.sec_cols(sec).get(cur).map(|c| c.cat_id),
                after:     position == ColPos::Right,
                // The new column takes its neighbour's side, so adding to the
                // right of the last left-band column keeps it in that band.
                left_side: cur < lc,
            }
        }
    }

    /// The index `anchor` resolves to in the cursor's own section.
    fn col_add_pos_here(&self, anchor: ColAnchor) -> usize {
        self.view.sections.get(self.cur_sec()).map(|s| anchor_in(s, anchor).0).unwrap_or(0)
    }

    /// Put `col` in every section of the view: Agenda's `Insert in: All
    /// sections`.
    ///
    /// Each section resolves `anchor` for itself, by head, rather than being
    /// handed an index computed from the cursor's section.  While every
    /// section holds the same list the two are the same thing; once they can
    /// differ, an index names a different neighbour in each.
    fn insert_col_all_sections(&mut self, anchor: ColAnchor, col: Column) {
        for section in &mut self.view.sections {
            insert_col_in(section, anchor, col.clone());
        }
    }

    /// Put `col` in the cursor's section alone: Agenda's `Insert in: Current
    /// section`, "only in the highlighted section".
    fn insert_col_current_section(&mut self, anchor: ColAnchor, col: Column) {
        let sec = self.cur_sec();
        if let Some(section) = self.view.sections.get_mut(sec) {
            insert_col_in(section, anchor, col);
        }
    }

    /// Swap two column positions in the cursor's section.
    ///
    /// Its section and no other, even for a linked column.  The help file does
    /// not cover reposition -- its list of what a linked edit carries, "width,
    /// formatting, column head", is illustrative and omits position -- so this
    /// was settled by testing the real Agenda, which moves the column where
    /// the cursor is and leaves its peers alone.  Which makes sense: position
    /// is not a property of the column but of the section's list, so there is
    /// nothing to propagate.
    ///
    /// It used to swap the same two positions in *every* section.  That was
    /// right only while every section held the same list, and became wrong the
    /// moment `Insert in: Current section` existed, because a position means a
    /// different column in a section with a different list.
    fn swap_cols_here(&mut self, a: usize, b: usize) {
        let sec = self.cur_sec();
        if let Some(section) = self.view.sections.get_mut(sec) {
            if a < section.columns.len() && b < section.columns.len() {
                section.columns.swap(a, b);
            }
        }
    }

    /// Carry the column cursor into the section the row cursor is now in.
    ///
    /// Agenda carries the column *slot counted from the right*, not the
    /// column itself and not the index from the left.  With
    /// `When Done | item | Entry` above `| item | Done Entry` it moves down
    /// from `When` and from `Done` to the item column, from the item column
    /// to `Done`, and from `Entry` to `Entry` -- all four of which fall out
    /// of keeping the right-hand slot and clamping at the left end.
    ///
    /// The clamp is why `col_goal` exists.  Moving down from `When` shows the
    /// item column, because the narrower section has no fourth slot; moving
    /// back up returns to `When`, not to `Done`, so the slot survived a
    /// section that could not show it.  That is the ragged-line problem, and
    /// Agenda solves it the way a text editor solves it: with a remembered
    /// goal that only a deliberate move rewrites.  `set_col_cursor` is that
    /// deliberate move; this is not.
    pub fn carry_col_cursor(&mut self) {
        let sec = self.cur_sec();
        if let Some(section) = self.view.sections.get(sec) {
            self.col_cursor = col_cursor_at_slot(section, self.col_goal);
        }
    }

    /// Put the column cursor at `c`, and make that slot the goal.
    ///
    /// Every deliberate move of the cursor goes through here -- the arrow
    /// keys, an add, a delete, loading a view.  A row move is the one thing
    /// that does not, because it must not overwrite the goal.
    pub fn set_col_cursor(&mut self, c: usize) {
        self.col_cursor = c;
        let sec = self.cur_sec();
        if let Some(section) = self.view.sections.get(sec) {
            self.col_goal = col_slot_from_right(section, c);
        }
    }

    /// Pull the column cursor back inside the current section, keeping the
    /// goal in step.  For use after the section's own column list changes.
    pub fn clamp_col_cursor(&mut self) {
        let n = self.cur_col_count();
        let c = self.col_cursor.min(n);
        self.set_col_cursor(c);
    }

    // ── Column management ─────────────────────────────────────────────────────

    /// Open the Column Add box.
    ///
    /// This was `col_open_form(is_add, focus)` and served the View > Column >
    /// Properties menu entry too, with `is_add: false`: a second box, titled
    /// "Column Properties", that pre-filled from the current column and whose
    /// head could only be picked from the category list.  Agenda has one
    /// Column Properties/Add box, and F6 and the menu command both open it, so
    /// the entry points at `col_open_props` now and nothing reaches the
    /// pre-filling branches.  A new column starts with a blank head and the
    /// default width, which is all that is left.
    pub fn col_open_form(&mut self, focus: ColFormField) {
        let width_buf = crate::model::DEFAULT_COL_WIDTH.to_string();
        let width_cur = width_buf.chars().count();
        self.col_mode = ColMode::Form {
            head_cat_idx: None,
            width_cur,
            width_buf,
            position:     ColPos::Right,
            // Agenda's default, and what the box used to say as a fixed line.
            insert_in:    ColScope::AllSections,
            active_field: focus,
            editing:      false,
            pre_edit:     None,
        };
    }

    pub fn col_delete(&mut self) {
        let sec = self.cur_sec();
        let Some(pos) = self.col_cursor.checked_sub(1) else { return };
        let Some(col) = self.sec_cols(sec).get(pos) else { return };
        let (head, linked) = (col.cat_id, col.linked);
        self.push_undo();
        // Agenda takes a column out of every section its group reaches, and
        // leaves the others standing: "if the column in a section is
        // unlinked, it won't be removed either."  So an unlinked column goes
        // on its own, and a linked one takes its same-headed linked peers.
        for (si, section) in self.view.sections.iter_mut().enumerate() {
            let was_lc = section.left_count.min(section.columns.len());
            let mut lc = was_lc;
            let mut kept = Vec::with_capacity(section.columns.len());
            for (ci, c) in section.columns.iter().enumerate() {
                let goes = if si == sec { ci == pos }
                           else { linked && c.linked && c.cat_id == head };
                if goes {
                    if ci < was_lc { lc -= 1; }
                } else {
                    kept.push(c.clone());
                }
            }
            section.columns    = kept;
            section.left_count = lc;
        }
        self.clamp_col_cursor();
    }

    /// The box `x` and Del open from a column head.  The key is only let
    /// through from a section head: on an item row it clears that cell
    /// instead, and one key cannot carry both meanings.
    pub fn col_open_confirm_remove(&mut self) {
        if !matches!(self.cursor, CursorPos::SectionHead(_)) { return; }
        self.col_ask_remove();
    }

    /// The same box from `View > Column > Remove`, which asks from any row: an
    /// entry that names the column it acts on has no second meaning to be told
    /// apart from, so there is nothing for a guard on the row to disambiguate.
    ///
    /// It used to call `col_delete` and take the column away where it stood,
    /// while `x` on that same head asked first and `View > Section > Remove`
    /// asked too.  The entry was labelled Delete then, which went some way to
    /// excusing the difference; it says Remove now, which does not.
    pub fn col_ask_remove(&mut self) {
        if self.col_cursor == 0 || self.cur_cols().is_empty() { return; }
        self.col_mode = ColMode::ConfirmRemove { yes: true };
    }

    pub fn col_confirm_remove_toggle(&mut self) {
        if let ColMode::ConfirmRemove { yes } = &mut self.col_mode {
            *yes = !*yes;
        }
    }

    pub fn col_confirm_remove_confirm(&mut self) {
        if let ColMode::ConfirmRemove { yes } = self.col_mode {
            self.col_mode = ColMode::Normal;
            if yes { self.col_delete(); }
        }
    }

    pub fn col_confirm_remove_cancel(&mut self) {
        self.col_mode = ColMode::Normal;
    }

    // ── Item delete confirmation ──────────────────────────────────────────────

    /// Open "Remove this item from the section?" dialog.
    /// Only valid when the cursor is on an Item in the main column.
    /// Delete whatever the cursor is on: what `Delete`, `x` and Edit > Delete
    /// all do.
    ///
    /// One function because they are one verb.  `Delete` and `x` were two
    /// matches in `input.rs` and the bare key's was the shorter one -- it never
    /// looked at `col_cursor`, so in a column it reached the wrong object
    /// entirely: on a column head it offered to remove the *section*, and on a
    /// cell it did nothing at all, `item_open_confirm_delete` returning early
    /// off a column and making the key look unbound.
    ///
    /// Each arm asks first.  Nothing here deletes anything; the four methods it
    /// calls all open a confirmation.
    pub fn delete_at_cursor(&mut self) {
        if self.col_cursor == 0 {
            match self.cursor {
                CursorPos::SectionHead(_) => self.sec_open_confirm_remove(),
                CursorPos::Item { .. }    => self.item_open_confirm_delete(),
            }
        } else {
            // On the column head: remove the column.  On an item: drop that
            // item's assignment to the column's category.
            match self.cursor {
                CursorPos::SectionHead(_) => self.col_open_confirm_remove(),
                CursorPos::Item { .. }    => self.col_clear_item_value(),
            }
        }
    }

    /// Copy the item under the cursor, putting the copy straight after it.
    ///
    /// Everything the item carries comes across except its identity, its Entry
    /// stamp and its note file.  The stamp is taken fresh because the copy was
    /// entered now and the Entry column means one thing.  The note file is
    /// dropped rather than shared: two items pointing at one file on disk would
    /// make editing either one edit both, which no part of the app expects.
    /// The note written inline does come across, that being part of the item.
    pub fn item_duplicate(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        if self.col_cursor != 0 { return; }
        let CursorPos::Item { section, item } = self.cursor else { return };
        let Some(gi) = self.global_item_idx(section, item) else { return };
        self.push_undo();
        let mut copy = self.items[gi].clone();
        copy.id        = self.alloc_id();
        copy.note_file = String::new();
        let flat = flatten_cats(&self.categories);
        if let Some(entry) = flat.iter().find(|c| c.name == "Entry") {
            copy.values.insert(entry.id, now_datetime_string());
            copy.cond_cats.insert(entry.id);
        }
        let indices = visible_item_indices(&self.items, &self.view, section, &self.categories);
        let global_pos = indices.get(item).map(|&g| g + 1).unwrap_or(self.items.len());
        self.items.insert(global_pos, copy);
        let new_local = visible_item_indices(&self.items, &self.view, section, &self.categories)
            .iter().position(|&g| g == global_pos).unwrap_or(item);
        self.cursor = CursorPos::Item { section, item: new_local };
    }

    // ── Item Reposition (Item > Reposition) ──────────────────────────────────

    /// The visible row the item under the cursor would move to, or None when
    /// it is already at that end of its section.  Asked before the swap so
    /// that a nudge with nowhere to go can decline to be an undo step.
    fn item_move_target(&self, up: bool) -> Option<usize> {
        let CursorPos::Item { section, item } = self.cursor else { return None };
        let n = visible_item_indices(&self.items, &self.view, section,
                                     &self.categories).len();
        if up { item.checked_sub(1) } else { Some(item + 1).filter(|&i| i < n) }
    }

    /// Swap the item with its neighbour, up or down, within its own section,
    /// and carry the cursor along.  False when there was nowhere to go.
    ///
    /// A swap rather than a remove-and-insert, because a section is the items
    /// assigned to its category and not a stretch of `self.items`: two items of
    /// one section can trade places without touching the order any other
    /// section sees.
    ///
    /// The neighbour is the *visible* one.  With done items hidden, one sitting
    /// between the two keeps its own slot and so ends up on the far side of the
    /// moved item.  That is invisible either way, and the alternative would be
    /// a move that depends on rows the user cannot see.
    ///
    /// Touches nothing but `self.items` and `self.cursor`, and pushes no undo
    /// step: both callers below decide for themselves what one edit is.
    fn item_swap_step(&mut self, up: bool) -> bool {
        let Some(other) = self.item_move_target(up) else { return false };
        let CursorPos::Item { section, item } = self.cursor else { return false };
        let vis = visible_item_indices(&self.items, &self.view, section, &self.categories);
        let (Some(&a), Some(&b)) = (vis.get(item), vis.get(other)) else { return false };
        self.items.swap(a, b);
        self.cursor = CursorPos::Item { section, item: other };
        true
    }

    /// Walk the item under the cursor to visible row `target`, one swap at a
    /// time.  The guard is `item_swap_step` returning false: a target that
    /// cannot be reached stops the walk instead of spinning.
    fn item_walk_to(&mut self, target: usize) {
        while let CursorPos::Item { item, .. } = self.cursor {
            if item == target { break; }
            if !self.item_swap_step(item > target) { break; }
        }
    }

    // ── The sticky mode: one walk is one edit ────────────────────────────────

    /// Enter move mode, where j/k and the arrows walk the item up and down its
    /// own section until Enter keeps it or Esc puts it back.
    ///
    /// The whole walk is a single edit.  Nothing reaches the undo stack while
    /// the item is in flight, which is what lets Esc abandon the walk: there is
    /// nothing to take back, only an item to walk home.  Ctrl+k and Ctrl+j
    /// nudge without the mode and are one undo step each -- see `item_nudge`.
    pub fn item_begin_move(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        if self.col_cursor != 0 { return; }
        let CursorPos::Item { item, .. } = self.cursor else { return };
        self.mode = Mode::ItemMove { origin: item };
    }

    /// Enter: keep the item where the walk left it, as one undo step.
    ///
    /// That step has to hold the arrangement as it stood *before* the walk, and
    /// the only copy of it is the one we can rebuild.  Walking the item back to
    /// `origin` rebuilds it exactly: every step was a swap with a neighbour, so
    /// the others kept their relative order throughout and the arrangement is
    /// fixed by where the travelling item sits.  Put it back, snapshot that,
    /// walk it out again.
    ///
    /// A walk that ended where it began changed nothing and is not an edit.
    pub fn item_move_confirm(&mut self) {
        let Mode::ItemMove { origin } = self.mode else { return };
        self.mode = Mode::Normal;
        let CursorPos::Item { item: dest, .. } = self.cursor else { return };
        if dest == origin { return; }
        self.item_walk_to(origin);
        self.push_undo();
        self.item_walk_to(dest);
    }

    /// Esc: abandon the walk and put the item back on the row it started on.
    /// Nothing reaches the undo stack, because nothing is left changed.
    pub fn item_move_cancel(&mut self) {
        let Mode::ItemMove { origin } = self.mode else { return };
        self.mode = Mode::Normal;
        self.item_walk_to(origin);
    }

    fn item_move(&mut self, up: bool) {
        if !matches!(self.mode, Mode::ItemMove { .. }) { return; }
        self.item_swap_step(up);
    }

    pub fn item_move_up(&mut self)   { self.item_move(true);  }
    pub fn item_move_down(&mut self) { self.item_move(false); }

    // ── The nudge: one key is one edit ───────────────────────────────────────

    /// Ctrl+k / Ctrl+j and Ctrl+Up / Ctrl+Down on the View screen: one row per
    /// press, one undo step per row, no mode.  The same pair the Category
    /// Manager and the View Manager already use to reorder what is under the
    /// cursor -- items were the one reorderable thing without it.
    ///
    /// Same two preconditions as the mode, because it is the same move: the
    /// main column, on an item.  A nudge with nowhere to go is not an undo
    /// step, so a Ctrl+k held at the top of a section leaves the stack alone.
    fn item_nudge(&mut self, up: bool) {
        if !matches!(self.mode, Mode::Normal) { return; }
        if self.col_cursor != 0 { return; }
        if !matches!(self.cursor, CursorPos::Item { .. }) { return; }
        if self.item_move_target(up).is_none() { return; }
        self.push_undo();
        self.item_swap_step(up);
    }

    pub fn item_nudge_up(&mut self)   { self.item_nudge(true);  }
    pub fn item_nudge_down(&mut self) { self.item_nudge(false); }

    pub fn item_open_confirm_delete(&mut self) {
        if self.col_cursor != 0 { return; }
        if !matches!(self.cursor, CursorPos::Item { .. }) { return; }
        if !matches!(self.mode, Mode::Normal) { return; }
        self.mode = Mode::ConfirmDeleteItem { yes: true };
    }

    pub fn item_confirm_delete_toggle(&mut self) {
        if let Mode::ConfirmDeleteItem { yes } = &mut self.mode {
            *yes = !*yes;
        }
    }

    pub fn item_confirm_delete_confirm(&mut self) {
        if let Mode::ConfirmDeleteItem { yes } = self.mode {
            self.mode = Mode::Normal;
            if yes { self.item_remove(); }
        }
    }

    pub fn item_confirm_delete_cancel(&mut self) {
        if matches!(self.mode, Mode::ConfirmDeleteItem { .. }) {
            self.mode = Mode::Normal;
        }
    }

    pub fn item_open_confirm_discard(&mut self) {
        if self.col_cursor != 0 { return; }
        if !matches!(self.cursor, CursorPos::Item { .. }) { return; }
        if !matches!(self.mode, Mode::Normal) { return; }
        self.mode = Mode::ConfirmDiscardItem { yes: true };
    }

    pub fn item_confirm_discard_toggle(&mut self) {
        if let Mode::ConfirmDiscardItem { yes } = &mut self.mode {
            *yes = !*yes;
        }
    }

    pub fn item_confirm_discard_confirm(&mut self) {
        if let Mode::ConfirmDiscardItem { yes } = self.mode {
            self.mode = Mode::Normal;
            if yes { self.item_discard(); }
        }
    }

    pub fn item_confirm_discard_cancel(&mut self) {
        if matches!(self.mode, Mode::ConfirmDiscardItem { .. }) {
            self.mode = Mode::Normal;
        }
    }

    /// Remove the item entirely from the global pool (all category assignments discarded).
    fn item_discard(&mut self) {
        self.push_undo();
        let (s, i) = match self.cursor {
            CursorPos::Item { section, item } => (section, item),
            _ => return,
        };
        let Some(gi) = self.global_item_idx(s, i) else { return; };
        let count = visible_item_indices(&self.items, &self.view, s, &self.categories).len();
        self.items.remove(gi);
        self.cursor = if i + 1 < count {
            CursorPos::Item { section: s, item: i }
        } else if i > 0 {
            CursorPos::Item { section: s, item: i - 1 }
        } else {
            CursorPos::SectionHead(s)
        };
        self.clamp_cursor_to_visible();
    }

    // ── Item Properties modal ─────────────────────────────────────────────────

    pub fn item_open_props(&mut self) {
        if self.col_cursor != 0 { return; }
        if !matches!(self.mode, Mode::Normal) { return; }
        if let CursorPos::Item { section, item } = self.cursor {
            if let Some(gi) = self.global_item_idx(section, item) {
                self.item_props_start = Some(ItemPropsStart {
                    snap:       self.snapshot(),
                    dirty:      self.dirty,
                    undo_depth: self.undo_stack.len(),
                    save_depth: self.save_depth,
                });
                self.mode = Mode::ItemProps { gi, cursor: 0, edit_buf: None };
            }
        }
    }

    pub fn item_props_cancel(&mut self) {
        match &mut self.mode {
            // If editing text in-place, Esc cancels only the edit, not the whole modal.
            Mode::ItemProps { edit_buf, .. } if edit_buf.is_some() => {
                *edit_buf = None;
            }
            Mode::ItemProps { .. } => {
                self.mode = Mode::Normal;
                let Some(start) = self.item_props_start.take() else { return };
                self.apply_snapshot(start.snap);
                self.undo_stack.truncate(start.undo_depth);
                self.redo_stack.clear();
                self.save_depth = start.save_depth;
                self.dirty      = start.dirty;
            }
            _ => {}
        }
    }

    /// ENTER: leave the box and keep what was done in it.
    ///
    /// The box footer has said "Press ENTER when done" all along, and Agenda's
    /// own rule is that ENTER leaves a box and accepts its changes -- but the
    /// key was bound to the text editor instead, so Esc was the only way out
    /// and the only way out had to accept.  That is why Esc could not cancel:
    /// making it cancel without this would have left no way to keep a removal.
    /// F2 and `i` still open the editor, which is where that verb belongs.
    pub fn item_props_accept(&mut self) {
        if !matches!(self.mode, Mode::ItemProps { .. }) { return; }
        self.item_props_start = None;
        self.mode = Mode::Normal;
    }

    /// Enter in-place text edit for the Item text field (cursor == 0).
    pub fn item_props_begin_text_edit(&mut self) {
        if let Mode::ItemProps { gi, cursor, edit_buf } = &mut self.mode {
            if *cursor != 0 { return; }
            if edit_buf.is_some() { return; }
            let text = self.items.get(*gi)
                .map(|it| it.text.clone()).unwrap_or_default();
            // Caret on the first character; see `col_props_begin_edit`.
            *edit_buf = Some((text, 0, 0));
        }
    }

    pub fn item_props_text_confirm(&mut self) {
        let (gi, buf) = match &self.mode {
            Mode::ItemProps { gi, edit_buf: Some((buf, _, _)), .. } => (*gi, buf.clone()),
            _ => return,
        };
        let trimmed = buf.clone();
        if !trimmed.is_empty() {
            if let Some(item) = self.items.get_mut(gi) {
                item.text = trimmed;
            }
        }
        if let Mode::ItemProps { edit_buf, .. } = &mut self.mode {
            *edit_buf = None;
        }
    }

    /// Build sorted assigned-category list: (cat_id, name, kind, stored_value).
    pub fn item_props_assigned(&self, gi: usize) -> Vec<(usize, String, CategoryKind, String)> {
        let flat = flatten_cats(&self.categories);
        let item = match self.items.get(gi) { Some(it) => it, None => return vec![] };
        let mut list: Vec<(usize, String, CategoryKind, String)> = item.values.keys()
            .filter_map(|id| flat.iter().find(|e| e.id == *id).map(|e|
                (*id, e.name.clone(), e.kind, item.values[id].clone())
            ))
            .collect();
        list.sort_by(|a, b| a.1.cmp(&b.1));
        list
    }

    pub fn item_props_max_cursor(&self, gi: usize) -> usize {
        let n = self.item_props_assigned(gi).len();
        let last_fixed = ITEM_PROPS_FIXED_FIELDS - 1;   // Statistics
        if n == 0 { last_fixed } else { last_fixed + n }
    }

    pub fn item_props_cursor_up(&mut self) {
        if let Mode::ItemProps { cursor, .. } = &mut self.mode {
            if *cursor > 0 { *cursor -= 1; }
        }
    }

    pub fn item_props_cursor_down(&mut self) {
        let (gi, cur) = match &self.mode {
            Mode::ItemProps { gi, cursor, .. } => (*gi, *cursor),
            _ => return,
        };
        let max = self.item_props_max_cursor(gi);
        if let Mode::ItemProps { cursor, .. } = &mut self.mode {
            if cur < max { *cursor = cur + 1; }
        }
    }

    /// gg, Ctrl+Home -- Item text, the first field.
    pub fn item_props_cursor_home(&mut self) {
        if let Mode::ItemProps { cursor, .. } = &mut self.mode { *cursor = 0; }
    }

    /// G, Ctrl+End -- the last assigned category, or Statistics if there are none.
    pub fn item_props_cursor_end(&mut self) {
        let gi = match &self.mode { Mode::ItemProps { gi, .. } => *gi, _ => return };
        let max = self.item_props_max_cursor(gi);
        if let Mode::ItemProps { cursor, .. } = &mut self.mode { *cursor = max; }
    }

    /// Every cursor position the dialog is showing, in order, for H/M/L. The
    /// fixed fields are always drawn; the assigned list below them contributes
    /// whichever slice its scroll offset has brought into view, so once that
    /// list scrolls the visible set has a gap in it and is not a range.
    ///
    /// H/M/L shared the list-absolute home/end until this commit, so they were
    /// twins of gg and G rather than keys about the window.
    fn item_props_visible(&self) -> Vec<usize> {
        let gi = match &self.mode { Mode::ItemProps { gi, .. } => *gi, _ => return Vec::new() };
        let max    = self.item_props_max_cursor(gi);
        let fixed  = ITEM_PROPS_FIXED_FIELDS;
        let list_h = self.list_view.rows().saturating_sub(fixed);
        let off    = self.list_view.offset();
        let mut v: Vec<usize> = (0..fixed).filter(|&c| c <= max).collect();
        v.extend((off..off + list_h).map(|i| fixed + i).filter(|&c| c <= max));
        v
    }
    pub fn item_props_cursor_screen_top(&mut self) {
        let c = self.item_props_visible().first().copied();
        if let (Some(c), Mode::ItemProps { cursor, .. }) = (c, &mut self.mode) { *cursor = c; }
    }
    pub fn item_props_cursor_screen_mid(&mut self) {
        let v = self.item_props_visible();
        let c = v.get(v.len() / 2).copied();
        if let (Some(c), Mode::ItemProps { cursor, .. }) = (c, &mut self.mode) { *cursor = c; }
    }
    pub fn item_props_cursor_screen_bot(&mut self) {
        let c = self.item_props_visible().last().copied();
        if let (Some(c), Mode::ItemProps { cursor, .. }) = (c, &mut self.mode) { *cursor = c; }
    }

    pub fn item_props_cursor_pgup(&mut self) {
        let page = self.list_view.rows();
        if let Mode::ItemProps { cursor, .. } = &mut self.mode {
            *cursor = cursor.saturating_sub(page);
        }
    }

    pub fn item_props_cursor_pgdn(&mut self) {
        let page = self.list_view.rows();
        let (gi, cur) = match &self.mode {
            Mode::ItemProps { gi, cursor, .. } => (*gi, *cursor),
            _ => return,
        };
        let max = self.item_props_max_cursor(gi);
        if let Mode::ItemProps { cursor, .. } = &mut self.mode {
            *cursor = (cur + page).min(max);
        }
    }

    /// F2/Enter: act on the current field.
    /// - Item text: close and begin edit
    /// - Note: close and open note editor
    /// - Assigned Date category (4+): close and open calendar if column exists
    // ── Item Properties: what Edit and Choices mean on each row ──────────────
    //
    // The first dialog to answer for its own F2 and F3 rather than leaving the
    // bar to claim both on every row.  One predicate per verb, asked of the
    // same state the key is dispatched on, so the label, the binding and the
    // menu entry cannot drift -- the shape the Default cell already uses.
    //
    // The dialog is four fixed rows -- the item's text, Note, Note file,
    // Statistics -- and then the assignments.  F2 has an editor behind three
    // kinds of row and nothing behind the rest: the text, the note, and a Date
    // assignment, which it edits by handing the row to the column calendar and
    // so needs that category to be a column of this view as well.  Note file
    // and Statistics are readouts, and a non-Date assignment has no editor of
    // its own.  `Edit` was named on all of them and did nothing on three.
    pub fn item_props_can_edit(&self) -> bool {
        let (gi, cur) = match &self.mode {
            Mode::ItemProps { gi, cursor, .. } => (*gi, *cursor),
            _ => return false,
        };
        match cur {
            0 | 1 => true,
            c if c >= ITEM_PROPS_FIXED_FIELDS => {
                let list = self.item_props_assigned(gi);
                match list.get(c - ITEM_PROPS_FIXED_FIELDS) {
                    Some((cat_id, _, CategoryKind::Date, _)) =>
                        self.cur_cols().iter().any(|col| col.cat_id == *cat_id),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// F3 acts on every row of this dialog, so the label is honest throughout:
    /// the note on the Note row, and the Assignment Profile -- which is what
    /// Agenda's own F3 opens in the main column -- on all the others.  It is a
    /// predicate rather than a bare `true` because the menu entry has to ask
    /// something, and because the answer stops being yes the moment a row here
    /// gains a chooser of its own.
    /// F3 answers on every row but the Note: elsewhere it opens the Assignment
    /// Profile, which is a real list of categories.
    pub fn item_props_can_choose(&self) -> bool {
        matches!(self.mode, Mode::ItemProps { .. })
            && !matches!(self.mode, Mode::ItemProps { cursor: 1, .. })
    }

    pub fn item_props_edit(&mut self) {
        // The predicate is the single truth: without this, F2 on Note file, on
        // Statistics, or on an assignment with no calendar behind it was a key
        // the bar named and nothing answered.
        if !self.item_props_can_edit() { return; }
        let (gi, cur) = match &self.mode {
            Mode::ItemProps { gi, cursor, .. } => (*gi, *cursor),
            _ => return,
        };
        match cur {
            0 => { self.item_props_begin_text_edit(); return; }
            1 => { self.pending_note = Some(NoteTarget::Item(gi)); }
            c if c >= 4 => {
                let list = self.item_props_assigned(gi);
                if let Some((cat_id, _, kind, _)) = list.get(c - 4) {
                    if *kind == CategoryKind::Date {
                        if let Some(col_idx) = self.cur_cols().iter().position(|c| c.cat_id == *cat_id) {
                            self.item_props_start = None;   // handed to the calendar
                            self.mode = Mode::Normal;
                            self.set_col_cursor(col_idx + 1);
                            self.col_open_calendar();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// F3: Note field → open note editor (modal stays open); other fields → open Assignment Profile.
    /// SPACE: open the secondary box behind an ellipsis setting.
    ///
    /// Agenda gives an ellipsis setting Space the way it gives a list setting
    /// F3: "If the setting displays an ellipsis, press the Spacebar to display
    /// a secondary box."  The Note row is the one here with a box behind it.
    /// Item statistics draws an ellipsis too, but beeswax has no statistics
    /// box to open, so Space has nothing to do on that row yet.
    pub fn item_props_open_ellipsis(&mut self) {
        let (gi, cur) = match &self.mode {
            Mode::ItemProps { gi, cursor, .. } => (*gi, *cursor),
            _ => return,
        };
        if cur == 1 {
            self.pending_note = Some(NoteTarget::Item(gi));
        }
    }

    pub fn item_props_choices(&mut self) {
        let cur = match &self.mode {
            Mode::ItemProps { cursor, .. } => *cursor,
            _ => return,
        };
        // The Note row is an ellipsis setting, not a list.  F3 used to open the
        // very editor F2 opens, which named a key Choices and gave it nothing
        // to choose; Space opens that box now.
        if cur == 1 { return; }
        self.item_props_start = None;   // handed to the Assignment Profile
        self.mode = Mode::Normal;
        self.assign_open();
    }

    /// Del: remove the selected assignment (only valid when cursor >= 4).
    pub fn item_props_remove(&mut self) {
        let (gi, cur) = match &self.mode {
            Mode::ItemProps { gi, cursor, .. } => (*gi, *cursor),
            _ => return,
        };
        if cur < 4 { return; }
        self.push_undo();
        let list = self.item_props_assigned(gi);
        if let Some((cat_id, _, _, _)) = list.get(cur - 4) {
            let cat_id = *cat_id;
            if let Some(item) = self.items.get_mut(gi) {
                item.values.remove(&cat_id);
                item.cond_cats.remove(&cat_id);
            }
        }
        let new_max = self.item_props_max_cursor(gi);
        if let Mode::ItemProps { cursor, .. } = &mut self.mode {
            *cursor = (*cursor).min(new_max);
        }
    }

    /// Remove the currently focused item from its section and adjust the cursor.
    /// Toggle the "Done" timestamp on the current item.
    pub fn item_mark_done(&mut self) {
        let CursorPos::Item { section, item } = self.cursor else { return; };
        let Some(gi) = self.global_item_idx(section, item) else { return; };
        let flat = flatten_cats(&self.categories);
        let Some(done) = flat.iter().find(|c| c.name == "Done") else { return; };
        let done_id = done.id;
        // After the guards.  F4 on a section head returns at the first of them,
        // and a step that records no change still spends the Ctrl+Z that comes
        // looking for the last real one -- the key does nothing, visibly, and
        // quietly costs an undo.
        self.push_undo();
        if self.items[gi].values.remove(&done_id).is_none() {
            self.items[gi].values.insert(done_id, now_datetime_string());
        }
        self.clamp_cursor_to_visible();
        self.sort_after_item_change();
    }

    // ── Section sort ──────────────────────────────────────────────────────────

    /// Physically reorder the items belonging to `sec_idx` according to the
    /// section's sort criteria.  Items at other sections are unaffected.
    /// The cursor is updated to follow the item it was on (by item ID).
    pub fn apply_section_sort(&mut self, sec_idx: usize) {
        if sec_idx >= self.view.sections.len() { return; }
        let eff_primary_on = effective_sort(&self.view.sections[sec_idx], &self.view).1;
        if eff_primary_on == SortOn::None { return; }

        // Natural (physical) order of global indices for this section.
        let natural = section_item_indices(&self.items, &self.view, sec_idx, &self.categories);
        if natural.len() < 2 { return; }

        // Desired order according to sort criteria.
        let sorted = section_item_indices_sorted(&self.items, &self.view, sec_idx, &self.categories);

        // Save the ID of the item under the cursor so we can restore it.
        // cursor.item is always an index into visible_item_indices (not section_item_indices),
        // so we must use visible_item_indices here to look up the correct item ID.
        let cursor_item_id = match &self.cursor {
            CursorPos::Item { section, item } if *section == sec_idx => {
                visible_item_indices(&self.items, &self.view, sec_idx, &self.categories)
                    .get(*item).map(|&gi| self.items[gi].id)
            }
            _ => None,
        };

        // Open modals hold global item indices, which the rearrange below
        // invalidates; remember their items by ID so they can be re-found.
        let assign_item_id = match &self.assign_mode {
            AssignMode::Profile { gi, .. } => self.items.get(*gi).map(|it| it.id),
            _ => None,
        };
        let props_item_id = match &self.mode {
            Mode::ItemProps { gi, .. } => self.items.get(*gi).map(|it| it.id),
            _ => None,
        };

        // Rearrange: copy items in `sorted` order into the slots `natural` occupies.
        let sorted_items: Vec<Item> = sorted.iter().map(|&gi| self.items[gi].clone()).collect();
        for (slot, item) in natural.iter().zip(sorted_items) {
            self.items[*slot] = item;
        }

        // Restore cursor position using visible basis (same as cursor.item index space).
        if let Some(id) = cursor_item_id {
            let new_vis = visible_item_indices(&self.items, &self.view, sec_idx, &self.categories);
            if let Some(new_local) = new_vis.iter().position(|&gi| self.items[gi].id == id) {
                self.cursor = CursorPos::Item { section: sec_idx, item: new_local };
            }
        }
        if let Some(id) = assign_item_id {
            if let Some(new_gi) = self.items.iter().position(|it| it.id == id) {
                if let AssignMode::Profile { gi, .. } = &mut self.assign_mode { *gi = new_gi; }
            }
        }
        if let Some(id) = props_item_id {
            if let Some(new_gi) = self.items.iter().position(|it| it.id == id) {
                if let Mode::ItemProps { gi, .. } = &mut self.mode { *gi = new_gi; }
            }
        }
    }

    /// Re-sort the cursor's section when it is set to sort as items are entered.
    /// Call after anything that changes an item's data: not only the text edit
    /// ENTER confirms, but column values, assignments and Done as well.
    fn sort_after_item_change(&mut self) {
        let sec_idx = match &self.cursor {
            CursorPos::SectionHead(s)       => *s,
            CursorPos::Item { section, .. } => *section,
        };
        if sec_idx >= self.view.sections.len() { return; }
        if effective_sort(&self.view.sections[sec_idx], &self.view).0 == SortNewItems::WhenEntered {
            self.apply_section_sort(sec_idx);
        }
    }

    /// Sort the current section immediately (Alt-S, "On demand").
    pub fn sec_sort_now(&mut self) {
        self.push_undo();
        let sec_idx = match &self.cursor {
            CursorPos::SectionHead(s)        => *s,
            CursorPos::Item { section, .. }  => *section,
        };
        self.apply_section_sort(sec_idx);
    }

    /// Sort every section in the view. One push_undo for the lot, so a single
    /// undo puts the whole view back; sorting section by section would leave
    /// the user pressing u once per section to get there.
    pub fn sec_sort_all(&mut self) {
        self.push_undo();
        for sec_idx in 0..self.view.sections.len() {
            self.apply_section_sort(sec_idx);
        }
    }

    pub fn item_remove(&mut self) {
        let (s, i) = match self.cursor {
            CursorPos::Item { section, item } => (section, item),
            _ => return,
        };
        if s >= self.view.sections.len() { return; }
        let Some(gi) = self.global_item_idx(s, i) else { return; };
        self.push_undo();

        // Count visible items in the section before removal (same basis as the cursor index).
        let count = visible_item_indices(&self.items, &self.view, s, &self.categories).len();

        // Remove all category assignments that place this item in section s.
        let sec_cat_id = self.view.sections[s].cat_id;
        let mut parent_map = HashMap::new();
        build_cat_maps(&self.categories, None, &mut parent_map, &mut HashMap::new());
        let to_remove: Vec<usize> = self.items[gi].values.keys()
            .copied()
            .filter(|&k| is_under_map(k, sec_cat_id, &parent_map))
            .collect();
        for k in &to_remove {
            self.items[gi].values.remove(k);
            self.items[gi].cond_cats.remove(k);
        }

        // Only discard the item entirely when it has no remaining assignments.
        if self.items[gi].values.is_empty() {
            self.items.remove(gi);
        }

        // Prefer moving down to the next item (which slides into position i).
        // Fall back to the item above if we just removed the last one.
        self.cursor = if i + 1 < count {
            CursorPos::Item { section: s, item: i }
        } else if i > 0 {
            CursorPos::Item { section: s, item: i - 1 }
        } else {
            CursorPos::SectionHead(s)
        };
        self.clamp_cursor_to_visible();
    }

    /// Column Reposition (View > Column > Reposition): h/l and the arrows walk
    /// the column across the row, bare, until Enter or Esc.
    pub fn col_begin_move(&mut self) {
        if self.col_cursor == 0 || self.cur_cols().is_empty() { return; }
        if !matches!(self.col_mode, ColMode::Normal) { return; }
        // Taken before the first step: what Esc puts back, and what tells a real
        // move from a walk that wandered off and came home again.
        self.sync_cursor_to_view();
        self.col_move_start = Some(ColMoveStart { snap: self.snapshot(), dirty: self.dirty });
        self.col_mode = ColMode::Move;
    }

    /// Enter: keep the column where the walk left it, and record the walk as the
    /// one edit it was -- or as no edit at all, if the layout it ends in is the
    /// layout it began in.
    pub fn col_move_confirm(&mut self) {
        self.col_mode = ColMode::Normal;
        let Some(start) = self.col_move_start.take() else { return };
        if col_shape(&start.snap.view) == col_shape(&self.view) { return; }
        // The pre-walk state, pushed after the fact: only the end of the walk
        // can say whether there was an edit to record.  See cat_move_confirm.
        self.push_undo_snapshot(start.snap);
    }

    /// Esc: put the column back where the walk started, as Esc does in the item
    /// and category Repositions.  Leaves the undo stack alone -- nothing
    /// happened, so there is nothing to undo.
    pub fn col_move_cancel(&mut self) {
        if !matches!(self.col_mode, ColMode::Move) { return; }
        self.col_mode = ColMode::Normal;
        let Some(start) = self.col_move_start.take() else { return };
        let dirty = start.dirty;
        // apply_snapshot restores col_cursor and the whole view, and resets
        // col_mode itself; only the dirty flag has to be put back by hand,
        // because undo's restore marks it and an abort changed nothing.
        self.apply_snapshot(start.snap);
        self.dirty = dirty;
    }

    // ── Quick-add column (Alt-l / Alt-h) ─────────────────────────────────────

    pub fn col_quick_add(&mut self, position: ColPos) {
        if !matches!(self.mode, Mode::Normal) { return; }
        let flat = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        self.col_mode = ColMode::QuickAdd { position, picker_cursor: 0, picker_scroll: 0, confirm_delete: false };
    }

    pub fn col_quick_add_up(&mut self) {
        if let ColMode::QuickAdd { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if *picker_cursor > 0 {
                *picker_cursor -= 1;
                if *picker_cursor < *picker_scroll { *picker_scroll = *picker_cursor; }
            }
        }
    }

    pub fn col_quick_add_down(&mut self) {
        let len = flatten_cats(&self.categories).len();
        let vis = self.list_view.rows();
        if let ColMode::QuickAdd { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if *picker_cursor + 1 < len {
                *picker_cursor += 1;
                if *picker_cursor >= *picker_scroll + vis { *picker_scroll = *picker_cursor + 1 - vis; }
            }
        }
    }

    pub fn col_quick_add_pgup(&mut self) {
        let page = self.list_view.rows();
        if let ColMode::QuickAdd { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            *picker_cursor = picker_cursor.saturating_sub(page);
            *picker_scroll = picker_scroll.saturating_sub(page);
        }
    }

    pub fn col_quick_add_pgdn(&mut self) {
        let page = self.list_view.rows();
        let vis  = page;
        let len = flatten_cats(&self.categories).len();
        if let ColMode::QuickAdd { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if len > 0 {
                *picker_cursor = (*picker_cursor + page).min(len - 1);
                if *picker_cursor >= *picker_scroll + vis { *picker_scroll = *picker_cursor + 1 - vis; }
            }
        }
    }

    pub fn col_quick_add_home(&mut self) {
        if let ColMode::QuickAdd { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            *picker_cursor = 0;
            *picker_scroll = 0;
        }
    }
    pub fn col_quick_add_end(&mut self) {
        let len = flatten_cats(&self.categories).len();
        let vis = self.list_view.rows();
        if let ColMode::QuickAdd { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if len > 0 {
                *picker_cursor = len - 1;
                *picker_scroll = picker_cursor.saturating_sub(vis.saturating_sub(1));
            }
        }
    }
    pub fn col_quick_add_screen_top(&mut self) {
        let vis = self.list_view.rows();
        if let ColMode::QuickAdd { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            *picker_cursor = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
        }
    }
    pub fn col_quick_add_screen_mid(&mut self) {
        let len = flatten_cats(&self.categories).len();
        let vis = self.list_view.rows();
        if let ColMode::QuickAdd { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            let start = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
            *picker_cursor = (start + vis / 2).min(len.saturating_sub(1));
        }
    }
    pub fn col_quick_add_screen_bot(&mut self) {
        let len = flatten_cats(&self.categories).len();
        let vis = self.list_view.rows();
        if let ColMode::QuickAdd { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            let start = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
            *picker_cursor = (start + vis.saturating_sub(1)).min(len.saturating_sub(1));
        }
    }

    pub fn col_quick_add_confirm(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; } // don't confirm mid-create
        self.push_undo();
        let (position, picker_cursor) = match &self.col_mode {
            ColMode::QuickAdd { position, picker_cursor, .. } => (*position, *picker_cursor),
            _ => return,
        };
        self.col_mode = ColMode::Normal;
        self.cat_search = None;
        let flat = flatten_cats(&self.categories);
        let Some(entry) = flat.get(picker_cursor) else { return };
        let name   = entry.name.clone();
        let cat_id = entry.id;
        let kind   = entry.kind;
        let width  = 12usize;
        let id     = self.alloc_id();
        let anchor = self.col_add_anchor(position);
        let at     = self.col_add_pos_here(anchor);
        let date_fmt = if kind == CategoryKind::Date { Some(self.date_defaults.clone()) } else { None };
        self.insert_col_all_sections(anchor,
            Column { id, name, cat_id, width, format: ColFormat::NameOnly, date_fmt, linked: true });
        self.set_col_cursor(at + 1);
    }

    pub fn col_quick_add_cancel(&mut self) {
        self.col_mode = ColMode::Normal;
        self.cat_state.mode = CatMode::Normal;
        self.cat_search = None;
    }

    pub fn col_quick_add_begin_delete(&mut self) {
        let flat = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        let pc = match &self.col_mode {
            ColMode::QuickAdd { picker_cursor, .. } => *picker_cursor,
            _ => return,
        };
        let entry = match flat.get(pc) {
            Some(e) => e,
            None => return,
        };
        // Guard: protected system categories and top-level category.
        if cat_is_protected(entry) { return; }
        let candidate_id = entry.id;
        // Guard: cannot delete the current section head or any of its ancestors.
        let section_head_cat_id = match &self.cursor {
            CursorPos::SectionHead(si) => self.view.sections.get(*si).map(|s| s.cat_id),
            CursorPos::Item { section, .. } => self.view.sections.get(*section).map(|s| s.cat_id),
        };
        if let Some(head_id) = section_head_cat_id {
            if cat_is_ancestor_or_equal(&flat, candidate_id, head_id) {
                return;
            }
        }
        if let ColMode::QuickAdd { confirm_delete, .. } = &mut self.col_mode {
            *confirm_delete = true;
        }
    }

    pub fn col_quick_add_delete_confirm(&mut self) {
        let pc = match &mut self.col_mode {
            ColMode::QuickAdd { confirm_delete, picker_cursor, .. } => {
                if !*confirm_delete { return; }
                *confirm_delete = false;
                *picker_cursor
            }
            _ => return,
        };
        // Sync so cat_delete operates on the picker's position.
        self.cat_state.cursor = pc;
        self.cat_delete();
        // Sync picker_cursor back (cat_delete may have clamped it).
        let new_cur = self.cat_state.cursor;
        if let ColMode::QuickAdd { picker_cursor, .. } = &mut self.col_mode {
            *picker_cursor = new_cur;
        }
    }

    pub fn col_quick_add_delete_cancel(&mut self) {
        if let ColMode::QuickAdd { confirm_delete, .. } = &mut self.col_mode {
            *confirm_delete = false;
        }
    }

    pub fn col_form_confirm(&mut self) {
        // Column head may not be blank.
        if matches!(&self.col_mode, ColMode::Form { head_cat_idx: None, .. }) { return; }
        self.push_undo();

        let old_mode = std::mem::replace(&mut self.col_mode, ColMode::Normal);
        if let ColMode::Form { head_cat_idx, width_buf, position, insert_in, .. } = old_mode {
            let flat   = flatten_cats(&self.categories);
            let flat_e = head_cat_idx.and_then(|i| flat.get(i));
            let name   = flat_e.map(|c| c.name.clone()).unwrap_or_default();
            let cat_id = flat_e.map(|c| c.id).unwrap_or(0);
            let width  = width_buf.trim().parse::<usize>().unwrap_or(12).max(1);
            let kind = flat_e.map(|c| c.kind).unwrap_or(CategoryKind::Standard);
            {
                let id = self.alloc_id();
                let anchor = self.col_add_anchor(position);
                let at     = self.col_add_pos_here(anchor);
                let date_fmt = if kind == CategoryKind::Date { Some(self.date_defaults.clone()) } else { None };
                // `linked: true` whichever scope this is.  The two settings are
                // not alternatives: `Insert in` says where the column appears
                // now, `linked` whether later edits travel.  A column added to
                // one section is still linked, so adding the same head to
                // another section later makes the two a unit.
                let col = Column { id, name, cat_id, width,
                                   format: ColFormat::NameOnly, date_fmt, linked: true };
                match insert_in {
                    ColScope::AllSections    => self.insert_col_all_sections(anchor, col),
                    ColScope::CurrentSection => self.insert_col_current_section(anchor, col),
                }
                self.set_col_cursor(at + 1);  // +1: 0=items column, 1..n=added columns
            }
        }
    }

    /// DEL: empty the width.  See `col_props_clear_field`.
    pub fn col_form_clear_field(&mut self) {
        if let ColMode::Form { active_field: ColFormField::Width, width_buf, width_cur,
                               editing: false, .. } = &mut self.col_mode
        {
            width_buf.clear();
            *width_cur = 0;
        }
    }

    /// F2 (EDIT) or `i`: open the width for digits.
    pub fn col_form_begin_edit(&mut self) {
        let ColMode::Form { active_field: ColFormField::Width, width_buf, .. } = &self.col_mode
            else { return };
        let before = width_buf.clone();
        if let ColMode::Form { editing, pre_edit, width_cur, .. } = &mut self.col_mode {
            // Caret on the first digit; see `col_props_begin_edit`.
            *width_cur = 0;
            *editing   = true;
            *pre_edit  = Some(before);
        }
    }

    pub fn col_form_editing(&self) -> bool {
        matches!(self.col_mode, ColMode::Form { editing: true, .. })
    }

    /// ENTER with the width open: keep it, and leave the form open.
    pub fn col_form_end_edit(&mut self) {
        if let ColMode::Form { editing, pre_edit, .. } = &mut self.col_mode {
            *editing  = false;
            *pre_edit = None;
        }
    }

    /// Esc with the width open: put it back, and leave the form open.
    pub fn col_form_cancel_edit(&mut self) {
        let Some(before) = (match &self.col_mode {
            ColMode::Form { pre_edit, .. } => pre_edit.clone(),
            _ => None,
        }) else { return };
        if let ColMode::Form { width_buf, width_cur, editing, pre_edit, .. } = &mut self.col_mode {
            *width_cur = before.chars().count();
            *width_buf = before;
            *editing   = false;
            *pre_edit  = None;
        }
    }

    pub fn col_form_cancel(&mut self) {
        self.col_mode = ColMode::Normal;
    }

    pub fn col_form_field_next(&mut self) {
        if let ColMode::Form { editing, pre_edit, .. } = &mut self.col_mode {
            *editing = false; *pre_edit = None;
        }
        if let ColMode::Form { active_field, .. } = &mut self.col_mode {
            *active_field = match active_field {
                ColFormField::Head     => ColFormField::Width,
                ColFormField::Width    => ColFormField::InsertIn,
                ColFormField::InsertIn => ColFormField::Position,
                ColFormField::Position => ColFormField::Head,
            };
        }
    }

    pub fn col_form_field_prev(&mut self) {
        if let ColMode::Form { editing, pre_edit, .. } = &mut self.col_mode {
            *editing = false; *pre_edit = None;
        }
        if let ColMode::Form { active_field, .. } = &mut self.col_mode {
            *active_field = match active_field {
                ColFormField::Head     => ColFormField::Position,
                ColFormField::Width    => ColFormField::Head,
                ColFormField::InsertIn => ColFormField::Width,
                ColFormField::Position => ColFormField::InsertIn,
            };
        }
    }

    pub fn col_open_choices(&mut self) {
        let active = match &self.col_mode {
            ColMode::Form { active_field, .. } => *active_field,
            _ => return,
        };
        if !matches!(active, ColFormField::Head | ColFormField::Position
                             | ColFormField::InsertIn) { return; }

        let old = std::mem::replace(&mut self.col_mode, ColMode::Normal);
        if let ColMode::Form { head_cat_idx, width_buf, width_cur, position, insert_in,
                               active_field, .. } = old {
            let (kind, picker_cursor) = match active_field {
                ColFormField::Head => {
                    let flat = flatten_cats(&self.categories);
                    let cur  = head_cat_idx.unwrap_or(0).min(flat.len().saturating_sub(1));
                    (ChoicesKind::Category, cur)
                }
                ColFormField::Position => {
                    let cur = match position { ColPos::Right => 0, ColPos::Left => 1 };
                    (ChoicesKind::Position, cur)
                }
                ColFormField::InsertIn => {
                    let cur = ColScope::ALL.iter().position(|s| *s == insert_in).unwrap_or(1);
                    (ChoicesKind::InsertIn, cur)
                }
                ColFormField::Width => unreachable!(),
            };
            self.col_mode = ColMode::Choices {
                head_cat_idx, width_buf, width_cur, position, insert_in, active_field,
                picker_cursor, picker_scroll: picker_cursor.saturating_sub(11), kind,
                confirm_delete: false,
            };
        }
    }

    /// Rows in the Choices picker's list. 0 when that picker is not open, which
    /// leaves every movement method a no-op, as the `if let` guards already ensure.
    fn col_choices_len(&self) -> usize {
        match &self.col_mode {
            ColMode::Choices { kind: ChoicesKind::Category, .. } => flatten_cats(&self.categories).len(),
            ColMode::Choices { kind: ChoicesKind::Position, .. } => 2,
            ColMode::Choices { kind: ChoicesKind::InsertIn, .. } => ColScope::ALL.len(),
            _ => 0,
        }
    }

    pub fn col_choices_up(&mut self) {
        if let ColMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if *picker_cursor > 0 {
                *picker_cursor -= 1;
                if *picker_cursor < *picker_scroll { *picker_scroll = *picker_cursor; }
            }
        }
    }

    pub fn col_choices_down(&mut self) {
        let list_len = self.col_choices_len();
        let vis = self.list_view.rows();
        if let ColMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if *picker_cursor + 1 < list_len {
                *picker_cursor += 1;
                if *picker_cursor >= *picker_scroll + vis { *picker_scroll = *picker_cursor + 1 - vis; }
            }
        }
    }
    pub fn col_choices_pgup(&mut self) {
        let page = self.list_view.rows();
        if let ColMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            *picker_cursor = picker_cursor.saturating_sub(page);
            *picker_scroll = picker_scroll.saturating_sub(page);
        }
    }
    pub fn col_choices_pgdn(&mut self) {
        let page = self.list_view.rows();
        let vis  = page;
        let list_len = self.col_choices_len();
        if let ColMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if list_len > 0 {
                *picker_cursor = (*picker_cursor + page).min(list_len - 1);
                if *picker_cursor >= *picker_scroll + vis { *picker_scroll = *picker_cursor + 1 - vis; }
            }
        }
    }
    pub fn col_choices_home(&mut self) {
        if let ColMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            *picker_cursor = 0;
            *picker_scroll = 0;
        }
    }
    pub fn col_choices_end(&mut self) {
        let list_len = self.col_choices_len();
        let vis = self.list_view.rows();
        if let ColMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if list_len > 0 {
                *picker_cursor = list_len - 1;
                *picker_scroll = picker_cursor.saturating_sub(vis.saturating_sub(1));
            }
        }
    }
    pub fn col_choices_screen_top(&mut self) {
        let vis = self.list_view.rows();
        if let ColMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            *picker_cursor = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
        }
    }
    pub fn col_choices_screen_mid(&mut self) {
        let list_len = self.col_choices_len();
        let vis = self.list_view.rows();
        if let ColMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            let start = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
            *picker_cursor = (start + vis / 2).min(list_len.saturating_sub(1));
        }
    }
    pub fn col_choices_screen_bot(&mut self) {
        let list_len = self.col_choices_len();
        let vis = self.list_view.rows();
        if let ColMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            let start = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
            *picker_cursor = (start + vis.saturating_sub(1)).min(list_len.saturating_sub(1));
        }
    }

    pub fn col_choices_confirm(&mut self) {
        let old = std::mem::replace(&mut self.col_mode, ColMode::Normal);
        if let ColMode::Choices { head_cat_idx, picker_cursor, width_buf, width_cur,
                                  position, insert_in, active_field, kind, .. } = old {
            let (new_head, new_pos, new_scope) = match kind {
                ChoicesKind::Category => (Some(picker_cursor), position, insert_in),
                ChoicesKind::Position => {
                    let p = if picker_cursor == 0 { ColPos::Right } else { ColPos::Left };
                    (head_cat_idx, p, insert_in)
                }
                ChoicesKind::InsertIn => {
                    let sc = ColScope::ALL.get(picker_cursor).copied()
                                          .unwrap_or(ColScope::AllSections);
                    (head_cat_idx, position, sc)
                }
            };
            self.col_mode = ColMode::Form {
                head_cat_idx: new_head, width_buf, width_cur,
                position: new_pos, insert_in: new_scope, active_field,
                // Coming back from the list leaves nothing open for text.
                editing: false, pre_edit: None,
            };
        }
    }

    pub fn col_choices_cancel(&mut self) {
        let old = std::mem::replace(&mut self.col_mode, ColMode::Normal);
        if let ColMode::Choices { head_cat_idx, width_buf, width_cur, position, insert_in,
                                  active_field, .. } = old {
            self.col_mode = ColMode::Form { head_cat_idx, width_buf, width_cur, position, insert_in,
                                            active_field, editing: false, pre_edit: None };
        }
    }

    /// Del in the Choices picker — ask before discarding the highlighted category.
    /// Inert for categories that cannot be deleted, so nothing is asked in vain.
    pub fn col_choices_begin_delete(&mut self) {
        let flat = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        let pc = match &self.col_mode {
            ColMode::Choices { kind: ChoicesKind::Category, picker_cursor, .. } => *picker_cursor,
            _ => return,
        };
        let Some(entry) = flat.get(pc) else { return };
        // Guard: protected system categories.
        if cat_is_protected(entry) { return; }
        let candidate_id = entry.id;
        // Guard: the current section's head category, and any of its ancestors,
        // would pull the view out from under the cursor.
        let section_head_cat_id = match &self.cursor {
            CursorPos::SectionHead(si)      => self.view.sections.get(*si).map(|s| s.cat_id),
            CursorPos::Item { section, .. } => self.view.sections.get(*section).map(|s| s.cat_id),
        };
        if let Some(head_id) = section_head_cat_id {
            if cat_is_ancestor_or_equal(&flat, candidate_id, head_id) { return; }
        }
        if let ColMode::Choices { confirm_delete, .. } = &mut self.col_mode {
            *confirm_delete = true;
        }
    }

    pub fn col_choices_delete_confirm(&mut self) {
        let pc = match &self.col_mode {
            ColMode::Choices { confirm_delete, picker_cursor, .. } => {
                if !*confirm_delete { return; }
                *picker_cursor
            }
            _ => return,
        };
        if let ColMode::Choices { confirm_delete, .. } = &mut self.col_mode {
            *confirm_delete = false;
        }
        self.cat_state.cursor = pc;
        self.cat_delete();
        let new_cur = self.cat_state.cursor;
        if let ColMode::Choices { picker_cursor, .. } = &mut self.col_mode {
            *picker_cursor = new_cur;
        }
    }

    pub fn col_choices_delete_cancel(&mut self) {
        if let ColMode::Choices { confirm_delete, .. } = &mut self.col_mode {
            *confirm_delete = false;
        }
    }

    /// The undo step one column move records.
    ///
    /// Called after each refusal rather than before, and not at all while a
    /// Reposition is holding the walk open -- `col_move_confirm` records that
    /// once at the end.  These two moves used to record nothing whatever, so a
    /// `u` pressed to take one back reached straight past it to the column's
    /// creation and deleted the column instead.
    fn col_move_undo(&mut self) {
        if self.col_move_start.is_none() { self.push_undo(); }
    }

    pub fn col_move_left(&mut self) {
        if self.col_cursor == 0 { return; }  // not on a column
        let lc = self.cur_left_count();
        // Crossing main boundary: first right col → last left col.  Tested
        // before "already leftmost", because with no left columns yet the
        // first right column IS the leftmost one, and crossing the main
        // section is the only move it has.
        if self.col_cursor == lc + 1 {
            self.col_move_undo();
            // The cursor's section alone -- see the note on `col_move_right`.
            let sec = self.cur_sec();
            if let Some(s) = self.view.sections.get_mut(sec) {
                s.left_count = (s.left_count + 1).min(s.columns.len());
            }
            return; // col_cursor unchanged; column is now classified as left
        }
        if self.col_cursor <= 1 { return; }  // already leftmost
        self.col_move_undo();
        let (a, b) = (self.col_cursor - 1, self.col_cursor - 2);
        self.swap_cols_here(a, b);
        self.col_cursor -= 1;
    }

    pub fn col_move_right(&mut self) {
        if self.col_cursor == 0 { return; }  // not on a column
        let lc = self.cur_left_count();
        // Crossing main boundary: last left col → first right col.  Tested
        // before "already rightmost" for the mirror reason: with every column
        // on the left, the last one is last in the vector and still has the
        // main section to cross.
        if self.col_cursor == lc && lc > 0 {
            self.col_move_undo();
            let sec = self.cur_sec();
            if let Some(s) = self.view.sections.get_mut(sec) {
                s.left_count = s.left_count.saturating_sub(1);
            }
            return; // col_cursor unchanged; column is now classified as right
        }
        if self.col_cursor >= self.cur_col_count() { return; }  // already rightmost
        self.col_move_undo();
        let (a, b) = (self.col_cursor - 1, self.col_cursor);
        self.swap_cols_here(a, b);
        self.col_cursor += 1;
    }

    // ── Column Properties modal ───────────────────────────────────────────────

    pub fn col_open_props(&mut self) {
        if self.col_cursor == 0 { return; }
        let idx = (self.col_cursor - 1).min(self.cur_col_count().saturating_sub(1));
        let Some(col) = self.col_at(idx) else { return };
        let head_buf  = col.name.clone();
        let head_cur  = head_buf.chars().count();
        let width_buf = col.width.to_string();
        let width_cur = width_buf.chars().count();
        let is_date   = col.date_fmt.is_some();
        let date_fmt  = col.date_fmt.clone();
        let format    = col.format;
        let pattern_buf = custom_pattern(date_fmt.as_ref()).unwrap_or("").to_string();
        let pattern_cur = pattern_buf.chars().count();
        self.col_mode = ColMode::Props {
            editing: false,
            pre_edit: None,
            head_pick: None,
            head_picked: None,
            set_pick: None,
            head_buf, head_cur, head_scroll: head_cur.saturating_sub(8),
            width_buf, width_cur, width_scroll: width_cur.saturating_sub(34),
            pattern_buf, pattern_cur, pattern_scroll: pattern_cur.saturating_sub(30),
            format, date_fmt, active_field: PropsField::Head, is_date,
            linked: col.linked,
        };
    }

    pub fn col_props_confirm(&mut self) {
        self.push_undo();
        let old = std::mem::replace(&mut self.col_mode, ColMode::Normal);
        if let ColMode::Props { head_buf, head_picked, width_buf, format, mut date_fmt,
                                linked, pattern_buf, .. } = old {
            // The pattern is typed into its own buffer, so ENTER is what puts
            // it back into the setting -- the same way the head and the width
            // wait in theirs.  An emptied one falls back to the default
            // rather than rendering every value in the column as nothing.
            if let Some(f) = date_fmt.as_mut() {
                if let DateDisplay::Custom(_) = f.display {
                    let p = pattern_buf.trim();
                    f.display = DateDisplay::Custom(
                        if p.is_empty() { DEFAULT_PATTERN.to_string() } else { p.to_string() });
                }
            }
            let sec = self.cur_sec();
            let Some(idx) = self.col_cursor.checked_sub(1) else { return };
            // The head the column had on the way in: a linked edit travels to
            // the group it was already in, not the one it is about to join.
            let Some(old_head) = self.sec_cols(sec).get(idx).map(|c| c.cat_id) else { return };
            let name = head_buf.trim().to_string();
            // The box's two verbs, told apart by whether F3 chose anything.
            // A pick re-points the column at another category; a typed head
            // renames the category the column already points at.  Keeping them
            // separate is what makes either one predictable: a pick that also
            // renamed would quietly rename a category the user only meant to
            // point at.
            let repoint = head_picked.filter(|id| *id != old_head);
            let width = width_buf.trim().parse::<usize>().unwrap_or(12).max(1);
            // Read before the column is borrowed below.
            let defaults = self.date_defaults.clone();
            if let Some(cat_id) = repoint {
                let flat = flatten_cats(&self.categories);
                let kind = flat.iter().find(|c| c.id == cat_id)
                               .map(|c| c.kind).unwrap_or(CategoryKind::Standard);
                if let Some(c) = self.col_at_mut(idx) {
                    c.cat_id = cat_id;
                    if !name.is_empty() { c.name = name; }
                    // The box was showing the old category's date settings, so
                    // the format follows the new category's kind, as on Add.
                    if kind == CategoryKind::Date {
                        if c.date_fmt.is_none() { c.date_fmt = Some(defaults.clone()); }
                    } else {
                        c.date_fmt = None;
                    }
                    c.width  = width;
                    c.format = format;
                    c.linked = linked;
                }
                // After the flag is written, so unlinking in the same confirm
                // stops this edit travelling -- `propagate_linked` reads the
                // source column's flag and gives up when it is clear.  The
                // other way round, the last edit of a column being unlinked
                // would escape it.
                self.propagate_linked(sec, idx, old_head);
                return;
            }
            if !name.is_empty() {
                if let Some(c) = self.col_at_mut(idx) { c.name = name.clone(); }
                let flat = flatten_cats(&self.categories);
                if let Some(e) = flat.iter().find(|c| c.id == old_head) {
                    let path = e.path.clone();
                    rename_cat(&mut self.categories, &path, name);
                }
            }
            if let Some(c) = self.col_at_mut(idx) {
                c.width    = width;
                c.format   = format;
                c.date_fmt = date_fmt;
                c.linked   = linked;
            }
            self.propagate_linked(sec, idx, old_head);
        }
    }

    // ── Column Properties: the Head field's category picker ───────────────
    //
    // F2 edits the head's name and F3 picks which category heads the column.
    // Agenda gives a Head setting both verbs, and they are not alternatives:
    // one renames, the other re-points.  Only the Column *Add* form had the
    // picker before, which left the only way to re-point an existing column
    // behind a different menu path -- `View > Column > Properties`, which
    // opens a different box of the same name.

    /// DEL: empty the typed setting under the cursor, without opening it.
    ///
    /// Agenda's own key for clearing a setting -- "Highlight category in
    /// Filter, Condition, or Action setting.  Press DEL" -- and already Del's
    /// meaning everywhere else in beeswax.  While the text *is* open Del stays
    /// the line editor's forward-delete, which is why this only answers on a
    /// closed setting: the editor runs first and returns.
    ///
    /// No undo step.  The rule agreed for Del is that it pushes one where a
    /// setting writes through to the model and does not where it is a dialog
    /// buffer, and every typed setting in these boxes is a buffer: nothing has
    /// reached the file yet, so Esc is what puts a cleared setting back.
    pub fn col_props_clear_field(&mut self) {
        if let ColMode::Props { active_field, width_buf, width_cur, width_scroll,
                                pattern_buf, pattern_cur, pattern_scroll,
                                editing: false, .. }
            = &mut self.col_mode
        {
            match active_field {
                // An emptied width reads as the default when the box is
                // confirmed, `col_props_confirm` parsing it with unwrap_or(12).
                PropsField::Width => { width_buf.clear(); *width_cur = 0; *width_scroll = 0; }
                // An emptied pattern falls back to the default on ENTER,
                // rather than rendering every value as nothing at all.
                PropsField::Pattern => { pattern_buf.clear(); *pattern_cur = 0; *pattern_scroll = 0; }
                // Not the head: `col_props_confirm` skips an empty name, so
                // clearing it would show a blank setting that came back on
                // ENTER.  Agenda documents DEL for the settings that can be
                // absent -- a filter, a condition, an action -- not for names.
                _ => {}
            }
        }
    }

    /// F2 (EDIT) or `i`: open the active typed setting for text.
    pub fn col_props_begin_edit(&mut self) {
        let ColMode::Props { active_field, head_buf, width_buf, pattern_buf, .. } = &self.col_mode else { return };
        let before = match active_field {
            PropsField::Head    => head_buf.clone(),
            PropsField::Width   => width_buf.clone(),
            PropsField::Pattern => pattern_buf.clone(),
            _ => return,
        };
        if let ColMode::Props { active_field, editing, pre_edit, head_cur, head_scroll,
                                width_cur, width_scroll, pattern_cur, pattern_scroll,
                                .. } = &mut self.col_mode {
            // The caret opens on the first character, not past the last.
            //
            // Every editor that predates these boxes already opened that way
            // -- an item, a column cell, a category rename in the manager, View
            // Properties' name -- and the typed settings were the ones out of
            // step, each box parking the caret wherever its opener had left it,
            // which was the end of the value.  F2 is `Edit the current
            // contents`, so it should start at the start of them; a value meant
            // to go altogether is Ctrl+K away, and Del does it without opening
            // the setting at all.
            //
            // The scroll goes back to nought with it, or a long value would
            // open scrolled to an end the caret is no longer at.
            match active_field {
                PropsField::Head    => { *head_cur    = 0; *head_scroll    = 0; }
                PropsField::Width   => { *width_cur   = 0; *width_scroll   = 0; }
                PropsField::Pattern => { *pattern_cur = 0; *pattern_scroll = 0; }
                _ => {}
            }
            *editing  = true;
            *pre_edit = Some(before);
        }
    }

    /// ENTER with the text open: keep what was typed, and leave the box open.
    ///
    /// Agenda's ENTER completes a setting; it takes another to leave the box,
    /// which is how Item Properties already behaves.  The value stays buffered
    /// either way -- the box writes on its own ENTER and discards on Esc.
    pub fn col_props_end_edit(&mut self) {
        if let ColMode::Props { editing, pre_edit, .. } = &mut self.col_mode {
            *editing  = false;
            *pre_edit = None;
        }
    }

    /// Esc with the text open: put the setting back and leave the box open.
    pub fn col_props_cancel_edit(&mut self) {
        let Some(before) = (match &self.col_mode {
            ColMode::Props { pre_edit, .. } => pre_edit.clone(),
            _ => None,
        }) else { return };
        if let ColMode::Props { active_field, head_buf, head_cur, head_scroll,
                                width_buf, width_cur, width_scroll,
                                pattern_buf, pattern_cur, pattern_scroll,
                                editing, pre_edit, .. } = &mut self.col_mode
        {
            match active_field {
                PropsField::Head  => {
                    *head_cur = before.chars().count(); *head_scroll = 0; *head_buf = before;
                }
                PropsField::Width => {
                    *width_cur = before.chars().count(); *width_scroll = 0; *width_buf = before;
                }
                PropsField::Pattern => {
                    *pattern_cur = before.chars().count(); *pattern_scroll = 0;
                    *pattern_buf = before;
                }
                _ => {}
            }
            *editing  = false;
            *pre_edit = None;
        }
    }

    pub fn col_props_editing(&self) -> bool {
        matches!(self.col_mode, ColMode::Props { editing: true, .. })
    }

    pub fn col_props_head_pick_open(&mut self) {
        if !matches!(self.col_mode,
                     ColMode::Props { active_field: PropsField::Head, head_pick: None, .. }) {
            return;
        }
        if self.col_cursor == 0 { return; }
        let idx    = (self.col_cursor - 1).min(self.cur_col_count().saturating_sub(1));
        let Some(cat_id) = self.col_at(idx).map(|c| c.cat_id) else { return };
        let flat   = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        // Open on the category the column already points at, not on the top of
        // the list: the picker is showing a setting, not asking a fresh question.
        let cur = flat.iter().position(|c| c.id == cat_id).unwrap_or(0);
        if let ColMode::Props { head_pick, .. } = &mut self.col_mode {
            *head_pick = Some(HeadPick::at(cur));
        }
    }

    pub fn col_props_head_pick_step(&mut self, delta: isize) {
        let len = flatten_cats(&self.categories).len();
        if let ColMode::Props { head_pick: Some(p), .. } = &mut self.col_mode {
            p.step(delta, len);
        }
    }

    pub fn col_props_head_pick_confirm(&mut self) {
        let pick = match &self.col_mode {
            ColMode::Props { head_pick: Some(p), .. } => *p,
            _ => return,
        };
        let flat = flatten_cats(&self.categories);
        let chosen = flat.get(pick.cursor).map(|c| (c.id, c.name.clone()));
        if let ColMode::Props { head_pick, head_picked, head_buf, head_cur, head_scroll, .. } =
            &mut self.col_mode
        {
            *head_pick = None;
            if let Some((cat_id, name)) = chosen {
                // The buffer follows the choice, so the box shows what ENTER
                // will write and F2 can still edit it afterwards.
                *head_picked = Some(cat_id);
                *head_cur    = name.chars().count();
                // Zero, not a hand-rolled offset: `text_field_spans` clamps a
                // stored scroll so the caret stays visible, so 0 shows the
                // chosen name from its start and only scrolls if it has to.
                // The two boxes give their head fields different widths, so
                // anything computed here would be right in one and wrong in
                // the other.
                *head_scroll = 0;
                *head_buf    = name;
            }
        }
    }

    pub fn col_props_head_pick_cancel(&mut self) {
        if let ColMode::Props { head_pick, .. } = &mut self.col_mode { *head_pick = None; }
    }

    pub fn col_props_head_pick_open_p(&self) -> bool {
        matches!(self.col_mode, ColMode::Props { head_pick: Some(_), .. })
    }

    pub fn col_props_choices_open_p(&self) -> bool {
        matches!(self.col_mode, ColMode::Props { set_pick: Some(_), .. })
    }

    /// F3 on an enumerated setting: offer its Choices list.
    ///
    /// Silent where the setting has none, rather than opening an empty box.
    pub fn col_props_choices_open(&mut self) {
        if let ColMode::Props { active_field, set_pick, linked, date_fmt, .. } = &mut self.col_mode {
            let field = *active_field;
            if props_choice_list(field, date_fmt.as_ref()).is_empty() { return; }
            let cursor = props_choice_current(field, *linked, date_fmt.as_ref());
            *set_pick = Some(SetPick { field, cursor });
        }
    }

    pub fn col_props_choices_move(&mut self, down: bool) {
        if let ColMode::Props { set_pick: Some(p), date_fmt, .. } = &mut self.col_mode {
            let n = props_choice_list(p.field, date_fmt.as_ref()).len();
            if n == 0 { return; }
            p.cursor = if down { (p.cursor + 1).min(n - 1) } else { p.cursor.saturating_sub(1) };
        }
    }

    pub fn col_props_choices_cancel(&mut self) {
        if let ColMode::Props { set_pick, .. } = &mut self.col_mode { *set_pick = None; }
    }

    /// ENTER on the list: write the choice into the box's copy of the setting.
    ///
    /// Into the box's copy, not the column: this box is buffered, so Esc on it
    /// must still be able to throw the whole edit away.
    /// Seed the pattern buffer when `Custom` is newly chosen.
    ///
    /// The buffer is what the box draws and what F2 edits, so it has to
    /// follow the setting -- but only on the way in.  Re-picking `Custom`
    /// when it is already on must not wipe a pattern already typed, which
    /// lives in the buffer and has not reached the setting yet.
    fn col_props_seed_pattern(&mut self) {
        if let ColMode::Props { date_fmt, pattern_buf, pattern_cur, pattern_scroll, .. }
            = &mut self.col_mode
        {
            if let Some(p) = custom_pattern(date_fmt.as_ref()) {
                *pattern_buf    = p.to_string();
                *pattern_cur    = pattern_buf.chars().count();
                *pattern_scroll = 0;
            }
        }
    }

    pub fn col_props_choices_confirm(&mut self) {
        let Some(p) = (match &self.col_mode {
            ColMode::Props { set_pick, .. } => *set_pick,
            _ => None,
        }) else { return };
        let was_custom = self.col_props_custom_p();
        if let ColMode::Props { set_pick, linked, date_fmt, .. } = &mut self.col_mode {
            props_choice_apply(p.field, p.cursor, linked, date_fmt.as_mut());
            *set_pick = None;
        }
        if !was_custom { self.col_props_seed_pattern(); }
    }

    /// Whether the box's date settings still match the file's defaults.
    ///
    /// What the heading's parenthetical reports.  Those defaults are the
    /// file's own now -- File Properties > Global date settings > Display
    /// format -- where before they could only be `DateFmt::default()`,
    /// which nothing could change, so the heading reported against a
    /// constant.
    pub fn col_props_on_defaults(&self) -> bool {
        match &self.col_mode {
            ColMode::Props { date_fmt: Some(f), .. } => *f == self.date_defaults,
            _ => true,
        }
    }

    pub fn col_props_cancel(&mut self) {
        self.col_mode = ColMode::Normal;
    }

    pub fn col_props_field_next(&mut self) {
        if let ColMode::Props { ref mut editing, .. } = self.col_mode { *editing = false; }
        let ampm = self.col_props_ampm_shown();
        let custom = self.col_props_custom_p();
        if let ColMode::Props { ref mut active_field, is_date, .. } = self.col_mode {
            *active_field = match active_field {
                PropsField::Head        => PropsField::Width,
                // The manual's order: Width, then Link, then Format.  `Insert
                // in` and `Position` sit between them on the Add box, which
                // is why this is not the same walk.
                PropsField::Width       => PropsField::Link,
                PropsField::Link        => if is_date { PropsField::DateDisplay } else { PropsField::Format },
                PropsField::Format      => PropsField::Head,
                // A pattern replaces everything below it, so the walk goes
                // to the pattern and then round again.
                PropsField::DateDisplay => if custom { PropsField::Pattern }
                                           else      { PropsField::ShowDow },
                PropsField::Pattern     => PropsField::Head,
                PropsField::ShowDow     => PropsField::Clock,
                PropsField::Clock       => PropsField::DateFmtCode,
                // "(Only if Clock set to 12 hr)": on a 24 hr clock the setting
                // is not drawn, so the walk must not stop on it either.
                PropsField::DateFmtCode => if ampm { PropsField::ShowAmPm } else { PropsField::DateSep },
                PropsField::ShowAmPm    => PropsField::DateSep,
                PropsField::DateSep     => PropsField::TimeSep,
                PropsField::TimeSep     => PropsField::Head,
            };
        }
    }

    pub fn col_props_field_prev(&mut self) {
        if let ColMode::Props { ref mut editing, .. } = self.col_mode { *editing = false; }
        let ampm = self.col_props_ampm_shown();
        let custom = self.col_props_custom_p();
        if let ColMode::Props { ref mut active_field, is_date, .. } = self.col_mode {
            *active_field = match active_field {
                PropsField::Head        => if !is_date { PropsField::Format }
                                           else if custom { PropsField::Pattern }
                                           else { PropsField::TimeSep },
                PropsField::Width       => PropsField::Head,
                PropsField::Link        => PropsField::Width,
                PropsField::Format      => PropsField::Link,
                PropsField::Pattern     => PropsField::DateDisplay,
                PropsField::DateDisplay => PropsField::Link,
                PropsField::ShowDow     => PropsField::DateDisplay,
                PropsField::Clock       => PropsField::ShowDow,
                PropsField::DateFmtCode => PropsField::Clock,
                PropsField::ShowAmPm    => PropsField::DateFmtCode,
                // The twin of the skip in `col_props_field_next`.
                PropsField::DateSep     => if ampm { PropsField::ShowAmPm } else { PropsField::DateFmtCode },
                PropsField::TimeSep     => PropsField::DateSep,
            };
        }
    }

    /// Whether the box is on a pattern, which takes the date settings below
    /// `Display date and/or time` off it and puts `Pattern` in their place.
    pub fn col_props_custom_p(&self) -> bool {
        matches!(&self.col_mode,
                 ColMode::Props { date_fmt, .. } if display_is_custom(date_fmt.as_ref()))
    }

    /// Whether `Show am/pm` is on show: the manual says "(Only if Clock set
    /// to 12 hr)", so a 24 hr clock takes the setting off the box entirely.
    pub fn col_props_ampm_shown(&self) -> bool {
        matches!(&self.col_mode,
                 ColMode::Props { date_fmt: Some(f), .. } if f.clock == Clock::Hr12)
    }

    pub fn col_props_left(&mut self)  { self.col_props_step(false); }
    pub fn col_props_right(&mut self) { self.col_props_step(true); }

    /// One step along the active setting, left or right.
    ///
    /// Every enumerated setting walks the same list F3 offers, so the arrows
    /// and the Choices box can no longer disagree about the order or about
    /// what a setting's values even are.  They were written out twice before,
    /// once per direction, with the date code's three values hard-coded into
    /// both.
    fn col_props_step(&mut self, forward: bool) {
        let was_custom = self.col_props_custom_p();
        self.col_props_step_inner(forward);
        if !was_custom { self.col_props_seed_pattern(); }
    }

    fn col_props_step_inner(&mut self, forward: bool) {
        if let ColMode::Props { ref active_field, ref mut head_cur, ref mut head_scroll, ref head_buf,
                                ref mut width_cur, ref mut width_scroll, ref width_buf,
                                ref mut format, ref mut date_fmt, ref mut linked,
                                editing, .. } = self.col_mode {
            match active_field {
                // A caret only means something while the setting is open for
                // text; closed, these two keys have nothing to move.
                PropsField::Head if !editing  => {}
                PropsField::Width if !editing => {}
                PropsField::Head => if forward {
                    if *head_cur < head_buf.chars().count() {
                        *head_cur += 1; *head_scroll = (*head_cur).saturating_sub(8);
                    }
                } else if *head_cur > 0 {
                    *head_cur -= 1; *head_scroll = (*head_scroll).min(*head_cur);
                },
                PropsField::Width => if forward {
                    if *width_cur < width_buf.chars().count() {
                        *width_cur += 1; *width_scroll = (*width_cur).saturating_sub(34);
                    }
                } else if *width_cur > 0 {
                    *width_cur -= 1; *width_scroll = (*width_scroll).min(*width_cur);
                },
                PropsField::Format => *format =
                    if forward { col_format_next(*format) } else { col_format_prev(*format) },
                other => props_choice_step(*other, forward, linked, date_fmt.as_mut()),
            }
        }
    }

    pub fn cursor_col_left(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        self.sub_row = 0;
        let lc = self.cur_left_count();
        let c = match self.col_cursor {
            0 if lc > 0 => lc,      // main → last left col
            0           => 0,       // no left cols, stay
            1 if lc > 0 => 1,       // first left col → stay (already leftmost)
            1           => 0,       // first right col (lc==0) → main
            c if c == lc + 1 => 0,  // first right col → main
            c           => c - 1,   // within left or within right
        };
        self.set_col_cursor(c);
    }

    pub fn cursor_col_right(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        self.sub_row = 0;
        let n  = self.cur_col_count();
        let lc = self.cur_left_count();
        let c = match self.col_cursor {
            0           => if lc + 1 <= n { lc + 1 } else { 0 },  // main → first right
            c if c == lc && lc > 0 => 0,  // last left col → main
            c if c < n  => c + 1,          // within left or within right
            _           => self.col_cursor, // already rightmost
        };
        self.set_col_cursor(c);
    }

    // ── Assignment Profile ────────────────────────────────────────────────────

    /// Open the Assignment Profile for the currently highlighted item.
    /// No-op if cursor is not on an Item in the main column.
    /// Build the ordered list of visual rows for the assignment profile.
    /// Each entry is (cat_idx_in_flatten_cats, is_date_sub_row).
    pub fn assign_visual_rows(categories: &[crate::model::Category], items: &[Item], gi: usize) -> Vec<(usize, bool)> {
        let cats = flatten_cats(categories);
        let empty = std::collections::HashMap::new();
        let item_vals = items.get(gi).map(|it| &it.values).unwrap_or(&empty);
        let mut rows = Vec::with_capacity(cats.len());
        for (i, e) in cats.iter().enumerate() {
            rows.push((i, false));
            if e.kind == CategoryKind::Date && item_vals.get(&e.id).map_or(false, |v| !v.is_empty()) {
                rows.push((i, true));
            }
        }
        rows
    }

    /// What F3 does, asked of whatever the cursor is on: the Assignment Profile
    /// in the main column, the calendar on a date column, the category picker
    /// on any other.
    ///
    /// Here rather than in the key handler because `Edit > Choices` is the same
    /// verb, and one key reached from two places is two places to keep in step.
    /// Each of the three refuses what is not its own, so all this decides is
    /// which of them to ask.
    pub fn choices_open(&mut self) {
        if self.col_cursor == 0 {
            self.assign_open();
            return;
        }
        let is_date = self.cur_col()
            .map(|c| c.date_fmt.is_some())
            .unwrap_or(false);
        if is_date { self.col_open_calendar(); } else { self.col_open_sub_pick(); }
    }

    pub fn assign_open(&mut self) {
        if self.col_cursor != 0 { return; }
        if let CursorPos::Item { section, item } = self.cursor {
            if let Some(gi) = self.global_item_idx(section, item) {
                self.assign_mode = AssignMode::Profile { gi, cursor: 0, scroll: 0 };
            }
        }
    }

    pub fn assign_close(&mut self) {
        self.assign_mode = AssignMode::Normal;
        self.cat_search = None;
    }

    pub fn assign_cursor_up(&mut self) {
        if let AssignMode::Profile { cursor, scroll, .. } = &mut self.assign_mode {
            if *cursor > 0 {
                *cursor -= 1;
                if *cursor < *scroll { *scroll = *cursor; }
            }
        }
    }

    pub fn assign_cursor_down(&mut self) {
        let vis = self.list_view.rows();
        let gi = match &self.assign_mode {
            AssignMode::Profile { gi, .. } => *gi,
            AssignMode::Normal => return,
        };
        let len = Self::assign_visual_rows(&self.categories, &self.items, gi).len();
        if let AssignMode::Profile { cursor, scroll, .. } = &mut self.assign_mode {
            if *cursor + 1 < len {
                *cursor += 1;
                if *cursor >= *scroll + vis { *scroll = *cursor + 1 - vis; }
            }
        }
    }

    pub fn assign_cursor_pgup(&mut self) {
        let page = self.list_view.rows();
        if let AssignMode::Profile { cursor, scroll, .. } = &mut self.assign_mode {
            *cursor = cursor.saturating_sub(page);
            *scroll = scroll.saturating_sub(page);
        }
    }

    pub fn assign_cursor_pgdn(&mut self) {
        let page = self.list_view.rows();
        let vis  = page;
        let gi = match &self.assign_mode {
            AssignMode::Profile { gi, .. } => *gi,
            AssignMode::Normal => return,
        };
        let len = Self::assign_visual_rows(&self.categories, &self.items, gi).len();
        if let AssignMode::Profile { cursor, scroll, .. } = &mut self.assign_mode {
            if len > 0 { *cursor = (*cursor + page).min(len - 1); }
            if *cursor >= *scroll + vis { *scroll = *cursor + 1 - vis; }
        }
    }

    pub fn assign_cursor_home(&mut self) {
        if let AssignMode::Profile { cursor, scroll, .. } = &mut self.assign_mode {
            *cursor = 0;
            *scroll = 0;
        }
    }

    pub fn assign_cursor_end(&mut self) {
        let vis = self.list_view.rows();
        let gi = match &self.assign_mode {
            AssignMode::Profile { gi, .. } => *gi,
            AssignMode::Normal => return,
        };
        let len = Self::assign_visual_rows(&self.categories, &self.items, gi).len();
        if let AssignMode::Profile { cursor, scroll, .. } = &mut self.assign_mode {
            if len > 0 {
                *cursor = len - 1;
                *scroll = cursor.saturating_sub(vis.saturating_sub(1));
            }
        }
    }

    pub fn assign_cursor_screen_top(&mut self) {
        let vis = self.list_view.rows();
        if let AssignMode::Profile { cursor, scroll, .. } = &mut self.assign_mode {
            *cursor = stored_scroll_start(*scroll, *cursor, vis);
        }
    }
    pub fn assign_cursor_screen_mid(&mut self) {
        let vis = self.list_view.rows();
        let gi = match &self.assign_mode {
            AssignMode::Profile { gi, .. } => *gi,
            AssignMode::Normal => return,
        };
        let len = Self::assign_visual_rows(&self.categories, &self.items, gi).len();
        if let AssignMode::Profile { cursor, scroll, .. } = &mut self.assign_mode {
            let start = stored_scroll_start(*scroll, *cursor, vis);
            *cursor = (start + vis / 2).min(len.saturating_sub(1));
        }
    }
    pub fn assign_cursor_screen_bot(&mut self) {
        let vis = self.list_view.rows();
        let gi = match &self.assign_mode {
            AssignMode::Profile { gi, .. } => *gi,
            AssignMode::Normal => return,
        };
        let len = Self::assign_visual_rows(&self.categories, &self.items, gi).len();
        if let AssignMode::Profile { cursor, scroll, .. } = &mut self.assign_mode {
            let start = stored_scroll_start(*scroll, *cursor, vis);
            *cursor = (start + vis.saturating_sub(1)).min(len.saturating_sub(1));
        }
    }

    fn assign_sync_cursor(&mut self) -> bool {
        let (gi, vis_cur) = match &self.assign_mode {
            AssignMode::Profile { gi, cursor, .. } => (*gi, *cursor),
            AssignMode::Normal => return false,
        };
        let rows = Self::assign_visual_rows(&self.categories, &self.items, gi);
        let Some(&(cat_idx, _)) = rows.get(vis_cur) else { return false };
        self.cat_state.cursor = cat_idx;
        true
    }

    pub fn assign_begin_edit(&mut self) {
        if self.assign_sync_cursor() { self.cat_begin_edit(); }
    }

    pub fn assign_begin_create(&mut self, insert: CatInsert) {
        if self.assign_sync_cursor() { self.cat_begin_create(insert); }
    }

    pub fn assign_open_confirm_delete(&mut self) {
        if self.assign_sync_cursor() { self.cat_open_confirm_delete(); }
    }

    /// Toggle the assignment of the highlighted category for the current item.
    /// Standard categories: presence in item.values (empty string) = assigned.
    /// Date categories: assigned when a value string is present.
    pub fn assign_toggle(&mut self) {
        let (gi, vis_cur) = match &self.assign_mode {
            AssignMode::Profile { gi, cursor, .. } => (*gi, *cursor),
            AssignMode::Normal => return,
        };
        let rows = Self::assign_visual_rows(&self.categories, &self.items, gi);
        let Some(&(cat_idx, is_sub)) = rows.get(vis_cur) else { return };
        if is_sub { return; }  // sub-rows are not directly toggleable
        let cats = flatten_cats(&self.categories);
        let Some(entry) = cats.get(cat_idx) else { return };
        let cat_id = entry.id;
        if gi >= self.items.len() { return; }
        let item = &mut self.items[gi];
        if item.values.contains_key(&cat_id) {
            item.values.remove(&cat_id);
        } else {
            item.values.insert(cat_id, String::new());
        }
        self.sort_after_item_change();
    }

    /// Adopt the scroll offset the renderer actually drew, for whichever list is
    /// open. Called once before each key is dispatched, so every movement method
    /// starts from what is on screen rather than from a value it guessed earlier.
    pub fn sync_list_scroll(&mut self) {
        let off = self.list_view.offset();
        match &mut self.col_mode {
            ColMode::QuickAdd { picker_scroll, .. } => { *picker_scroll = off; return; }
            ColMode::Choices  { picker_scroll, .. } => { *picker_scroll = off; return; }
            ColMode::SubPick  { picker_scroll, .. } => { *picker_scroll = off; return; }
            _ => {}
        }
        if let AssignMode::Profile { scroll, .. } = &mut self.assign_mode {
            *scroll = off;
            return;
        }
        match &mut self.sec_mode {
            SectionMode::Choices { picker_scroll, .. } => { *picker_scroll = off; return; }
            SectionMode::Props { filter_state: FilterState::Open { scroll, .. }, .. } => {
                *scroll = off; return;
            }
            SectionMode::Props { sort_state: SortState::Dialog { picker: Some(p), .. }, .. } => {
                p.scroll = off; return;
            }
            _ => {}
        }
        if let ViewMgrMode::Props { filter_state, sec_add_picker, sort_state, .. } = &mut self.vmgr_state.mode {
            if let FilterState::Open { scroll, .. } = filter_state { *scroll = off; return; }
            if let Some((_, scroll)) = sec_add_picker { *scroll = off; return; }
            if let SortState::Dialog { picker: Some(p), .. } = sort_state { p.scroll = off; return; }
        }
    }

    // ── Item search ───────────────────────────────────────────────────────────

    /// Open the forward item search bar (triggered by '/').
    pub fn search_open(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        self.item_search = Some((String::new(), 0, true));
    }

    /// Open the backward item search bar (triggered by '?').
    pub fn search_open_backward(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        self.item_search = Some((String::new(), 0, false));
    }

    /// Cancel the search without moving the cursor.
    pub fn search_cancel(&mut self) {
        self.item_search = None;
    }

    /// Confirm the search: move cursor to the next visible section head or item
    /// (after the current position, wrapping) whose name or text matches the
    /// query as a case-insensitive regular expression, then close.
    /// If the buffer is empty, repeats the last successful query.
    pub fn search_confirm(&mut self) {
        let (pattern, forward) = match &self.item_search {
            Some((q, _, fwd)) if !q.trim().is_empty() => (q.trim().to_string(), *fwd),
            Some((_, _, fwd)) => {
                let fwd = *fwd;
                match self.last_search.clone() {
                    Some(q) => { self.item_search = None; (q, fwd) }
                    None    => { self.item_search = None; return; }
                }
            }
            None => return,
        };
        self.item_search = None;
        self.last_search = Some(pattern.clone());
        self.last_search_forward = forward;
        self.search_with_pattern(&pattern, forward);
    }

    /// Move to the next item in the direction of the last search (n).
    pub fn search_next(&mut self) {
        let pattern = match self.last_search.clone() { Some(p) => p, None => return };
        self.search_with_pattern(&pattern, self.last_search_forward);
    }

    /// Move to the previous item (opposite direction of the last search) (N).
    pub fn search_prev(&mut self) {
        let pattern = match self.last_search.clone() { Some(p) => p, None => return };
        self.search_with_pattern(&pattern, !self.last_search_forward);
    }

    fn search_with_pattern(&mut self, pattern: &str, forward: bool) {
        // Compile case-insensitive regex; fall back to literal match on invalid pattern.
        let re = regex::Regex::new(&format!("(?i){}", pattern))
            .or_else(|_| regex::Regex::new(&format!("(?i){}", regex::escape(pattern))))
            .ok();
        let re = match re { Some(r) => r, None => return };

        // Everything the cursor can land on, in screen order: each visible section's
        // head, then its items. `None` marks a head (matched on its name); `Some(gi)`
        // an item (matched on its text).
        let n_secs = self.view.sections.len();
        let mut candidates: Vec<(CursorPos, Option<usize>)> = Vec::new();
        for s_idx in 0..n_secs {
            let vis = visible_item_indices(&self.items, &self.view, s_idx, &self.categories);
            if self.view.hide_empty_sections && vis.is_empty() { continue; }
            candidates.push((CursorPos::SectionHead(s_idx), None));
            for (i_idx, &gi) in vis.iter().enumerate() {
                candidates.push((CursorPos::Item { section: s_idx, item: i_idx }, Some(gi)));
            }
        }
        if candidates.is_empty() { return; }
        let len = candidates.len();

        // Find where the current cursor sits in the candidate list.
        let cur_pos = candidates.iter().position(|(pos, _)| match (pos, &self.cursor) {
            (CursorPos::SectionHead(a), CursorPos::SectionHead(b)) => a == b,
            (CursorPos::Item { section: s1, item: i1 },
             CursorPos::Item { section: s2, item: i2 }) => s1 == s2 && i1 == i2,
            _ => false,
        }).unwrap_or(0);

        // Start one step ahead/behind and search with wrap.
        let start = if forward {
            (cur_pos + 1) % len
        } else {
            (cur_pos + len - 1) % len
        };
        for offset in 0..len {
            let idx = if forward {
                (start + offset) % len
            } else {
                (start + len - offset) % len
            };
            let (pos, gi) = &candidates[idx];
            let text = match (pos, gi) {
                (CursorPos::SectionHead(s), _) => self.view.sections[*s].name.as_str(),
                (_, Some(gi))                  => self.items[*gi].text.as_str(),
                _                              => continue,
            };
            if re.is_match(text) {
                self.cursor = *pos;
                self.set_col_cursor(0);
                self.sub_row = 0;
                return;
            }
        }
    }

    // ── Category search ───────────────────────────────────────────────────────

    /// Returns the indices of all cats whose names contain `buf` (case-insensitive).
    fn cat_search_matches(names: &[String], buf: &str) -> Vec<usize> {
        if buf.is_empty() { return vec![]; }
        let lower = buf.to_lowercase();
        names.iter().enumerate()
            .filter(|(_, n)| n.to_lowercase().contains(&lower))
            .map(|(i, _)| i)
            .collect()
    }

    /// Names of the list the cursor is currently moving through, indexed the same
    /// way `active_cat_cursor` counts. Most pickers show the whole category tree;
    /// the column sub-picker shows only its column's head and descendants.
    fn search_names(&self) -> Vec<String> {
        if let ColMode::SubPick { col_idx, .. } = &self.col_mode {
            return self.col_sub_cat_list(*col_idx).into_iter().map(|(_, n, _)| n).collect();
        }
        flatten_cats(&self.categories).into_iter().map(|c| c.name).collect()
    }

    /// Active cat-list cursor regardless of which window is visible.
    /// Returns the category index (not the visual row index).
    fn active_cat_cursor(&self) -> usize {
        if let AssignMode::Profile { gi, cursor, .. } = &self.assign_mode {
            let rows = Self::assign_visual_rows(&self.categories, &self.items, *gi);
            return rows.get(*cursor).map(|&(cat_idx, _)| cat_idx).unwrap_or(0);
        }
        match &self.col_mode {
            ColMode::QuickAdd { picker_cursor, .. } => return *picker_cursor,
            ColMode::SubPick  { picker_cursor, .. } => return *picker_cursor,
            _ => {}
        }
        self.cat_state.cursor
    }

    /// The active list's index for a category id.
    ///
    /// Not always the flat-categories index: the Select Category picker lists
    /// only the column head's subtree, and numbers it from the head. `cat_confirm`
    /// handed `set_active_cat_cursor` a flat index until this commit, so creating
    /// a category from that picker left the highlight on an unrelated row — far
    /// enough down the list, on nothing at all.
    fn active_cat_index_of(&self, cat_id: usize) -> Option<usize> {
        if let ColMode::SubPick { col_idx, .. } = &self.col_mode {
            return self.col_sub_cat_list(*col_idx).iter()
                .position(|&(id, _, _)| id == cat_id);
        }
        flatten_cats(&self.categories).iter().position(|e| e.id == cat_id)
    }

    /// Set the active cat-list cursor (takes a category index; maps to visual row).
    fn set_active_cat_cursor(&mut self, idx: usize) {
        if let AssignMode::Profile { gi, .. } = &self.assign_mode {
            let gi = *gi;
            let rows = Self::assign_visual_rows(&self.categories, &self.items, gi);
            let vis = rows.iter().position(|&(cat_idx, is_sub)| cat_idx == idx && !is_sub);
            if let Some(vis) = vis {
                if let AssignMode::Profile { cursor, .. } = &mut self.assign_mode {
                    *cursor = vis;
                }
            }
            return;
        }
        if let ColMode::QuickAdd { picker_cursor, .. } = &mut self.col_mode {
            *picker_cursor = idx; return;
        }
        if let ColMode::SubPick { col_idx, .. } = &self.col_mode {
            // Keep the stored scroll honest, or the next arrow key jumps a page.
            //
            // Measured against the window the next frame will draw, not the one
            // the last frame did.  The inline create row borrows a row from the
            // list, so the frame that was up while the category was being named
            // is a row shorter than the frame that will show it -- and the list
            // is a row longer by then as well.  Scrolling by `list_view.rows()`
            // put the window two rows past the end of the list: the last row of
            // it sat on a blank line with the first rows cut off above the top.
            let len = self.col_sub_cat_list(*col_idx).len();
            let vis = len.min(SUB_PICK_ROWS);
            if let ColMode::SubPick { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
                *picker_cursor = idx;
                if idx < *picker_scroll { *picker_scroll = idx; }
                else if idx >= *picker_scroll + vis { *picker_scroll = idx + 1 - vis; }
                *picker_scroll = (*picker_scroll).min(len.saturating_sub(vis));
            }
            return;
        }
        self.cat_state.cursor = idx;
    }

    /// Open search with an empty buffer (vi-mode '/' entry point).
    pub fn cat_search_open(&mut self) {
        self.cat_search = Some(String::new());
    }

    /// Move to the first match after appending `ch` to the search buffer.
    pub fn cat_search_char(&mut self, ch: char) {
        let buf = self.cat_search.get_or_insert_with(String::new);
        buf.push(ch);
        let buf = buf.clone();
        let names = self.search_names();
        let matches = Self::cat_search_matches(&names, &buf);
        if let Some(&first) = matches.first() {
            self.set_active_cat_cursor(first);
        }
    }

    /// Remove last char from search buffer; clear search when empty.
    pub fn cat_search_backspace(&mut self) {
        if let Some(buf) = &mut self.cat_search {
            buf.pop();
            if buf.is_empty() {
                self.cat_search = None;
                return;
            }
            let buf = buf.clone();
            let names = self.search_names();
            let matches = Self::cat_search_matches(&names, &buf);
            if let Some(&first) = matches.first() {
                self.set_active_cat_cursor(first);
            }
        }
    }

    /// Clear search without moving the cursor.
    pub fn cat_search_clear(&mut self) {
        self.cat_search = None;
    }

    /// Move to the next match (F8).
    pub fn cat_search_next(&mut self) {
        let buf = match &self.cat_search { Some(b) => b.clone(), None => return };
        let names = self.search_names();
        let matches = Self::cat_search_matches(&names, &buf);
        if matches.is_empty() { return; }
        let cur = self.active_cat_cursor();
        let next = matches.iter().find(|&&i| i > cur)
            .copied()
            .unwrap_or(matches[0]);
        self.set_active_cat_cursor(next);
    }

    /// Move to the previous match (F7).
    pub fn cat_search_prev(&mut self) {
        let buf = match &self.cat_search { Some(b) => b.clone(), None => return };
        let names = self.search_names();
        let matches = Self::cat_search_matches(&names, &buf);
        if matches.is_empty() { return; }
        let cur = self.active_cat_cursor();
        let prev = matches.iter().rev().find(|&&i| i < cur)
            .copied()
            .unwrap_or(*matches.last().unwrap());
        self.set_active_cat_cursor(prev);
    }

    // ── Section Add ──────────────────────────────────────────────────────────

    pub fn sec_open_add(&mut self, insert: SectionInsert) {
        self.sec_mode = SectionMode::Add {
            cat_idx:      None,
            insert,
            active_field: SectionFormField::Category,
        };
    }

    pub fn sec_form_confirm(&mut self) {
        self.push_undo();
        let (cat_idx, insert) = match &self.sec_mode {
            SectionMode::Add { cat_idx, insert, .. } => (*cat_idx, *insert),
            _ => return,
        };
        self.sec_mode = SectionMode::Normal;
        let flat_cats = flatten_cats(&self.categories);
        let Some(entry) = cat_idx.and_then(|i| flat_cats.get(i)) else { return; };
        let name    = entry.name.clone();
        let sec_cat = entry.id;
        let id      = self.alloc_id();
        let cur_sec = match self.cursor {
            CursorPos::SectionHead(s)      => s,
            CursorPos::Item { section, .. } => section,
        };
        let insert_idx = match insert {
            SectionInsert::Below => cur_sec + 1,
            SectionInsert::Above => cur_sec,
        };

        self.view.sections.insert(insert_idx, Section {
            id,
            name,
            cat_id:           sec_cat,
            auto:             false,
            sort_new:         SortNewItems::OnLeavingSection,
            primary_on:       SortOn::None,   primary_order:   SortOrder::Ascending,  primary_na:   SortNa::Bottom,
            primary_cat_id:   None,           primary_seq:     SortSeq::CategoryHierarchy,
            secondary_on:     SortOn::None,   secondary_order: SortOrder::Ascending,  secondary_na: SortNa::Bottom,
            secondary_cat_id: None,           secondary_seq:   SortSeq::CategoryHierarchy,
            filter:           vec![], date_filter: None,
            columns:          vec![], left_count: 0,
        });
        // A new section shows what the view's linked columns show: they are a
        // view-wide set, so a section joining the view picks them up.  An
        // unlinked column is not part of that set -- it belongs to the one
        // section it is in -- so it is left behind.
        give_view_linked_cols(&mut self.view);
        self.cursor = CursorPos::SectionHead(insert_idx);
        // With a sort method set, the sort decides where it goes, not insert_idx.
        self.resort_sections();
    }

    pub fn sec_form_cancel(&mut self) {
        self.sec_mode = SectionMode::Normal;
    }

    // ── Section remove ────────────────────────────────────────────────────────

    /// Open "Remove this section?" confirmation. Only valid on a SectionHead.
    pub fn sec_open_confirm_remove(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        let s = match self.cursor { CursorPos::SectionHead(s) => s, _ => return };
        if self.view.sections.len() <= 1 { return; }   // must keep at least one section
        if self.view.sections[s].auto {
            self.sec_mode = SectionMode::AutoRemoveError;
            return;
        }
        self.sec_mode = SectionMode::ConfirmRemove { yes: true };
    }

    pub fn sec_close_auto_error(&mut self) {
        if matches!(self.sec_mode, SectionMode::AutoRemoveError) {
            self.sec_mode = SectionMode::Normal;
        }
    }

    pub fn sec_confirm_remove_toggle(&mut self) {
        if let SectionMode::ConfirmRemove { yes } = &mut self.sec_mode {
            *yes = !*yes;
        }
    }

    pub fn sec_confirm_remove_confirm(&mut self) {
        if let SectionMode::ConfirmRemove { yes } = self.sec_mode {
            self.sec_mode = SectionMode::Normal;
            if yes { self.sec_remove(); }
        }
    }

    pub fn sec_confirm_remove_cancel(&mut self) {
        if matches!(self.sec_mode, SectionMode::ConfirmRemove { .. }) {
            self.sec_mode = SectionMode::Normal;
        }
    }

    /// Remove the currently focused section; items in it remain in the global pool.
    fn sec_remove(&mut self) {
        self.push_undo();
        let s = match self.cursor {
            CursorPos::SectionHead(s) => s,
            _ => return,
        };
        if s >= self.view.sections.len() || self.view.sections.len() <= 1 { return; }
        self.view.sections.remove(s);
        // Move cursor to an adjacent section head.
        let new_s = if s > 0 { s - 1 } else { 0 };
        self.cursor = CursorPos::SectionHead(new_s);
    }

    pub fn sec_form_field_next(&mut self) {
        if let SectionMode::Add { active_field, .. } = &mut self.sec_mode {
            *active_field = match active_field {
                SectionFormField::Category => SectionFormField::Insert,
                SectionFormField::Insert   => SectionFormField::Category,
            };
        }
    }

    pub fn sec_form_field_prev(&mut self) {
        self.sec_form_field_next(); // only 2 fields, same as next
    }

    /// Space on a Column Add field: step a fixed-option field to its next
    /// value, or open the picker for a field whose options are the category
    /// tree rather than a short list.
    // ── HOME and END: the first and last setting of a dialog ────────────────
    //
    // Every picker in beeswax answered Home and End already; the settings boxes
    // did not.  An open text field never reaches this code -- `line_edit` takes
    // Home and End first and moves the caret -- so these only ever run on a
    // closed setting, and need no part in the F2 gate.
    //
    // Each one walks with its own box's backward step instead of assigning the
    // field, which is what keeps it honest when a box hides a setting: Category
    // Properties drops three of its fields for a Date category, View Properties
    // hides the section sort order while the method is None, and the two sort
    // dialogs compute their list outright.  `*_field_prev` already skips what
    // is not drawn, and End is one step back from Home, so both follow the
    // drawn settings without restating a single rule about which those are.
    // The two date filters can refuse to leave an invalid date, and a bounded
    // walk lets them: it simply stays put, which is the answer they mean.

    /// Bound for a field walk -- comfortably past the longest field list.
    const FIELD_WALK_MAX: usize = 32;

    pub fn col_props_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(self.col_mode, ColMode::Props { active_field: PropsField::Head, .. }) { break; }
            self.col_props_field_prev();
        }
    }

    pub fn col_props_field_end(&mut self) {
        self.col_props_field_home();
        self.col_props_field_prev();
    }

    pub fn col_form_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(self.col_mode, ColMode::Form { active_field: ColFormField::Head, .. }) { break; }
            self.col_form_field_prev();
        }
    }

    pub fn col_form_field_end(&mut self) {
        self.col_form_field_home();
        self.col_form_field_prev();
    }

    pub fn cat_props_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(&self.cat_state.mode, CatMode::Props { active_field: CatPropsField::Name, .. }) { break; }
            self.cat_props_field_prev();
        }
    }

    pub fn cat_props_field_end(&mut self) {
        self.cat_props_field_home();
        self.cat_props_field_prev();
    }

    pub fn sec_props_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(&self.sec_mode, SectionMode::Props { active_field: SecPropsField::Head, .. }) { break; }
            self.sec_props_tab_back();
        }
    }

    pub fn sec_props_field_end(&mut self) {
        self.sec_props_field_home();
        self.sec_props_tab_back();
    }

    pub fn sec_form_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(&self.sec_mode, SectionMode::Add { active_field: SectionFormField::Category, .. }) { break; }
            self.sec_form_field_prev();
        }
    }

    pub fn sec_form_field_end(&mut self) {
        self.sec_form_field_home();
        self.sec_form_field_prev();
    }

    pub fn print_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(self.print_mode, PrintMode::Final { field: PrintField::What, .. }) { break; }
            self.print_field_prev();
        }
    }

    pub fn print_field_end(&mut self) {
        self.print_field_home();
        self.print_field_prev();
    }

    pub fn vmgr_props_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(&self.vmgr_state.mode, ViewMgrMode::Props { active_field: ViewPropsField::Name, .. }) { break; }
            self.vmgr_props_field_prev();
        }
    }

    pub fn vmgr_props_field_end(&mut self) {
        self.vmgr_props_field_home();
        self.vmgr_props_field_prev();
    }

    pub fn file_props_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(&self.save_state, SaveState::FileProps { active_field: FilePropsField::Description, .. }) { break; }
            self.file_props_tab();
        }
    }

    pub fn file_props_field_end(&mut self) {
        self.file_props_field_home();
        self.file_props_tab();
    }

    pub fn vmgr_filter_date_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(&self.vmgr_state.mode, ViewMgrMode::Props { filter_state: FilterState::DateFilter { active_field: DateFilterField::Show, .. }, .. }) { break; }
            self.vmgr_filter_date_tab_back();
        }
    }

    pub fn vmgr_filter_date_field_end(&mut self) {
        self.vmgr_filter_date_field_home();
        self.vmgr_filter_date_tab_back();
    }

    pub fn sec_filter_date_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(&self.sec_mode, SectionMode::Props { filter_state: FilterState::DateFilter { active_field: DateFilterField::Show, .. }, .. }) { break; }
            self.sec_filter_date_tab_back();
        }
    }

    pub fn sec_filter_date_field_end(&mut self) {
        self.sec_filter_date_field_home();
        self.sec_filter_date_tab_back();
    }

    pub fn vmgr_sort_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(&self.vmgr_state.mode, ViewMgrMode::Props { sort_state: SortState::Dialog { active_field: SortField::SortNewItems, .. }, .. }) { break; }
            self.vmgr_sort_tab_back();
        }
    }

    pub fn vmgr_sort_field_end(&mut self) {
        self.vmgr_sort_field_home();
        self.vmgr_sort_tab_back();
    }

    pub fn sec_sort_field_home(&mut self) {
        for _ in 0..Self::FIELD_WALK_MAX {
            if matches!(&self.sec_mode, SectionMode::Props { sort_state: SortState::Dialog { active_field: SortField::SortNewItems, .. }, .. }) { break; }
            self.sec_sort_tab_back();
        }
    }

    pub fn sec_sort_field_end(&mut self) {
        self.sec_sort_field_home();
        self.sec_sort_tab_back();
    }

    /// Space on a Column Properties setting: the head opens its picker, and
    /// anything else steps to its next value.
    ///
    /// Both Add forms already read Space this way -- `col_form_space` opens the
    /// category tree on a Head and cycles Position otherwise -- and a head's
    /// choices being a whole category tree, stepping one at a time through it
    /// is no use to anybody.  F3 opens the same picker.
    pub fn col_props_space(&mut self) {
        if matches!(self.col_mode,
                    ColMode::Props { active_field: PropsField::Head, .. }) {
            self.col_props_head_pick_open();
        } else {
            self.col_props_right();
        }
    }

    pub fn col_form_space(&mut self) {
        let is_head = matches!(&self.col_mode,
            ColMode::Form { active_field: ColFormField::Head, .. });
        if is_head { self.col_open_choices(); return; }
        if let ColMode::Form { active_field: ColFormField::Position, position, .. } = &mut self.col_mode {
            *position = match position { ColPos::Right => ColPos::Left, ColPos::Left => ColPos::Right };
        }
        if let ColMode::Form { active_field: ColFormField::InsertIn, insert_in, .. } = &mut self.col_mode {
            *insert_in = match insert_in {
                ColScope::AllSections    => ColScope::CurrentSection,
                ColScope::CurrentSection => ColScope::AllSections,
            };
        }
    }

    /// Space on a Section Add field: the same two cases.
    pub fn sec_form_space(&mut self) {
        match &self.sec_mode {
            SectionMode::Add { active_field: SectionFormField::Category, .. } => self.sec_open_choices(),
            SectionMode::Add { active_field: SectionFormField::Insert, .. }   => self.sec_form_toggle_insert(),
            _ => {}
        }
    }

    pub fn sec_form_toggle_insert(&mut self) {
        if let SectionMode::Add { insert, .. } = &mut self.sec_mode {
            *insert = match insert {
                SectionInsert::Below => SectionInsert::Above,
                SectionInsert::Above => SectionInsert::Below,
            };
        }
    }

    pub fn sec_form_left(&mut self) {
        if let SectionMode::Add { active_field: SectionFormField::Insert, .. } = &self.sec_mode {
            self.sec_form_toggle_insert();
        }
    }

    pub fn sec_form_right(&mut self) {
        if let SectionMode::Add { active_field: SectionFormField::Insert, .. } = &self.sec_mode {
            self.sec_form_toggle_insert();
        }
    }

    /// Alt+j / Alt+k — add a section without the Section Add form: pick a
    /// category and it is created, below or above the current one.
    pub fn sec_quick_add(&mut self, insert: SectionInsert) {
        if !matches!(self.sec_mode, SectionMode::Normal) { return; }
        if flatten_cats(&self.categories).is_empty() { return; }
        self.sec_mode = SectionMode::Choices {
            cat_idx:        None,
            insert,
            active_field:   SectionFormField::Category,
            picker_cursor:  0,
            picker_scroll:  0,
            confirm_delete: false,
            quick:          true,
        };
    }

    pub fn sec_open_choices(&mut self) {
        if let SectionMode::Add { cat_idx, insert, active_field } = &self.sec_mode {
            if *active_field == SectionFormField::Category {
                let cursor = cat_idx.unwrap_or(0);
                self.sec_mode = SectionMode::Choices {
                    cat_idx:        *cat_idx,
                    insert:         *insert,
                    active_field:   SectionFormField::Category,
                    picker_cursor:  cursor,
                    picker_scroll:  cursor.saturating_sub(9),
                    confirm_delete: false,
                    quick:          false,
                };
            }
        }
    }

    pub fn sec_choices_up(&mut self) {
        if let SectionMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.sec_mode {
            if *picker_cursor > 0 {
                *picker_cursor -= 1;
                if *picker_cursor < *picker_scroll { *picker_scroll = *picker_cursor; }
            }
        }
    }

    pub fn sec_choices_down(&mut self) {
        let vis = self.list_view.rows();
        let len = flatten_cats(&self.categories).len();
        if let SectionMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.sec_mode {
            if *picker_cursor + 1 < len {
                *picker_cursor += 1;
                if *picker_cursor >= *picker_scroll + vis { *picker_scroll = *picker_cursor + 1 - vis; }
            }
        }
    }
    pub fn sec_choices_pgup(&mut self) {
        let page = self.list_view.rows();
        if let SectionMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.sec_mode {
            *picker_cursor = picker_cursor.saturating_sub(page);
            *picker_scroll = picker_scroll.saturating_sub(page);
        }
    }
    pub fn sec_choices_pgdn(&mut self) {
        let page = self.list_view.rows();
        let vis  = page;
        let len = flatten_cats(&self.categories).len();
        if let SectionMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.sec_mode {
            if len > 0 {
                *picker_cursor = (*picker_cursor + page).min(len - 1);
                if *picker_cursor >= *picker_scroll + vis { *picker_scroll = *picker_cursor + 1 - vis; }
            }
        }
    }
    pub fn sec_choices_home(&mut self) {
        if let SectionMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.sec_mode {
            *picker_cursor = 0;
            *picker_scroll = 0;
        }
    }
    pub fn sec_choices_end(&mut self) {
        let vis = self.list_view.rows();
        let len = flatten_cats(&self.categories).len();
        if let SectionMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.sec_mode {
            if len > 0 {
                *picker_cursor = len - 1;
                *picker_scroll = picker_cursor.saturating_sub(vis.saturating_sub(1));
            }
        }
    }
    pub fn sec_choices_screen_top(&mut self) {
        let vis = self.list_view.rows();
        if let SectionMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.sec_mode {
            *picker_cursor = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
        }
    }
    pub fn sec_choices_screen_mid(&mut self) {
        let vis = self.list_view.rows();
        let len = flatten_cats(&self.categories).len();
        if let SectionMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.sec_mode {
            let start = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
            *picker_cursor = (start + vis / 2).min(len.saturating_sub(1));
        }
    }
    pub fn sec_choices_screen_bot(&mut self) {
        let vis = self.list_view.rows();
        let len = flatten_cats(&self.categories).len();
        if let SectionMode::Choices { picker_cursor, picker_scroll, .. } = &mut self.sec_mode {
            let start = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
            *picker_cursor = (start + vis.saturating_sub(1)).min(len.saturating_sub(1));
        }
    }

    pub fn sec_choices_confirm(&mut self) {
        if let SectionMode::Choices { cat_idx: _, insert, active_field, picker_cursor, quick, .. }
            = &self.sec_mode
        {
            let insert       = *insert;
            let active_field = *active_field;
            let picked       = *picker_cursor;
            let quick        = *quick;
            self.sec_mode = SectionMode::Add {
                cat_idx:      Some(picked),
                insert,
                active_field,
            };
            // No form to go back to, so the pick is the confirmation.
            if quick { self.sec_form_confirm(); }
        }
    }

    pub fn sec_choices_cancel(&mut self) {
        if let SectionMode::Choices { cat_idx, insert, active_field, quick, .. } = &self.sec_mode {
            let cat_idx      = *cat_idx;
            let insert       = *insert;
            let active_field = *active_field;
            self.sec_mode = if *quick {
                SectionMode::Normal
            } else {
                SectionMode::Add { cat_idx, insert, active_field }
            };
        }
    }

    pub fn sec_choices_begin_delete(&mut self) {
        let flat = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        let pc = match &self.sec_mode {
            SectionMode::Choices { picker_cursor, .. } => *picker_cursor,
            _ => return,
        };
        if flat.get(pc).map(|e| cat_is_protected(e)).unwrap_or(true) { return; }
        if let SectionMode::Choices { confirm_delete, .. } = &mut self.sec_mode {
            *confirm_delete = true;
        }
    }

    pub fn sec_choices_delete_confirm(&mut self) {
        let pc = match &self.sec_mode {
            SectionMode::Choices { confirm_delete, picker_cursor, .. } => {
                if !*confirm_delete { return; }
                *picker_cursor
            }
            _ => return,
        };
        if let SectionMode::Choices { confirm_delete, .. } = &mut self.sec_mode {
            *confirm_delete = false;
        }
        self.cat_state.cursor = pc;
        self.cat_delete();
        let new_cur = self.cat_state.cursor;
        if let SectionMode::Choices { picker_cursor, .. } = &mut self.sec_mode {
            *picker_cursor = new_cur;
        }
    }

    pub fn sec_choices_delete_cancel(&mut self) {
        if let SectionMode::Choices { confirm_delete, .. } = &mut self.sec_mode {
            *confirm_delete = false;
        }
    }

    // ── Section Properties ────────────────────────────────────────────────────

    pub fn sec_open_props(&mut self) {
        let sec_idx = match self.cursor {
            CursorPos::SectionHead(s) => s,
            _ => return,
        };
        if sec_idx >= self.view.sections.len() { return; }
        let name = self.view.sections[sec_idx].name.clone();
        let head_cur = name.chars().count();
        self.sec_mode = SectionMode::Props {
            editing: false,
            pre_edit: None,
            head_pick: None,
            head_picked: None,
            sec_idx,
            head_buf:      name,
            head_cur,
            head_scroll:   head_cur.saturating_sub(21),
            active_field:  SecPropsField::Head,
            sort_state:    SortState::Closed,
            filter_state:  FilterState::Closed,
            filter_scroll: 0,
            filter_cursor: 0,
        };
    }

    pub fn sec_props_tab(&mut self) {
        if let SectionMode::Props { editing, pre_edit, .. } = &mut self.sec_mode {
            *editing = false; *pre_edit = None;
        }
        if let SectionMode::Props { active_field, .. } = &mut self.sec_mode {
            *active_field = match active_field {
                SecPropsField::Head        => SecPropsField::ItemSorting,
                SecPropsField::ItemSorting => SecPropsField::Filter,
                SecPropsField::Filter      => SecPropsField::Head,
            };
        }
    }

    /// The other way round the three settings.
    ///
    /// There was no backward step: BackTab and Up both called `sec_props_tab`,
    /// so Up moved *down* and getting to the setting above meant going forward
    /// twice.  Every other box has had both directions all along.
    pub fn sec_props_tab_back(&mut self) {
        if let SectionMode::Props { editing, pre_edit, .. } = &mut self.sec_mode {
            *editing = false; *pre_edit = None;
        }
        if let SectionMode::Props { active_field, .. } = &mut self.sec_mode {
            *active_field = match active_field {
                SecPropsField::Head        => SecPropsField::Filter,
                SecPropsField::ItemSorting => SecPropsField::Head,
                SecPropsField::Filter      => SecPropsField::ItemSorting,
            };
        }
    }

    pub fn sec_filter_list_up(&mut self) {
        if let SectionMode::Props { filter_cursor, filter_scroll, .. } = &mut self.sec_mode {
            if *filter_cursor > 0 {
                *filter_cursor -= 1;
                if *filter_cursor < *filter_scroll { *filter_scroll = *filter_cursor; }
            }
        }
    }

    pub fn sec_filter_list_down(&mut self) {
        let sec_idx = match &self.sec_mode {
            SectionMode::Props { sec_idx, .. } => *sec_idx,
            _ => return,
        };
        let count = self.view.sections.get(sec_idx).map(|s| s.filter.len()).unwrap_or(0);
        if let SectionMode::Props { filter_cursor, filter_scroll, .. } = &mut self.sec_mode {
            if *filter_cursor + 1 < count {
                *filter_cursor += 1;
                if *filter_cursor >= *filter_scroll + 2 { *filter_scroll = *filter_cursor - 1; }
            }
        }
    }

    pub fn sec_props_confirm(&mut self) {
        self.push_undo();
        if let SectionMode::Props { sec_idx, ref head_buf, head_picked, .. } = self.sec_mode {
            let trimmed = head_buf.trim().to_string();
            if sec_idx < self.view.sections.len() {
                // Same two verbs as the column's box: F3 re-points the section
                // at another category, a typed head renames it.
                if let Some(cat_id) = head_picked {
                    self.view.sections[sec_idx].cat_id = cat_id;
                }
                if !trimmed.is_empty() {
                    self.view.sections[sec_idx].name = trimmed;
                }
            }
        }
        self.sec_mode = SectionMode::Normal;
    }

    // ── Section Properties: the Head field's category picker ──────────────
    //
    // The same pair of verbs as the column's, for the same reason: a section
    // head is a category, so F3 chooses which one and F2 renames the section.

    /// F2 (EDIT) or `i`: open the head for text.
    pub fn sec_props_begin_edit(&mut self) {
        let SectionMode::Props { head_buf, active_field: SecPropsField::Head, .. } = &self.sec_mode
            else { return };
        let before = head_buf.clone();
        if let SectionMode::Props { editing, pre_edit, head_cur, head_scroll, .. } = &mut self.sec_mode {
            // Caret on the first character; see `col_props_begin_edit`.
            *head_cur    = 0;
            *head_scroll = 0;
            *editing     = true;
            *pre_edit    = Some(before);
        }
    }

    /// ENTER with the head open: keep it, and leave the box open.
    pub fn sec_props_end_edit(&mut self) {
        if let SectionMode::Props { editing, pre_edit, .. } = &mut self.sec_mode {
            *editing  = false;
            *pre_edit = None;
        }
    }

    /// Esc with the head open: put it back, and leave the box open.
    pub fn sec_props_cancel_edit(&mut self) {
        let Some(before) = (match &self.sec_mode {
            SectionMode::Props { pre_edit, .. } => pre_edit.clone(),
            _ => None,
        }) else { return };
        if let SectionMode::Props { head_buf, head_cur, head_scroll, editing, pre_edit, .. } =
            &mut self.sec_mode
        {
            *head_cur = before.chars().count();
            *head_scroll = 0;
            *head_buf = before;
            *editing  = false;
            *pre_edit = None;
        }
    }

    pub fn sec_props_editing(&self) -> bool {
        matches!(self.sec_mode, SectionMode::Props { editing: true, .. })
    }

    pub fn sec_props_head_pick_open(&mut self) {
        let sec_idx = match &self.sec_mode {
            SectionMode::Props { sec_idx, active_field: SecPropsField::Head, head_pick: None, .. } =>
                *sec_idx,
            _ => return,
        };
        if sec_idx >= self.view.sections.len() { return; }
        let cat_id = self.view.sections[sec_idx].cat_id;
        let flat   = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        let cur = flat.iter().position(|c| c.id == cat_id).unwrap_or(0);
        if let SectionMode::Props { head_pick, .. } = &mut self.sec_mode {
            *head_pick = Some(HeadPick::at(cur));
        }
    }

    pub fn sec_props_head_pick_step(&mut self, delta: isize) {
        let len = flatten_cats(&self.categories).len();
        if let SectionMode::Props { head_pick: Some(p), .. } = &mut self.sec_mode {
            p.step(delta, len);
        }
    }

    pub fn sec_props_head_pick_confirm(&mut self) {
        let pick = match &self.sec_mode {
            SectionMode::Props { head_pick: Some(p), .. } => *p,
            _ => return,
        };
        let flat = flatten_cats(&self.categories);
        let chosen = flat.get(pick.cursor).map(|c| (c.id, c.name.clone()));
        if let SectionMode::Props { head_pick, head_picked, head_buf, head_cur, head_scroll, .. } =
            &mut self.sec_mode
        {
            *head_pick = None;
            if let Some((cat_id, name)) = chosen {
                *head_picked = Some(cat_id);
                *head_cur    = name.chars().count();
                // Zero, not a hand-rolled offset: `text_field_spans` clamps a
                // stored scroll so the caret stays visible, so 0 shows the
                // chosen name from its start and only scrolls if it has to.
                // The two boxes give their head fields different widths, so
                // anything computed here would be right in one and wrong in
                // the other.
                *head_scroll = 0;
                *head_buf    = name;
            }
        }
    }

    pub fn sec_props_head_pick_cancel(&mut self) {
        if let SectionMode::Props { head_pick, .. } = &mut self.sec_mode { *head_pick = None; }
    }

    pub fn sec_props_head_pick_open_p(&self) -> bool {
        matches!(self.sec_mode, SectionMode::Props { head_pick: Some(_), .. })
    }

    pub fn sec_props_cancel(&mut self) {
        self.sec_mode = SectionMode::Normal;
    }

    // ── Filter picker ─────────────────────────────────────────────────────────

    pub fn sec_open_filter_picker(&mut self) {
        let (sec_idx, filter_cursor) = match &self.sec_mode {
            SectionMode::Props { sec_idx, filter_cursor, active_field: SecPropsField::Filter, .. } =>
                (*sec_idx, *filter_cursor),
            _ => return,
        };
        let filter = if sec_idx < self.view.sections.len() {
            self.view.sections[sec_idx].filter.as_slice()
        } else {
            &[]
        };
        let entries: HashMap<usize, FilterOp> = filter.iter().map(|e| (e.cat_id, e.op)).collect();
        // Land on the category the Filter list cursor is sitting on.
        let (cursor, scroll) = filter_picker_start(&flatten_cats(&self.categories), filter, filter_cursor);
        if let SectionMode::Props { ref mut filter_state, .. } = self.sec_mode {
            *filter_state = FilterState::Open { cursor, scroll, entries };
        }
    }

    pub fn sec_filter_picker_up(&mut self) {
        if let SectionMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.sec_mode {
            if *cursor > 0 {
                *cursor -= 1;
                if *cursor < *scroll { *scroll = *cursor; }
            }
        }
    }

    pub fn sec_filter_picker_down(&mut self) {
        let vis = self.list_view.rows();
        let count = flatten_cats(&self.categories).len();
        if let SectionMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.sec_mode {
            if *cursor + 1 < count {
                *cursor += 1;
                if *cursor >= *scroll + vis { *scroll = *cursor + 1 - vis; }
            }
        }
    }

    pub fn sec_filter_picker_pgup(&mut self) {
        let n = self.list_view.rows();
        if let SectionMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.sec_mode {
            *cursor = cursor.saturating_sub(n);
            *scroll = scroll.saturating_sub(n);
        }
    }

    pub fn sec_filter_picker_pgdn(&mut self) {
        let n   = self.list_view.rows();
        let vis = n;
        let count = flatten_cats(&self.categories).len();
        if let SectionMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.sec_mode {
            *cursor = (*cursor + n).min(count.saturating_sub(1));
            if *cursor >= *scroll + vis { *scroll = *cursor + 1 - vis; }
        }
    }

    pub fn sec_filter_picker_home(&mut self) {
        if let SectionMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.sec_mode {
            *cursor = 0;
            *scroll = 0;
        }
    }
    pub fn sec_filter_picker_end(&mut self) {
        let vis = self.list_view.rows();
        let count = flatten_cats(&self.categories).len();
        if let SectionMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.sec_mode {
            *cursor = count.saturating_sub(1);
            *scroll = cursor.saturating_sub(vis.saturating_sub(1));
        }
    }
    pub fn sec_filter_picker_screen_top(&mut self) {
        let vis = self.list_view.rows();
        if let SectionMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.sec_mode {
            *cursor = stored_scroll_start(*scroll, *cursor, vis);
        }
    }
    pub fn sec_filter_picker_screen_mid(&mut self) {
        let vis = self.list_view.rows();
        let count = flatten_cats(&self.categories).len();
        if let SectionMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.sec_mode {
            let start = stored_scroll_start(*scroll, *cursor, vis);
            *cursor = (start + vis / 2).min(count.saturating_sub(1));
        }
    }
    pub fn sec_filter_picker_screen_bot(&mut self) {
        let vis = self.list_view.rows();
        let count = flatten_cats(&self.categories).len();
        if let SectionMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.sec_mode {
            let start = stored_scroll_start(*scroll, *cursor, vis);
            *cursor = (start + vis.saturating_sub(1)).min(count.saturating_sub(1));
        }
    }

    /// Cycle the filter status of the category at the cursor: (none) → Include → Exclude → (none).
    /// Date categories open the date filter dialog instead.
    pub fn sec_filter_picker_toggle(&mut self) {
        let cat = {
            let flat = flatten_cats(&self.categories);
            match &self.sec_mode {
                SectionMode::Props { filter_state: FilterState::Open { cursor, .. }, .. } => {
                    flat.get(*cursor).map(|c| (c.id, c.kind))
                }
                _ => None,
            }
        };
        let Some((cat_id, kind)) = cat else { return; };
        if kind == CategoryKind::Date { self.sec_filter_date_open(); return; }
        if let SectionMode::Props { filter_state: FilterState::Open { entries, .. }, .. } = &mut self.sec_mode {
            match entries.get(&cat_id).copied() {
                None                     => { entries.insert(cat_id, FilterOp::Include); }
                Some(FilterOp::Include)  => { entries.insert(cat_id, FilterOp::Exclude); }
                Some(FilterOp::Exclude)  => { entries.remove(&cat_id); }
            }
        }
    }

    /// Confirm the filter picker: write working entries to the section.
    pub fn sec_filter_picker_confirm(&mut self) {
        self.push_undo();
        let flat = flatten_cats(&self.categories);
        let (sec_idx, entries) = match &self.sec_mode {
            SectionMode::Props {
                sec_idx,
                filter_state: FilterState::Open { entries, .. }, ..
            } => (*sec_idx, entries.clone()),
            _ => return,
        };
        if sec_idx < self.view.sections.len() {
            // Rebuild in flat-cats order for deterministic serialization.
            let new_filter: Vec<FilterEntry> = flat.iter()
                .filter_map(|c| entries.get(&c.id).map(|&op| FilterEntry { cat_id: c.id, op }))
                .collect();
            self.view.sections[sec_idx].filter = new_filter;
        }
        let count = self.view.sections.get(sec_idx).map(|s| s.filter.len()).unwrap_or(0);
        if let SectionMode::Props { ref mut filter_state, ref mut filter_cursor, ref mut filter_scroll, .. } = self.sec_mode {
            *filter_state = FilterState::Closed;
            clamp_list_cursor(filter_cursor, filter_scroll, count, FILTER_VIS);
        }
    }

    pub fn sec_filter_picker_cancel(&mut self) {
        if let SectionMode::Props { ref mut filter_state, .. } = self.sec_mode {
            *filter_state = FilterState::Closed;
        }
    }

    // ── ViewMgr filter picker ─────────────────────────────────────────────────

    pub fn vmgr_open_filter_picker(&mut self) {
        let filter_cursor = match &self.vmgr_state.mode {
            ViewMgrMode::Props { filter_cursor, active_field: ViewPropsField::Filter, .. } => *filter_cursor,
            _ => return,
        };
        let v_cursor = self.vmgr_state.cursor;
        let voi      = self.view_order_idx;
        let (entries, cursor, scroll) = {
            let view_ref = if v_cursor == voi { &self.view }
                           else {
                               let ii = if v_cursor < voi { v_cursor } else { v_cursor - 1 };
                               &self.inactive_views[ii]
                           };
            let entries: HashMap<usize, FilterOp> =
                view_ref.filter.iter().map(|e| (e.cat_id, e.op)).collect();
            // Land on the category the Filter list cursor is sitting on.
            let (c, s) = filter_picker_start(&flatten_cats(&self.categories), &view_ref.filter, filter_cursor);
            (entries, c, s)
        };
        if let ViewMgrMode::Props { ref mut filter_state, .. } = self.vmgr_state.mode {
            *filter_state = FilterState::Open { cursor, scroll, entries };
        }
    }

    pub fn vmgr_filter_picker_up(&mut self) {
        if let ViewMgrMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.vmgr_state.mode {
            if *cursor > 0 {
                *cursor -= 1;
                if *cursor < *scroll { *scroll = *cursor; }
            }
        }
    }

    pub fn vmgr_filter_picker_down(&mut self) {
        let vis = self.list_view.rows();
        let count = flatten_cats(&self.categories).len();
        if let ViewMgrMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.vmgr_state.mode {
            if *cursor + 1 < count {
                *cursor += 1;
                if *cursor >= *scroll + vis { *scroll = *cursor + 1 - vis; }
            }
        }
    }

    pub fn vmgr_filter_picker_pgup(&mut self) {
        let n = self.list_view.rows();
        if let ViewMgrMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.vmgr_state.mode {
            *cursor = cursor.saturating_sub(n);
            *scroll = scroll.saturating_sub(n);
        }
    }

    pub fn vmgr_filter_picker_pgdn(&mut self) {
        let n   = self.list_view.rows();
        let vis = n;
        let count = flatten_cats(&self.categories).len();
        if let ViewMgrMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.vmgr_state.mode {
            *cursor = (*cursor + n).min(count.saturating_sub(1));
            if *cursor >= *scroll + vis { *scroll = *cursor + 1 - vis; }
        }
    }

    pub fn vmgr_filter_picker_home(&mut self) {
        if let ViewMgrMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.vmgr_state.mode {
            *cursor = 0;
            *scroll = 0;
        }
    }

    pub fn vmgr_filter_picker_end(&mut self) {
        let vis = self.list_view.rows();
        let count = flatten_cats(&self.categories).len();
        if let ViewMgrMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.vmgr_state.mode {
            *cursor = count.saturating_sub(1);
            *scroll = cursor.saturating_sub(vis.saturating_sub(1));
        }
    }

    pub fn vmgr_filter_picker_screen_top(&mut self) {
        let vis = self.list_view.rows();
        if let ViewMgrMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.vmgr_state.mode {
            *cursor = stored_scroll_start(*scroll, *cursor, vis);
        }
    }
    pub fn vmgr_filter_picker_screen_mid(&mut self) {
        let vis = self.list_view.rows();
        let count = flatten_cats(&self.categories).len();
        if let ViewMgrMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.vmgr_state.mode {
            let start = stored_scroll_start(*scroll, *cursor, vis);
            *cursor = (start + vis / 2).min(count.saturating_sub(1));
        }
    }
    pub fn vmgr_filter_picker_screen_bot(&mut self) {
        let vis = self.list_view.rows();
        let count = flatten_cats(&self.categories).len();
        if let ViewMgrMode::Props { filter_state: FilterState::Open { cursor, scroll, .. }, .. } = &mut self.vmgr_state.mode {
            let start = stored_scroll_start(*scroll, *cursor, vis);
            *cursor = (start + vis.saturating_sub(1)).min(count.saturating_sub(1));
        }
    }

    pub fn vmgr_filter_picker_toggle(&mut self) {
        let cat = {
            let flat = flatten_cats(&self.categories);
            match &self.vmgr_state.mode {
                ViewMgrMode::Props { filter_state: FilterState::Open { cursor, .. }, .. } => {
                    flat.get(*cursor).map(|c| (c.id, c.kind))
                }
                _ => None,
            }
        };
        let Some((cat_id, kind)) = cat else { return; };
        // Date categories open the date filter dialog instead of cycling +/-.
        if kind == CategoryKind::Date { self.vmgr_filter_date_open(); return; }
        if let ViewMgrMode::Props { filter_state: FilterState::Open { entries, .. }, .. } = &mut self.vmgr_state.mode {
            match entries.get(&cat_id).copied() {
                None                    => { entries.insert(cat_id, FilterOp::Include); }
                Some(FilterOp::Include) => { entries.insert(cat_id, FilterOp::Exclude); }
                Some(FilterOp::Exclude) => { entries.remove(&cat_id); }
            }
        }
    }

    pub fn vmgr_filter_picker_confirm(&mut self) {
        let is_new = matches!(&self.vmgr_state.mode, ViewMgrMode::Props { is_new: true, .. });
        let flat = flatten_cats(&self.categories);
        let entries = match &self.vmgr_state.mode {
            ViewMgrMode::Props { filter_state: FilterState::Open { entries, .. }, .. } => entries.clone(),
            _ => return,
        };
        let new_filter: Vec<FilterEntry> = flat.iter()
            .filter_map(|c| entries.get(&c.id).map(|&op| FilterEntry { cat_id: c.id, op }))
            .collect();
        if !is_new { self.push_undo(); }
        let v_cursor = self.vmgr_state.cursor;
        let voi      = self.view_order_idx;
        if v_cursor == voi {
            self.view.filter = new_filter;
        } else {
            let ii = if v_cursor < voi { v_cursor } else { v_cursor - 1 };
            if ii < self.inactive_views.len() {
                self.inactive_views[ii].filter = new_filter;
            }
        }
        let count = self.vmgr_filter_count();
        if let ViewMgrMode::Props { ref mut filter_state, ref mut filter_cursor, ref mut filter_scroll, .. } = self.vmgr_state.mode {
            *filter_state = FilterState::Closed;
            clamp_list_cursor(filter_cursor, filter_scroll, count, FILTER_VIS);
        }
    }

    pub fn vmgr_filter_picker_cancel(&mut self) {
        if let ViewMgrMode::Props { ref mut filter_state, .. } = self.vmgr_state.mode {
            *filter_state = FilterState::Closed;
        }
    }

    // ── ViewMgr date filter dialog ────────────────────────────────────────────

    /// Open the date filter dialog for the category under the picker cursor.
    /// Only does anything if that category has kind == Date.
    /// F2 (EDIT) or `i` on Start or End: open the date for text.
    ///
    /// One pair of verbs serves both boxes -- `FilterState::DateFilter` is the
    /// same variant whether it hangs off View Properties or Section
    /// Properties, so only reaching it differs.
    pub fn filter_date_begin_edit(fs: &mut FilterState) {
        let FilterState::DateFilter { active_field, start_buf, end_buf, .. } = fs else { return };
        let before = match active_field {
            DateFilterField::Start => start_buf.clone(),
            DateFilterField::End   => end_buf.clone(),
            _ => return,
        };
        if let FilterState::DateFilter { active_field, editing, pre_edit,
                                         start_cur, end_cur, .. } = fs {
            // Caret on the first character; see `col_props_begin_edit`.
            match active_field {
                DateFilterField::Start => *start_cur = 0,
                DateFilterField::End   => *end_cur   = 0,
                _ => {}
            }
            *editing  = true;
            *pre_edit = Some(before);
        }
    }

    /// DEL: empty the date under the cursor.  See `col_props_clear_field`.
    pub fn filter_date_clear_field(fs: &mut FilterState) {
        let FilterState::DateFilter { active_field, start_buf, start_cur,
                                      end_buf, end_cur, editing, .. } = fs else { return };
        if *editing { return; }
        match active_field {
            DateFilterField::Start => { start_buf.clear(); *start_cur = 0; }
            DateFilterField::End   => { end_buf.clear();   *end_cur = 0; }
            _ => {}
        }
    }

    pub fn vmgr_filter_date_clear_field(&mut self) {
        if let ViewMgrMode::Props { filter_state, .. } = &mut self.vmgr_state.mode {
            Self::filter_date_clear_field(filter_state);
        }
    }

    pub fn sec_filter_date_clear_field(&mut self) {
        if let SectionMode::Props { filter_state, .. } = &mut self.sec_mode {
            Self::filter_date_clear_field(filter_state);
        }
    }

    pub fn filter_date_end_edit(fs: &mut FilterState) {
        if let FilterState::DateFilter { editing, pre_edit, .. } = fs {
            *editing  = false;
            *pre_edit = None;
        }
    }

    pub fn filter_date_cancel_edit(fs: &mut FilterState) {
        let FilterState::DateFilter { active_field, start_buf, start_cur, end_buf, end_cur,
                                      editing, pre_edit, .. } = fs else { return };
        let Some(before) = pre_edit.take() else { return };
        let n = before.chars().count();
        match active_field {
            DateFilterField::Start => { *start_cur = n; *start_buf = before; }
            DateFilterField::End   => { *end_cur   = n; *end_buf   = before; }
            _ => {}
        }
        *editing = false;
    }

    pub fn vmgr_filter_date_begin_edit(&mut self) {
        if let ViewMgrMode::Props { filter_state, .. } = &mut self.vmgr_state.mode {
            Self::filter_date_begin_edit(filter_state);
        }
    }
    pub fn vmgr_filter_date_end_edit(&mut self) {
        if let ViewMgrMode::Props { filter_state, .. } = &mut self.vmgr_state.mode {
            Self::filter_date_end_edit(filter_state);
        }
    }
    pub fn vmgr_filter_date_cancel_edit(&mut self) {
        if let ViewMgrMode::Props { filter_state, .. } = &mut self.vmgr_state.mode {
            Self::filter_date_cancel_edit(filter_state);
        }
    }
    pub fn vmgr_filter_date_editing(&self) -> bool {
        matches!(&self.vmgr_state.mode,
                 ViewMgrMode::Props { filter_state: FilterState::DateFilter { editing: true, .. }, .. })
    }

    pub fn sec_filter_date_begin_edit(&mut self) {
        if let SectionMode::Props { filter_state, .. } = &mut self.sec_mode {
            Self::filter_date_begin_edit(filter_state);
        }
    }
    pub fn sec_filter_date_end_edit(&mut self) {
        if let SectionMode::Props { filter_state, .. } = &mut self.sec_mode {
            Self::filter_date_end_edit(filter_state);
        }
    }
    pub fn sec_filter_date_cancel_edit(&mut self) {
        if let SectionMode::Props { filter_state, .. } = &mut self.sec_mode {
            Self::filter_date_cancel_edit(filter_state);
        }
    }
    pub fn sec_filter_date_editing(&self) -> bool {
        matches!(&self.sec_mode,
                 SectionMode::Props { filter_state: FilterState::DateFilter { editing: true, .. }, .. })
    }

    pub fn vmgr_filter_date_open(&mut self) {
        let flat = flatten_cats(&self.categories);
        let (cursor, scroll, entries, cat_id, kind) = match &self.vmgr_state.mode {
            ViewMgrMode::Props { filter_state: FilterState::Open { cursor, scroll, entries }, .. } => {
                let cat = flat.get(*cursor);
                let (id, k) = cat.map(|c| (c.id, c.kind)).unwrap_or((0, crate::model::CategoryKind::Standard));
                (*cursor, *scroll, entries.clone(), id, k)
            }
            _ => return,
        };
        if kind != crate::model::CategoryKind::Date { return; }
        let v_cursor = self.vmgr_state.cursor;
        let voi      = self.view_order_idx;
        let existing = if v_cursor == voi { &self.view } else {
            let ii = if v_cursor < voi { v_cursor } else { v_cursor - 1 };
            &self.inactive_views[ii]
        };
        let (show, start_buf, end_buf, range, fmt_code) = existing.date_filter.as_ref()
            .filter(|df| df.cat_id == cat_id)
            .map(|df| (
                if df.assigned { DateFilterShow::Assigned } else { DateFilterShow::NotAssigned },
                df.start.as_ref().map(|b| format_date_bound(b)).unwrap_or_default(),
                df.end.as_ref().map(|b| format_date_bound(b)).unwrap_or_default(),
                df.range,
                find_date_fmt_code(existing, cat_id),
            ))
            .unwrap_or_else(|| {
                // No date filter yet: fall back to the picker's own +/- for this category.
                let show = match existing.filter.iter().find(|e| e.cat_id == cat_id).map(|e| e.op) {
                    Some(FilterOp::Exclude) => DateFilterShow::NotAssigned,
                    _                       => DateFilterShow::Assigned,
                };
                (show, String::new(), String::new(), DateFilterRange::Inside,
                 find_date_fmt_code(existing, cat_id))
            });
        if let ViewMgrMode::Props { ref mut filter_state, .. } = self.vmgr_state.mode {
            *filter_state = FilterState::DateFilter {
                editing: false,
                pre_edit: None,
                cat_id, show, start_buf, start_cur: 0, end_buf, end_cur: 0,
                range, active_field: DateFilterField::Show, fmt_code,
                cal: None,
                err_flash: None, help: false,
                picker_cursor: cursor, picker_scroll: scroll, picker_entries: entries,
            };
        }
    }

    pub fn vmgr_filter_date_tab(&mut self) {
        self.vmgr_filter_date_end_edit();
        let input = self.date_globals.input;
        if self.vmgr_date_fs().is_some_and(|fs| date_filter_block_exit(fs, &input)) { return; }
        if let ViewMgrMode::Props { filter_state: FilterState::DateFilter { active_field, show, start_buf, end_buf, .. }, .. } = &mut self.vmgr_state.mode {
            let has_bounds = !start_buf.trim().is_empty() || !end_buf.trim().is_empty();
            *active_field = date_filter_field_next(*active_field, *show, has_bounds);
        }
    }

    pub fn vmgr_filter_date_tab_back(&mut self) {
        self.vmgr_filter_date_end_edit();
        let input = self.date_globals.input;
        if self.vmgr_date_fs().is_some_and(|fs| date_filter_block_exit(fs, &input)) { return; }
        if let ViewMgrMode::Props { filter_state: FilterState::DateFilter { active_field, show, start_buf, end_buf, .. }, .. } = &mut self.vmgr_state.mode {
            let has_bounds = !start_buf.trim().is_empty() || !end_buf.trim().is_empty();
            *active_field = date_filter_field_prev(*active_field, *show, has_bounds);
        }
    }

    // ── Date filter calendar (F3 on Start/End) ────────────────────────────────

    fn vmgr_date_fs(&mut self) -> Option<&mut FilterState> {
        match &mut self.vmgr_state.mode {
            ViewMgrMode::Props { filter_state, .. } => Some(filter_state),
            _ => None,
        }
    }

    pub fn vmgr_filter_date_cal_open(&mut self) {
        let input = self.date_globals.input;
        if let Some(fs) = self.vmgr_date_fs() { date_filter_cal_open(fs, &input); }
    }
    pub fn vmgr_filter_date_cal_step(&mut self, step: CalStep) {
        if let Some(fs) = self.vmgr_date_fs() { date_filter_cal_step(fs, step); }
    }
    pub fn vmgr_filter_date_cal_confirm(&mut self) {
        if let Some(fs) = self.vmgr_date_fs() { date_filter_cal_confirm(fs); }
    }
    pub fn vmgr_filter_date_cal_cancel(&mut self) {
        if let Some(fs) = self.vmgr_date_fs() { date_filter_cal_cancel(fs); }
    }

    pub fn vmgr_filter_date_help_open(&mut self) {
        if let Some(fs) = self.vmgr_date_fs() { date_filter_help_open(fs); }
    }
    pub fn vmgr_filter_date_help_close(&mut self) {
        if let Some(fs) = self.vmgr_date_fs() { date_filter_help_close(fs); }
    }

    pub fn vmgr_filter_date_toggle(&mut self) {
        if let ViewMgrMode::Props { filter_state: FilterState::DateFilter { show, range, active_field, .. }, .. } = &mut self.vmgr_state.mode {
            match *active_field {
                DateFilterField::Show  => *show = date_filter_show_next(*show),
                DateFilterField::Range => *range = if *range == DateFilterRange::Inside { DateFilterRange::Outside } else { DateFilterRange::Inside },
                _ => {}
            }
        }
    }

    pub fn vmgr_filter_date_confirm(&mut self) {
        let input = self.date_globals.input;
        if self.vmgr_date_fs().is_some_and(|fs| date_filter_block_exit(fs, &input)) { return; }
        let (cat_id, show, start_buf, end_buf, range, fmt_code, picker_cursor, picker_scroll, picker_entries) =
            match &self.vmgr_state.mode {
                ViewMgrMode::Props { filter_state: FilterState::DateFilter {
                    cat_id, show, start_buf, end_buf, range, fmt_code,
                    picker_cursor, picker_scroll, picker_entries, ..
                }, .. } => (*cat_id, *show, start_buf.clone(), end_buf.clone(),
                            *range, fmt_code.clone(), *picker_cursor, *picker_scroll, picker_entries.clone()),
                _ => return,
            };
        let start = parse_date_bound(&start_buf, &fmt_code, &input);
        let end   = parse_date_bound(&end_buf, &fmt_code, &input);
        let new_df = build_date_filter(cat_id, show, start, end, range);
        let new_op = date_filter_op(show);
        let is_new = matches!(&self.vmgr_state.mode, ViewMgrMode::Props { is_new: true, .. });
        if !is_new { self.push_undo(); }
        let v_cursor = self.vmgr_state.cursor;
        let voi      = self.view_order_idx;
        if v_cursor == voi {
            self.view.date_filter = new_df;
            sync_filter_entry(&mut self.view.filter, cat_id, new_op);
        } else {
            let ii = if v_cursor < voi { v_cursor } else { v_cursor - 1 };
            if ii < self.inactive_views.len() {
                self.inactive_views[ii].date_filter = new_df;
                sync_filter_entry(&mut self.inactive_views[ii].filter, cat_id, new_op);
            }
        }
        // Keep the picker's working set in step so the marker updates on return.
        let mut picker_entries = picker_entries;
        sync_filter_entry_map(&mut picker_entries, cat_id, new_op);
        let count = self.vmgr_filter_count();
        if let ViewMgrMode::Props { filter_cursor, filter_scroll, .. } = &mut self.vmgr_state.mode {
            clamp_list_cursor(filter_cursor, filter_scroll, count, FILTER_VIS);
        }
        if let ViewMgrMode::Props { ref mut filter_state, .. } = self.vmgr_state.mode {
            *filter_state = FilterState::Open {
                cursor:  picker_cursor,
                scroll:  picker_scroll,
                entries: picker_entries,
            };
        }
    }

    pub fn vmgr_filter_date_cancel(&mut self) {
        let (picker_cursor, picker_scroll, picker_entries) = match &self.vmgr_state.mode {
            ViewMgrMode::Props { filter_state: FilterState::DateFilter {
                picker_cursor, picker_scroll, picker_entries, ..
            }, .. } => (*picker_cursor, *picker_scroll, picker_entries.clone()),
            _ => return,
        };
        if let ViewMgrMode::Props { ref mut filter_state, .. } = self.vmgr_state.mode {
            *filter_state = FilterState::Open {
                cursor:  picker_cursor,
                scroll:  picker_scroll,
                entries: picker_entries,
            };
        }
    }

    // ── Section date filter dialog ────────────────────────────────────────────

    pub fn sec_filter_date_open(&mut self) {
        let flat = flatten_cats(&self.categories);
        let (cursor, scroll, entries, cat_id, kind) = match &self.sec_mode {
            SectionMode::Props { filter_state: FilterState::Open { cursor, scroll, entries }, .. } => {
                let cat = flat.get(*cursor);
                let (id, k) = cat.map(|c| (c.id, c.kind)).unwrap_or((0, crate::model::CategoryKind::Standard));
                (*cursor, *scroll, entries.clone(), id, k)
            }
            _ => return,
        };
        if kind != crate::model::CategoryKind::Date { return; }
        let sec_idx = match &self.sec_mode {
            SectionMode::Props { sec_idx, .. } => *sec_idx,
            _ => return,
        };
        let (show, start_buf, end_buf, range, fmt_code) = self.view.sections
            .get(sec_idx)
            .and_then(|s| s.date_filter.as_ref())
            .filter(|df| df.cat_id == cat_id)
            .map(|df| (
                if df.assigned { DateFilterShow::Assigned } else { DateFilterShow::NotAssigned },
                df.start.as_ref().map(|b| format_date_bound(b)).unwrap_or_default(),
                df.end.as_ref().map(|b| format_date_bound(b)).unwrap_or_default(),
                df.range,
                find_date_fmt_code(&self.view, cat_id),
            ))
            .unwrap_or_else(|| {
                // No date filter yet: fall back to the picker's own +/- for this category.
                let show = match entries.get(&cat_id).copied() {
                    Some(FilterOp::Exclude) => DateFilterShow::NotAssigned,
                    _                       => DateFilterShow::Assigned,
                };
                (show, String::new(), String::new(), DateFilterRange::Inside,
                 find_date_fmt_code(&self.view, cat_id))
            });
        if let SectionMode::Props { ref mut filter_state, .. } = self.sec_mode {
            *filter_state = FilterState::DateFilter {
                editing: false,
                pre_edit: None,
                cat_id, show, start_buf, start_cur: 0, end_buf, end_cur: 0,
                range, active_field: DateFilterField::Show, fmt_code,
                cal: None,
                err_flash: None, help: false,
                picker_cursor: cursor, picker_scroll: scroll, picker_entries: entries,
            };
        }
    }

    pub fn sec_filter_date_tab(&mut self) {
        self.sec_filter_date_end_edit();
        let input = self.date_globals.input;
        if self.sec_date_fs().is_some_and(|fs| date_filter_block_exit(fs, &input)) { return; }
        if let SectionMode::Props { filter_state: FilterState::DateFilter { active_field, show, start_buf, end_buf, .. }, .. } = &mut self.sec_mode {
            let has_bounds = !start_buf.trim().is_empty() || !end_buf.trim().is_empty();
            *active_field = date_filter_field_next(*active_field, *show, has_bounds);
        }
    }

    pub fn sec_filter_date_tab_back(&mut self) {
        self.sec_filter_date_end_edit();
        let input = self.date_globals.input;
        if self.sec_date_fs().is_some_and(|fs| date_filter_block_exit(fs, &input)) { return; }
        if let SectionMode::Props { filter_state: FilterState::DateFilter { active_field, show, start_buf, end_buf, .. }, .. } = &mut self.sec_mode {
            let has_bounds = !start_buf.trim().is_empty() || !end_buf.trim().is_empty();
            *active_field = date_filter_field_prev(*active_field, *show, has_bounds);
        }
    }

    // ── Date filter calendar (F3 on Start/End) ────────────────────────────────

    fn sec_date_fs(&mut self) -> Option<&mut FilterState> {
        match &mut self.sec_mode {
            SectionMode::Props { filter_state, .. } => Some(filter_state),
            _ => None,
        }
    }

    pub fn sec_filter_date_cal_open(&mut self) {
        let input = self.date_globals.input;
        if let Some(fs) = self.sec_date_fs() { date_filter_cal_open(fs, &input); }
    }
    pub fn sec_filter_date_cal_step(&mut self, step: CalStep) {
        if let Some(fs) = self.sec_date_fs() { date_filter_cal_step(fs, step); }
    }
    pub fn sec_filter_date_cal_confirm(&mut self) {
        if let Some(fs) = self.sec_date_fs() { date_filter_cal_confirm(fs); }
    }
    pub fn sec_filter_date_cal_cancel(&mut self) {
        if let Some(fs) = self.sec_date_fs() { date_filter_cal_cancel(fs); }
    }

    pub fn sec_filter_date_help_open(&mut self) {
        if let Some(fs) = self.sec_date_fs() { date_filter_help_open(fs); }
    }
    pub fn sec_filter_date_help_close(&mut self) {
        if let Some(fs) = self.sec_date_fs() { date_filter_help_close(fs); }
    }

    pub fn sec_filter_date_toggle(&mut self) {
        if let SectionMode::Props { filter_state: FilterState::DateFilter { show, range, active_field, .. }, .. } = &mut self.sec_mode {
            match *active_field {
                DateFilterField::Show  => *show = date_filter_show_next(*show),
                DateFilterField::Range => *range = if *range == DateFilterRange::Inside { DateFilterRange::Outside } else { DateFilterRange::Inside },
                _ => {}
            }
        }
    }

    pub fn sec_filter_date_confirm(&mut self) {
        let input = self.date_globals.input;
        if self.sec_date_fs().is_some_and(|fs| date_filter_block_exit(fs, &input)) { return; }
        let (sec_idx, cat_id, show, start_buf, end_buf, range, fmt_code, picker_cursor, picker_scroll, picker_entries) =
            match &self.sec_mode {
                SectionMode::Props { sec_idx, filter_state: FilterState::DateFilter {
                    cat_id, show, start_buf, end_buf, range, fmt_code,
                    picker_cursor, picker_scroll, picker_entries, ..
                }, .. } => (*sec_idx, *cat_id, *show, start_buf.clone(), end_buf.clone(),
                            *range, fmt_code.clone(), *picker_cursor, *picker_scroll, picker_entries.clone()),
                _ => return,
            };
        let start = parse_date_bound(&start_buf, &fmt_code, &input);
        let end   = parse_date_bound(&end_buf, &fmt_code, &input);
        let new_df = build_date_filter(cat_id, show, start, end, range);
        let new_op = date_filter_op(show);
        self.push_undo();
        if sec_idx < self.view.sections.len() {
            self.view.sections[sec_idx].date_filter = new_df;
            sync_filter_entry(&mut self.view.sections[sec_idx].filter, cat_id, new_op);
        }
        // Keep the picker's working set in step so the marker updates on return.
        let mut picker_entries = picker_entries;
        sync_filter_entry_map(&mut picker_entries, cat_id, new_op);
        let count = self.view.sections.get(sec_idx).map(|s| s.filter.len()).unwrap_or(0);
        if let SectionMode::Props { filter_cursor, filter_scroll, .. } = &mut self.sec_mode {
            clamp_list_cursor(filter_cursor, filter_scroll, count, FILTER_VIS);
        }
        if let SectionMode::Props { ref mut filter_state, .. } = self.sec_mode {
            *filter_state = FilterState::Open {
                cursor:  picker_cursor,
                scroll:  picker_scroll,
                entries: picker_entries,
            };
        }
    }

    pub fn sec_filter_date_cancel(&mut self) {
        let (picker_cursor, picker_scroll, picker_entries) = match &self.sec_mode {
            SectionMode::Props { filter_state: FilterState::DateFilter {
                picker_cursor, picker_scroll, picker_entries, ..
            }, .. } => (*picker_cursor, *picker_scroll, picker_entries.clone()),
            _ => return,
        };
        if let SectionMode::Props { ref mut filter_state, .. } = self.sec_mode {
            *filter_state = FilterState::Open {
                cursor:  picker_cursor,
                scroll:  picker_scroll,
                entries: picker_entries,
            };
        }
    }

    /// Agenda shows a view's or section's filters next to its name in brackets.
    /// Returns "" when nothing is filtered, so callers can append unconditionally.
    fn filter_notation(&self, filter: &[FilterEntry], date_filter: Option<&DateFilter>) -> String {
        if filter.is_empty() && date_filter.is_none() { return String::new(); }
        let cats = flatten_cats(&self.categories);
        let name_of = |id: usize| cats.iter().find(|c| c.id == id)
            .map(|c| c.name.clone()).unwrap_or_else(|| "?".to_string());
        let mut terms: Vec<String> = filter.iter().map(|e| {
            let df   = date_filter.filter(|d| d.cat_id == e.cat_id);
            let code = find_date_fmt_code(&self.view, e.cat_id);
            format_filter_term(&name_of(e.cat_id), e.op, df, &code)
        }).collect();
        // A date filter whose category never made it into `filter` — the picker was
        // canceled after the date dialog wrote through — still gets shown.
        if let Some(df) = date_filter {
            if !filter.iter().any(|e| e.cat_id == df.cat_id) {
                let code = find_date_fmt_code(&self.view, df.cat_id);
                terms.push(format_filter_term(&name_of(df.cat_id), FilterOp::Include, Some(df), &code));
            }
        }
        if terms.is_empty() { String::new() } else { format!(" [{}]", terms.join(",")) }
    }

    /// One row of the Filter list in the properties dialogs, in the same notation
    /// used next to the view name (no brackets — the list supplies the framing).
    pub fn filter_entry_label(&self, entry: &FilterEntry, date_filter: Option<&DateFilter>) -> String {
        let cats = flatten_cats(&self.categories);
        let name = cats.iter().find(|c| c.id == entry.cat_id)
            .map(|c| c.name.as_str()).unwrap_or("?");
        let df   = date_filter.filter(|d| d.cat_id == entry.cat_id);
        format_filter_term(name, entry.op, df, &find_date_fmt_code(&self.view, entry.cat_id))
    }

    /// Bracket notation for the current view's own filters.
    pub fn view_filter_notation(&self) -> String {
        self.filter_notation(&self.view.filter, self.view.date_filter.as_ref())
    }

    /// Bracket notation for one section's filters.
    pub fn section_filter_notation(&self, s_idx: usize) -> String {
        match self.view.sections.get(s_idx) {
            Some(s) => self.filter_notation(&s.filter, s.date_filter.as_ref()),
            None    => String::new(),
        }
    }

    /// Number of filter entries on the view being edited.
    fn vmgr_filter_count(&self) -> usize {
        let v_cursor = self.vmgr_state.cursor;
        let voi      = self.view_order_idx;
        if v_cursor == voi {
            self.view.filter.len()
        } else {
            let ii = if v_cursor < voi { v_cursor } else { v_cursor - 1 };
            self.inactive_views.get(ii).map(|v| v.filter.len()).unwrap_or(0)
        }
    }

    pub fn vmgr_filter_scroll_up(&mut self) {
        if let ViewMgrMode::Props { filter_cursor, filter_scroll, .. } = &mut self.vmgr_state.mode {
            if *filter_cursor > 0 {
                *filter_cursor -= 1;
                if *filter_cursor < *filter_scroll { *filter_scroll = *filter_cursor; }
            }
        }
    }

    pub fn vmgr_filter_scroll_down(&mut self) {
        let v_cursor = self.vmgr_state.cursor;
        let voi      = self.view_order_idx;
        let count = if v_cursor == voi {
            self.view.filter.len()
        } else {
            let ii = if v_cursor < voi { v_cursor } else { v_cursor - 1 };
            self.inactive_views.get(ii).map(|v| v.filter.len()).unwrap_or(0)
        };
        if let ViewMgrMode::Props { filter_cursor, filter_scroll, .. } = &mut self.vmgr_state.mode {
            if *filter_cursor + 1 < count {
                *filter_cursor += 1;
                if *filter_cursor >= *filter_scroll + 2 { *filter_scroll = *filter_cursor - 1; }
            }
        }
    }

    // ── Sections/Filter edge navigation ───────────────────────────────────────

    /// UP in Sections: move cursor up, or exit to ViewProtection if already at top.
    pub fn vmgr_sec_up_nav(&mut self) {
        let at_top = match &self.vmgr_state.mode {
            ViewMgrMode::Props { sec_cursor, .. } => *sec_cursor == 0,
            _ => return,
        };
        if at_top {
            if let ViewMgrMode::Props { active_field, name_editing, sec_return_field, .. } = &mut self.vmgr_state.mode {
                *sec_return_field = None;
                *active_field = ViewPropsField::ViewProtection;
                *name_editing = false;
            }
        } else {
            self.vmgr_props_sec_up();
        }
    }

    /// DOWN in Sections: move cursor down, or exit to Filter if already at last item.
    pub fn vmgr_sec_down_nav(&mut self) {
        let v_idx = self.vmgr_state.cursor;
        let voi   = self.view_order_idx;
        let sec_count = if v_idx == voi { self.view.sections.len() }
                        else { self.inactive_views.get(Self::vmgr_inact_idx(v_idx, voi)).map(|v| v.sections.len()).unwrap_or(0) };
        let at_bottom = match &self.vmgr_state.mode {
            ViewMgrMode::Props { sec_cursor, .. } => sec_count == 0 || *sec_cursor + 1 >= sec_count,
            _ => return,
        };
        if at_bottom {
            if let ViewMgrMode::Props { active_field, name_editing, sec_return_field, .. } = &mut self.vmgr_state.mode {
                *sec_return_field = None;
                *active_field = ViewPropsField::Filter;
                *name_editing = false;
            }
        } else {
            self.vmgr_props_sec_down();
        }
    }

    /// UP in Filter: move cursor up, or exit to Sections if already at top.
    pub fn vmgr_filter_up_nav(&mut self) {
        let at_top = match &self.vmgr_state.mode {
            ViewMgrMode::Props { filter_cursor, .. } => *filter_cursor == 0,
            _ => return,
        };
        if at_top {
            if let ViewMgrMode::Props { active_field, name_editing, filter_return_field, .. } = &mut self.vmgr_state.mode {
                *filter_return_field = None;
                *active_field = ViewPropsField::Sections;
                *name_editing = false;
            }
        } else {
            self.vmgr_filter_scroll_up();
        }
    }

    /// DOWN in Filter: move cursor down, or exit to ViewStatistics if already at last item.
    pub fn vmgr_filter_down_nav(&mut self) {
        let v_cursor = self.vmgr_state.cursor;
        let voi      = self.view_order_idx;
        let count = if v_cursor == voi {
            self.view.filter.len()
        } else {
            let ii = if v_cursor < voi { v_cursor } else { v_cursor - 1 };
            self.inactive_views.get(ii).map(|v| v.filter.len()).unwrap_or(0)
        };
        let at_bottom = match &self.vmgr_state.mode {
            ViewMgrMode::Props { filter_cursor, .. } => count == 0 || *filter_cursor + 1 >= count,
            _ => return,
        };
        if at_bottom {
            if let ViewMgrMode::Props { active_field, name_editing, filter_return_field, .. } = &mut self.vmgr_state.mode {
                *filter_return_field = None;
                *active_field = ViewPropsField::ViewStatistics;
                *name_editing = false;
            }
        } else {
            self.vmgr_filter_scroll_down();
        }
    }

    // ── Sort dialog ───────────────────────────────────────────────────────────

    pub fn sec_open_sort_dialog(&mut self) {
        if let SectionMode::Props { sec_idx, ref mut sort_state, active_field: SecPropsField::ItemSorting, .. }
            = self.sec_mode
        {
            if sec_idx < self.view.sections.len() {
                let sec = &self.view.sections[sec_idx];
                *sort_state = SortState::Dialog {
                    sort_new:         sec.sort_new,
                    primary_on:       sec.primary_on,
                    primary_order:    sec.primary_order,
                    primary_na:       sec.primary_na,
                    primary_cat_id:   sec.primary_cat_id,
                    primary_seq:      sec.primary_seq,
                    secondary_on:     sec.secondary_on,
                    secondary_order:  sec.secondary_order,
                    secondary_na:     sec.secondary_na,
                    secondary_cat_id: sec.secondary_cat_id,
                    secondary_seq:    sec.secondary_seq,
                    active_field:     SortField::SortNewItems,
                    picker:           None,
                };
            }
        }
    }

    pub fn sec_sort_tab(&mut self) {
        if let SectionMode::Props {
            sort_state: SortState::Dialog { active_field, primary_on, primary_cat_id, secondary_on, secondary_cat_id, .. }, ..
        } = &mut self.sec_mode {
            let fields = sort_visible_fields(*primary_on, *primary_cat_id, *secondary_on, *secondary_cat_id, &self.categories);
            let pos = fields.iter().position(|f| f == active_field).unwrap_or(0);
            *active_field = fields[(pos + 1) % fields.len()];
        }
    }

    pub fn sec_sort_tab_back(&mut self) {
        if let SectionMode::Props {
            sort_state: SortState::Dialog { active_field, primary_on, primary_cat_id, secondary_on, secondary_cat_id, .. }, ..
        } = &mut self.sec_mode {
            let fields = sort_visible_fields(*primary_on, *primary_cat_id, *secondary_on, *secondary_cat_id, &self.categories);
            let pos = fields.iter().position(|f| f == active_field).unwrap_or(0);
            *active_field = if pos == 0 { *fields.last().unwrap_or(&SortField::SortNewItems) } else { fields[pos - 1] };
        }
    }

    pub fn sec_sort_confirm(&mut self) {
        self.push_undo();
        if let SectionMode::Props {
            sec_idx,
            sort_state: SortState::Dialog {
                sort_new, primary_on, primary_order, primary_na, primary_cat_id, primary_seq,
                secondary_on, secondary_order, secondary_na, secondary_cat_id, secondary_seq, ..
            }, ..
        } = self.sec_mode {
            if sec_idx < self.view.sections.len() {
                let sec = &mut self.view.sections[sec_idx];
                sec.sort_new         = sort_new;
                sec.primary_on       = primary_on;
                sec.primary_order    = primary_order;
                sec.primary_na       = primary_na;
                sec.primary_cat_id   = primary_cat_id;
                sec.primary_seq      = primary_seq;
                sec.secondary_on     = secondary_on;
                sec.secondary_order  = secondary_order;
                sec.secondary_na     = secondary_na;
                sec.secondary_cat_id = secondary_cat_id;
                sec.secondary_seq    = secondary_seq;
            }
        }
        if let SectionMode::Props { ref mut sort_state, .. } = self.sec_mode {
            *sort_state = SortState::Closed;
        }
    }

    pub fn sec_sort_cancel(&mut self) {
        if let SectionMode::Props { ref mut sort_state, .. } = self.sec_mode {
            *sort_state = SortState::Closed;
        }
    }

    // ── Sort field picker ─────────────────────────────────────────────────────

    /// Space on a section sort-dialog field — the View Properties twin above.
    pub fn sec_sort_space(&mut self) {
        let is_cat = matches!(&self.sec_mode,
            SectionMode::Props { sort_state: SortState::Dialog { active_field:
                SortField::PrimaryCategory | SortField::SecondaryCategory, .. }, .. });
        if is_cat { self.sec_sort_open_picker(); return; }
        if let SectionMode::Props { sort_state: SortState::Dialog {
                sort_new, primary_on, primary_order, primary_na, primary_seq,
                secondary_on, secondary_order, secondary_na, secondary_seq,
                active_field, .. }, .. } = &mut self.sec_mode
        {
            match active_field {
                SortField::SortNewItems      => *sort_new        = next_option(&SortNewItems::ALL, *sort_new),
                SortField::PrimaryOn         => *primary_on      = next_option(&SortOn::ALL,       *primary_on),
                SortField::PrimaryOrder      => *primary_order   = next_option(&SortOrder::ALL,    *primary_order),
                SortField::PrimaryNa         => *primary_na      = next_option(&SortNa::ALL,       *primary_na),
                SortField::PrimarySequence   => *primary_seq     = next_option(&SortSeq::ALL,      *primary_seq),
                SortField::SecondaryOn       => *secondary_on    = next_option(&SortOn::ALL,       *secondary_on),
                SortField::SecondaryOrder    => *secondary_order = next_option(&SortOrder::ALL,    *secondary_order),
                SortField::SecondaryNa       => *secondary_na    = next_option(&SortNa::ALL,       *secondary_na),
                SortField::SecondarySequence => *secondary_seq   = next_option(&SortSeq::ALL,      *secondary_seq),
                SortField::PrimaryCategory | SortField::SecondaryCategory => {}
            }
        }
    }

    pub fn sec_sort_open_picker(&mut self) {
        // Precompute flat cats before borrowing sec_mode
        let flat_cats = flatten_cats(&self.categories);
        let (target, current_idx) = {
            let SectionMode::Props {
                sort_state: SortState::Dialog {
                    active_field, primary_on, primary_order, primary_na, primary_cat_id, primary_seq,
                    secondary_on, secondary_order, secondary_na, secondary_cat_id, secondary_seq, ..
                }, ..
            } = &self.sec_mode else { return; };
            match active_field {
                SortField::SortNewItems      => (*active_field, 0),
                SortField::PrimaryOn         => (*active_field, SortOn::ALL.iter().position(|&x| x == *primary_on).unwrap_or(0)),
                SortField::PrimaryOrder      => (*active_field, SortOrder::ALL.iter().position(|&x| x == *primary_order).unwrap_or(0)),
                SortField::PrimaryNa         => (*active_field, SortNa::ALL.iter().position(|&x| x == *primary_na).unwrap_or(0)),
                SortField::PrimaryCategory   => (*active_field, primary_cat_id.and_then(|id| flat_cats.iter().position(|e| e.id == id)).unwrap_or(0)),
                SortField::PrimarySequence   => (*active_field, SortSeq::ALL.iter().position(|&x| x == *primary_seq).unwrap_or(0)),
                SortField::SecondaryOn       => (*active_field, SortOn::ALL.iter().position(|&x| x == *secondary_on).unwrap_or(0)),
                SortField::SecondaryOrder    => (*active_field, SortOrder::ALL.iter().position(|&x| x == *secondary_order).unwrap_or(0)),
                SortField::SecondaryNa       => (*active_field, SortNa::ALL.iter().position(|&x| x == *secondary_na).unwrap_or(0)),
                SortField::SecondaryCategory => (*active_field, secondary_cat_id.and_then(|id| flat_cats.iter().position(|e| e.id == id)).unwrap_or(0)),
                SortField::SecondarySequence => (*active_field, SortSeq::ALL.iter().position(|&x| x == *secondary_seq).unwrap_or(0)),
            }
        };
        if let SectionMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.sec_mode {
            *picker = Some(SortPicker { cursor: current_idx, scroll: 0, target });
        }
    }

    fn sec_sort_picker_len(&self) -> usize {
        let flat_len = flatten_cats(&self.categories).len();
        if let SectionMode::Props { sort_state: SortState::Dialog { picker: Some(p), .. }, .. } = &self.sec_mode {
            match p.target {
                SortField::SortNewItems                                   => SortNewItems::ALL.len(),
                SortField::PrimaryOn | SortField::SecondaryOn             => SortOn::ALL.len(),
                SortField::PrimaryOrder | SortField::SecondaryOrder       => SortOrder::ALL.len(),
                SortField::PrimaryNa | SortField::SecondaryNa             => SortNa::ALL.len(),
                SortField::PrimaryCategory | SortField::SecondaryCategory => flat_len,
                SortField::PrimarySequence | SortField::SecondarySequence => SortSeq::ALL.len(),
            }
        } else { 0 }
    }

    pub fn sec_sort_picker_up(&mut self) {
        if let SectionMode::Props {
            sort_state: SortState::Dialog { ref mut picker, .. }, ..
        } = self.sec_mode {
            if let Some(p) = picker {
                if p.cursor > 0 {
                    p.cursor -= 1;
                    if p.cursor < p.scroll { p.scroll = p.cursor; }
                }
            }
        }
    }

    pub fn sec_sort_picker_down(&mut self) {
        let vis = self.list_view.rows();
        let max = self.sec_sort_picker_len();
        if let SectionMode::Props {
            sort_state: SortState::Dialog { ref mut picker, .. }, ..
        } = self.sec_mode {
            if let Some(p) = picker {
                if p.cursor + 1 < max {
                    p.cursor += 1;
                    if p.cursor >= p.scroll + vis { p.scroll = p.cursor + 1 - vis; }
                }
            }
        }
    }
    pub fn sec_sort_picker_pgup(&mut self) {
        let page = self.list_view.rows();
        if let SectionMode::Props {
            sort_state: SortState::Dialog { ref mut picker, .. }, ..
        } = self.sec_mode {
            if let Some(p) = picker {
                p.cursor = p.cursor.saturating_sub(page);
                p.scroll = p.scroll.saturating_sub(page);
            }
        }
    }
    pub fn sec_sort_picker_pgdn(&mut self) {
        let page = self.list_view.rows();
        let vis  = page;
        let max = self.sec_sort_picker_len();
        if let SectionMode::Props {
            sort_state: SortState::Dialog { ref mut picker, .. }, ..
        } = self.sec_mode {
            if let Some(p) = picker {
                if max > 0 {
                    p.cursor = (p.cursor + page).min(max - 1);
                    if p.cursor >= p.scroll + vis { p.scroll = p.cursor + 1 - vis; }
                }
            }
        }
    }
    pub fn sec_sort_picker_home(&mut self) {
        if let SectionMode::Props {
            sort_state: SortState::Dialog { ref mut picker, .. }, ..
        } = self.sec_mode {
            if let Some(p) = picker { p.cursor = 0; p.scroll = 0; }
        }
    }
    pub fn sec_sort_picker_end(&mut self) {
        let vis = self.list_view.rows();
        let max = self.sec_sort_picker_len();
        if let SectionMode::Props {
            sort_state: SortState::Dialog { ref mut picker, .. }, ..
        } = self.sec_mode {
            if let Some(p) = picker {
                if max > 0 {
                    p.cursor = max - 1;
                    p.scroll = p.cursor.saturating_sub(vis.saturating_sub(1));
                }
            }
        }
    }
    pub fn sec_sort_picker_screen_top(&mut self) {
        let vis = self.list_view.rows();
        if let SectionMode::Props {
            sort_state: SortState::Dialog { ref mut picker, .. }, ..
        } = self.sec_mode {
            if let Some(p) = picker {
                p.cursor = stored_scroll_start(p.scroll, p.cursor, vis);
            }
        }
    }
    pub fn sec_sort_picker_screen_mid(&mut self) {
        let vis = self.list_view.rows();
        let max = self.sec_sort_picker_len();
        if let SectionMode::Props {
            sort_state: SortState::Dialog { ref mut picker, .. }, ..
        } = self.sec_mode {
            if let Some(p) = picker {
                let start = stored_scroll_start(p.scroll, p.cursor, vis);
                p.cursor = (start + vis / 2).min(max.saturating_sub(1));
            }
        }
    }
    pub fn sec_sort_picker_screen_bot(&mut self) {
        let vis = self.list_view.rows();
        let max = self.sec_sort_picker_len();
        if let SectionMode::Props {
            sort_state: SortState::Dialog { ref mut picker, .. }, ..
        } = self.sec_mode {
            if let Some(p) = picker {
                let start = stored_scroll_start(p.scroll, p.cursor, vis);
                p.cursor = (start + vis.saturating_sub(1)).min(max.saturating_sub(1));
            }
        }
    }

    pub fn sec_sort_picker_confirm(&mut self) {
        let flat_cats = flatten_cats(&self.categories);
        let (cursor, target) = {
            let SectionMode::Props { sort_state: SortState::Dialog { picker, .. }, .. } = &self.sec_mode
            else { return; };
            match picker { Some(p) => (p.cursor, p.target), None => return }
        };

        if let SectionMode::Props {
            sort_state: SortState::Dialog {
                ref mut sort_new, ref mut primary_on, ref mut primary_order, ref mut primary_na,
                ref mut primary_cat_id, ref mut primary_seq,
                ref mut secondary_on, ref mut secondary_order, ref mut secondary_na,
                ref mut secondary_cat_id, ref mut secondary_seq,
                ref mut picker, ..
            }, ..
        } = self.sec_mode {
            match target {
                SortField::SortNewItems => {
                    if let Some(&v) = SortNewItems::ALL.get(cursor) { *sort_new = v; }
                }
                SortField::PrimaryOn => {
                    if let Some(&v) = SortOn::ALL.get(cursor) {
                        if v != SortOn::Category { *primary_cat_id = None; }
                        *primary_on = v;
                    }
                }
                SortField::PrimaryOrder => {
                    if let Some(&v) = SortOrder::ALL.get(cursor) { *primary_order = v; }
                }
                SortField::PrimaryNa => {
                    if let Some(&v) = SortNa::ALL.get(cursor) { *primary_na = v; }
                }
                SortField::PrimaryCategory => {
                    if let Some(e) = flat_cats.get(cursor) {
                        *primary_cat_id = Some(e.id);
                        if e.kind == CategoryKind::Date { *primary_seq = SortSeq::Date; }
                    }
                }
                SortField::PrimarySequence => {
                    if let Some(&v) = SortSeq::ALL.get(cursor) { *primary_seq = v; }
                }
                SortField::SecondaryOn => {
                    if let Some(&v) = SortOn::ALL.get(cursor) {
                        if v != SortOn::Category { *secondary_cat_id = None; }
                        *secondary_on = v;
                    }
                }
                SortField::SecondaryOrder => {
                    if let Some(&v) = SortOrder::ALL.get(cursor) { *secondary_order = v; }
                }
                SortField::SecondaryNa => {
                    if let Some(&v) = SortNa::ALL.get(cursor) { *secondary_na = v; }
                }
                SortField::SecondaryCategory => {
                    if let Some(e) = flat_cats.get(cursor) {
                        *secondary_cat_id = Some(e.id);
                        if e.kind == CategoryKind::Date { *secondary_seq = SortSeq::Date; }
                    }
                }
                SortField::SecondarySequence => {
                    if let Some(&v) = SortSeq::ALL.get(cursor) { *secondary_seq = v; }
                }
            }
            *picker = None;
        }
    }

    pub fn sec_sort_picker_cancel(&mut self) {
        if let SectionMode::Props {
            sort_state: SortState::Dialog { ref mut picker, .. }, ..
        } = self.sec_mode {
            *picker = None;
        }
    }

    // ── CatMgr navigation ────────────────────────────────────────────────────

    pub fn cat_cursor_up(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        if self.cat_state.cursor > 0 {
            self.cat_state.cursor -= 1;
        }
    }

    pub fn cat_cursor_down(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        let flat = flatten_cats(&self.categories);
        if self.cat_state.cursor + 1 < flat.len() {
            self.cat_state.cursor += 1;
        }
    }

    pub fn cat_cursor_pgup(&mut self) {
        let page = self.cat_state.body_height.get().max(1);
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        self.cat_state.cursor = self.cat_state.cursor.saturating_sub(page);
    }

    pub fn cat_cursor_pgdn(&mut self) {
        let page = self.cat_state.body_height.get().max(1);
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        let flat = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        self.cat_state.cursor = (self.cat_state.cursor + page).min(flat.len() - 1);
    }

    /// gg, Ctrl+Home -- the first category, wherever the window happens to be.
    pub fn cat_cursor_home(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        self.cat_state.cursor = 0;
    }
    /// G, Ctrl+End -- the last category. These two were window-relative until
    /// this commit, and also served H and L, so once the list scrolled far
    /// enough neither key could reach an end of it.
    pub fn cat_cursor_end(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        let len = flatten_cats(&self.categories).len();
        if len == 0 { return; }
        self.cat_state.cursor = len - 1;
    }

    /// The first and last categories on screen, for H/M/L. In Normal mode one
    /// category is one line, so the renderer's scroll offset is a row index.
    fn cat_window(&self) -> Option<(usize, usize)> {
        let len = flatten_cats(&self.categories).len();
        if len == 0 { return None; }
        let off    = self.cat_state.scroll_offset.get();
        let body_h = self.cat_state.body_height.get().max(1);
        Some((off.min(len - 1), (off + body_h - 1).min(len - 1)))
    }
    pub fn cat_cursor_screen_top(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        if let Some((top, _)) = self.cat_window() { self.cat_state.cursor = top; }
    }
    pub fn cat_cursor_screen_mid(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        if let Some((top, bot)) = self.cat_window() { self.cat_state.cursor = (top + bot) / 2; }
    }
    pub fn cat_cursor_screen_bot(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        if let Some((_, bot)) = self.cat_window() { self.cat_state.cursor = bot; }
    }

    // ── CatMgr buffer cursor ──────────────────────────────────────────────────

    // ── CatMgr mode transitions ───────────────────────────────────────────────

    pub fn cat_begin_edit(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        let flat = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        let idx = self.cat_state.cursor.min(flat.len() - 1);
        let name = flat[idx].name.clone();
        self.cat_state.mode = CatMode::Edit { buffer: name, cursor: 0 };
    }

    /// Begin creating a category at `insert` relative to the cursor: `Below`
    /// (o / Ins), `Above` (O), or a child (pickers, on a head row).
    ///
    /// A depth-0 (root) category can have no sibling, so there both `Below` and
    /// `Above` become `FirstChild`.
    pub fn cat_begin_create(&mut self, insert: CatInsert) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        let flat = flatten_cats(&self.categories);
        let at_root = !flat.is_empty()
            && flat[self.cat_state.cursor.min(flat.len() - 1)].depth == 0;
        let insert = if at_root {
            match insert {
                CatInsert::Above | CatInsert::Below => CatInsert::FirstChild,
                child => child,
            }
        } else {
            insert
        };
        self.cat_state.mode = CatMode::Create { buffer: String::new(), cursor: 0, insert };
    }

    pub fn cat_confirm(&mut self) {
        self.push_undo();
        match std::mem::replace(&mut self.cat_state.mode, CatMode::Normal) {
            CatMode::Edit { buffer, .. } => {
                let text = buffer.trim().to_string();
                if text.is_empty() { return; }
                let flat = flatten_cats(&self.categories);
                if flat.is_empty() { return; }
                let idx = self.cat_state.cursor.min(flat.len() - 1);
                rename_cat(&mut self.categories, &flat[idx].path.clone(), text);
            }
            CatMode::Create { buffer, insert, .. } => {
                let text = buffer.trim().to_string();
                if text.is_empty() { return; }
                let id  = self.alloc_id();
                let cat = Category { id, name: text, kind: CategoryKind::Standard, children: vec![], note: String::new(),
                    short_name: String::new(), also_match: String::new(), note_file: String::new(),
                    excl_children: false, match_cat_name: true, match_short_name: true };
                let flat = flatten_cats(&self.categories);
                if flat.is_empty() {
                    self.categories.push(cat);
                    self.cat_state.cursor = 0;
                } else {
                    let idx  = self.cat_state.cursor.min(flat.len() - 1);
                    let path = flat[idx].path.clone();
                    match insert {
                        CatInsert::FirstChild => insert_at(&mut self.categories, &path, 0, cat),
                        CatInsert::Below | CatInsert::Above => {
                            let my_idx = *path.last().unwrap();
                            let pos    = if insert == CatInsert::Below { my_idx + 1 } else { my_idx };
                            let parent = &path[..path.len() - 1];
                            insert_at(&mut self.categories, parent, pos, cat);
                        }
                    }
                    if let Some(pos) = self.active_cat_index_of(id) {
                        self.set_active_cat_cursor(pos);
                    }
                }
            }
            CatMode::Normal | CatMode::Move | CatMode::ConfirmDelete { .. } | CatMode::ProtectedWarning { .. } | CatMode::Props { .. } => {}
        }
        self.sync_dynamic_sections();
    }

    pub fn cat_cancel(&mut self) {
        self.cat_state.mode = CatMode::Normal;
    }

    // ── Category Properties modal ─────────────────────────────────────────────

    pub fn cat_open_props(&mut self) {
        let flat = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        let idx    = self.cat_state.cursor.min(flat.len() - 1);
        let cat_id = flat[idx].id;
        let kind   = flat[idx].kind;

        let (name, short_name, also_match, note_file, excl_children, match_cat_name, match_short_name) = {
            match find_cat_by_id(&self.categories, cat_id) {
                Some(cat) => (
                    cat.name.clone(),
                    cat.short_name.clone(),
                    cat.also_match.clone(),
                    cat.note_file.clone(),
                    cat.excl_children,
                    cat.match_cat_name,
                    cat.match_short_name,
                ),
                None => return,
            }
        };
        let parent_name = find_cat_parent_name(&self.categories, cat_id, None)
            .unwrap_or_else(|| "(top level)".to_string());
        let name_cur         = name.chars().count();
        let short_name_cur   = short_name.chars().count();
        let also_match_cur   = also_match.chars().count();
        self.cat_state.mode = CatMode::Props {
            editing: false,
            pre_edit: None,
            name_buf: name, name_cur,
            short_name_buf: short_name, short_name_cur,
            also_match_buf: also_match, also_match_cur,
            note_file_buf: note_file,
            excl_children, match_cat_name, match_short_name,
            active_field: CatPropsField::Name,
            parent_name, kind, cat_id,
        };
    }

    pub fn cat_props_confirm(&mut self) {
        self.push_undo();
        let old = std::mem::replace(&mut self.cat_state.mode, CatMode::Normal);
        let CatMode::Props {
            name_buf, short_name_buf, also_match_buf, note_file_buf,
            excl_children, match_cat_name, match_short_name, cat_id, ..
        } = old else { return };
        let name = name_buf.trim().to_string();
        if let Some(cat) = find_cat_by_id_mut(&mut self.categories, cat_id) {
            if !name.is_empty() { cat.name = name; }
            cat.short_name       = short_name_buf;
            cat.also_match       = also_match_buf;
            cat.note_file        = note_file_buf;
            cat.excl_children    = excl_children;
            cat.match_cat_name   = match_cat_name;
            cat.match_short_name = match_short_name;
        }
    }

    pub fn cat_props_cancel(&mut self) {
        self.cat_state.mode = CatMode::Normal;
    }

    /// Open the note editor for the category shown in the Props modal.
    /// Only acts when the active field is Note.
    /// F2 and F3 both open the note, and only on the Note field.  The other
    /// seven fields answer to neither: the four text fields are live as the
    /// cursor reaches them, so typing is the editor and F2 would be a second
    /// way in, and the three match settings take Space.
    ///
    /// That F3 lands on the same action as F2 is still the open question the
    /// bar's comment records -- CHOICES is a list to pick from in Agenda, and a
    /// note is not a list.  Until the binding changes, both predicates tell the
    /// truth about what is bound, which is what keeps the bar and the menu from
    /// claiming more than the key does.
    /// DEL: empty the typed setting under the cursor.  See
    /// `col_props_clear_field`.  The Note and Note file rows are left alone:
    /// one opens an external editor and the other takes no text at all.
    pub fn cat_props_clear_field(&mut self) {
        if let CatMode::Props { active_field, short_name_buf, short_name_cur,
                                also_match_buf, also_match_cur,
                                editing: false, .. } = &mut self.cat_state.mode
        {
            match active_field {
                // Both of these are written through empty and mean something
                // empty, unlike the name above, which `cat_props_confirm`
                // refuses to blank.
                CatPropsField::ShortName => { short_name_buf.clear(); *short_name_cur = 0; }
                CatPropsField::AlsoMatch => { also_match_buf.clear(); *also_match_cur = 0; }
                _ => {}
            }
        }
    }

    /// F2 (EDIT) or `i`: open the active typed setting for text.
    pub fn cat_props_begin_edit(&mut self) {
        let CatMode::Props { active_field, name_buf, short_name_buf, also_match_buf, .. } =
            &self.cat_state.mode else { return };
        let before = match active_field {
            CatPropsField::Name      => name_buf.clone(),
            CatPropsField::ShortName => short_name_buf.clone(),
            CatPropsField::AlsoMatch => also_match_buf.clone(),
            _ => return,
        };
        if let CatMode::Props { active_field, editing, pre_edit, name_cur,
                                short_name_cur, also_match_cur, .. } = &mut self.cat_state.mode {
            // Caret on the first character; see `col_props_begin_edit`.
            match active_field {
                CatPropsField::Name      => *name_cur       = 0,
                CatPropsField::ShortName => *short_name_cur = 0,
                CatPropsField::AlsoMatch => *also_match_cur = 0,
                _ => {}
            }
            *editing  = true;
            *pre_edit = Some(before);
        }
    }

    pub fn cat_props_editing(&self) -> bool {
        matches!(self.cat_state.mode, CatMode::Props { editing: true, .. })
    }

    /// ENTER with the text open: keep it, and leave the box open.
    pub fn cat_props_end_edit(&mut self) {
        if let CatMode::Props { editing, pre_edit, .. } = &mut self.cat_state.mode {
            *editing  = false;
            *pre_edit = None;
        }
    }

    /// Esc with the text open: put the setting back, and leave the box open.
    pub fn cat_props_cancel_edit(&mut self) {
        let Some(before) = (match &self.cat_state.mode {
            CatMode::Props { pre_edit, .. } => pre_edit.clone(),
            _ => None,
        }) else { return };
        if let CatMode::Props { active_field, name_buf, name_cur, short_name_buf, short_name_cur,
                                also_match_buf, also_match_cur, editing, pre_edit, .. } =
            &mut self.cat_state.mode
        {
            let n = before.chars().count();
            match active_field {
                CatPropsField::Name      => { *name_cur = n;       *name_buf = before; }
                CatPropsField::ShortName => { *short_name_cur = n; *short_name_buf = before; }
                CatPropsField::AlsoMatch => { *also_match_cur = n; *also_match_buf = before; }
                _ => {}
            }
            *editing  = false;
            *pre_edit = None;
        }
    }

    /// True on the three settings that hold typed text, whether or not the
    /// text is open.  F2 means "open what the cursor is on", which is the
    /// note's external editor on the Note row and a text buffer on these.
    pub fn cat_props_typed_field(&self) -> bool {
        matches!(&self.cat_state.mode,
                 CatMode::Props { active_field: CatPropsField::Name
                                              | CatPropsField::ShortName
                                              | CatPropsField::AlsoMatch, .. })
    }

    pub fn cat_props_can_edit(&self) -> bool {
        // The bar names Edit on the note row and on a closed typed setting;
        // once the text is open there is nothing left for the bar to offer.
        if self.cat_props_typed_field() {
            return !self.cat_props_editing();
        }
        matches!(&self.cat_state.mode,
                 CatMode::Props { active_field: CatPropsField::Note, .. })
    }

    /// True on the Note row, the one setting in this box with a secondary box.
    pub fn cat_props_note_field(&self) -> bool {
        matches!(&self.cat_state.mode,
                 CatMode::Props { active_field: CatPropsField::Note, .. })
    }

    /// Nothing in this box offers a list, so F3 names nothing here.
    ///
    /// The three match settings are Yes/No, cycled with Space; the typed ones
    /// take F2; and the Note is an ellipsis, which Space opens.  F3 used to
    /// open the same external editor F2 does -- a key named Choices with
    /// nothing to choose.
    pub fn cat_props_can_choose(&self) -> bool {
        false
    }

    pub fn cat_props_open_editor(&mut self) {
        if self.cat_props_can_edit() {
            self.open_note();
        }
    }

    /// The three match settings belong to Standard categories alone.  Agenda
    /// marks each of them "(Only if Type set to Standard)" in the Category
    /// Properties box and draws none of them otherwise: matching item text
    /// against a name means nothing for a category whose values are dates or
    /// numbers, and a Date category's children are its own date values.
    ///
    /// One place says so, and the renderer, the tab order, the toggle and the
    /// F8 predicate all ask here.
    pub fn cat_props_standard_only(&self) -> bool {
        matches!(self.cat_state.mode,
                 CatMode::Props { kind: CategoryKind::Standard, .. })
    }

    /// Space on a Yes/No setting, which is what Agenda's dialog-box page gives
    /// it: "SPACEBAR -- Cycle through the choices one at a time".  MODKEYS has
    /// said as much about beeswax's Space since it was written, and these three
    /// settings were the dialog that did not do it: the state carried them, the
    /// renderer drew them and `cat_props_confirm` wrote them back, with no key
    /// anywhere between that could move one.
    pub fn cat_props_toggle(&mut self) {
        if !self.cat_props_standard_only() { return; }
        if let CatMode::Props { active_field, excl_children, match_cat_name,
                                match_short_name, .. } = &mut self.cat_state.mode {
            match active_field {
                CatPropsField::ExclChildren   => *excl_children    = !*excl_children,
                CatPropsField::MatchCatName   => *match_cat_name   = !*match_cat_name,
                CatPropsField::MatchShortName => *match_short_name = !*match_short_name,
                _ => return,
            }
            self.dirty = true;
        }
    }

    pub fn cat_props_field_next(&mut self) {
        if let CatMode::Props { editing, pre_edit, .. } = &mut self.cat_state.mode {
            *editing = false; *pre_edit = None;
        }
        let standard = self.cat_props_standard_only();
        if let CatMode::Props { active_field, .. } = &mut self.cat_state.mode {
            *active_field = match *active_field {
                CatPropsField::Name           => CatPropsField::ShortName,
                CatPropsField::ShortName      => CatPropsField::AlsoMatch,
                CatPropsField::AlsoMatch      => CatPropsField::Note,
                CatPropsField::Note           => CatPropsField::NoteFile,
                // Past the note file the tab order either walks the three match
                // settings or wraps straight round, there being nothing else.
                CatPropsField::NoteFile       =>
                    if standard { CatPropsField::ExclChildren } else { CatPropsField::Name },
                CatPropsField::ExclChildren   => CatPropsField::MatchCatName,
                CatPropsField::MatchCatName   => CatPropsField::MatchShortName,
                CatPropsField::MatchShortName => CatPropsField::Name,
            };
        }
    }

    pub fn cat_props_field_prev(&mut self) {
        if let CatMode::Props { editing, pre_edit, .. } = &mut self.cat_state.mode {
            *editing = false; *pre_edit = None;
        }
        let standard = self.cat_props_standard_only();
        if let CatMode::Props { active_field, .. } = &mut self.cat_state.mode {
            *active_field = match *active_field {
                CatPropsField::Name           =>
                    if standard { CatPropsField::MatchShortName } else { CatPropsField::NoteFile },
                CatPropsField::ShortName      => CatPropsField::Name,
                CatPropsField::AlsoMatch      => CatPropsField::ShortName,
                CatPropsField::Note           => CatPropsField::AlsoMatch,
                CatPropsField::NoteFile       => CatPropsField::Note,
                CatPropsField::ExclChildren   => CatPropsField::NoteFile,
                CatPropsField::MatchCatName   => CatPropsField::ExclChildren,
                CatPropsField::MatchShortName => CatPropsField::MatchCatName,
            };
        }
    }

    pub fn cat_props_cursor_left(&mut self) {
        let CatMode::Props {
            active_field, name_cur, short_name_cur, also_match_cur,
            excl_children, match_cat_name, match_short_name, editing, ..
        } = &mut self.cat_state.mode else { return };
        let editing = *editing;
        match active_field {
            // A caret has nothing to move until the setting is open for text.
            CatPropsField::Name | CatPropsField::ShortName | CatPropsField::AlsoMatch
                if !editing => {}
            CatPropsField::Name      => { if *name_cur > 0       { *name_cur -= 1; } }
            CatPropsField::ShortName => { if *short_name_cur > 0 { *short_name_cur -= 1; } }
            CatPropsField::AlsoMatch => { if *also_match_cur > 0 { *also_match_cur -= 1; } }
            // Both note rows are inert: Note always was, Note file is until the
            // typed settings get their editor back.  See `cat_props_field`.
            CatPropsField::Note      => {}
            CatPropsField::NoteFile  => {}
            CatPropsField::ExclChildren   => *excl_children    = !*excl_children,
            CatPropsField::MatchCatName   => *match_cat_name   = !*match_cat_name,
            CatPropsField::MatchShortName => *match_short_name = !*match_short_name,
        }
    }

    pub fn cat_props_cursor_right(&mut self) {
        let CatMode::Props {
            active_field,
            name_buf, name_cur, short_name_buf, short_name_cur,
            also_match_buf, also_match_cur,
            excl_children, match_cat_name, match_short_name, editing, ..
        } = &mut self.cat_state.mode else { return };
        let editing = *editing;
        match active_field {
            // Nothing to move until the text is open; see `cat_props_cursor_left`.
            CatPropsField::Name | CatPropsField::ShortName | CatPropsField::AlsoMatch
                if !editing => {}
            CatPropsField::Name      => { let l = name_buf.chars().count();       if *name_cur < l       { *name_cur += 1; } }
            CatPropsField::ShortName => { let l = short_name_buf.chars().count(); if *short_name_cur < l { *short_name_cur += 1; } }
            CatPropsField::AlsoMatch => { let l = also_match_buf.chars().count(); if *also_match_cur < l { *also_match_cur += 1; } }
            CatPropsField::Note      => {}
            CatPropsField::NoteFile  => {}
            CatPropsField::ExclChildren   => *excl_children    = !*excl_children,
            CatPropsField::MatchCatName   => *match_cat_name   = !*match_cat_name,
            CatPropsField::MatchShortName => *match_short_name = !*match_short_name,
        }
    }

    pub fn cat_delete(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        let flat = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        let idx  = self.cat_state.cursor.min(flat.len() - 1);
        if cat_is_protected(&flat[idx]) { return; }
        self.push_undo();
        let path = flat[idx].path.clone();
        take_cat(&mut self.categories, &path);
        let new_flat = flatten_cats(&self.categories);
        self.cat_state.cursor =
            self.cat_state.cursor.min(new_flat.len().saturating_sub(1));
        self.sync_dynamic_sections();
    }

    /// Open the delete confirmation dialog for the category at the cursor.
    /// Checks whether any items are assigned to the category or its descendants.
    pub fn cat_open_confirm_delete(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        let flat = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        let idx = self.cat_state.cursor.min(flat.len() - 1);
        // Depth-0 (root category): show a named warning.
        if flat[idx].depth == 0 {
            let message = format!(
                "You can't discard the {} root category.",
                flat[idx].name,
            );
            self.cat_state.mode = CatMode::ProtectedWarning { message };
            return;
        }
        let cat_id = flat[idx].id;
        // System date categories (Entry, When, Done): show a named warning.
        if SYSTEM_DATE_CAT_IDS.contains(&cat_id) {
            let name = |id: usize| flat.iter()
                .find(|e| e.id == id)
                .map(|e| e.name.as_str())
                .unwrap_or("");
            let message = format!(
                "You can't discard the {}, {}, or {} date categories.",
                name(5), name(3), name(4),   // Done, Entry, When
            );
            self.cat_state.mode = CatMode::ProtectedWarning { message };
            return;
        }
        let mut parent_map = HashMap::new();
        build_cat_maps(&self.categories, None, &mut parent_map, &mut HashMap::new());
        let has_assignments = self.items.iter().any(|item| {
            item.values.keys().any(|&k| is_under_map(k, cat_id, &parent_map))
        });
        let cur_path = &flat[idx].path;
        let has_children = flat.iter().any(|e| {
            e.path.len() > cur_path.len() && e.path.starts_with(cur_path.as_slice())
        });
        self.cat_state.mode = CatMode::ConfirmDelete { yes: true, has_assignments, has_children };
    }

    pub fn cat_confirm_delete_toggle(&mut self) {
        if let CatMode::ConfirmDelete { yes, .. } = &mut self.cat_state.mode {
            *yes = !*yes;
        }
    }

    pub fn cat_confirm_delete_confirm(&mut self) {
        if let CatMode::ConfirmDelete { yes, .. } = self.cat_state.mode {
            self.cat_state.mode = CatMode::Normal;
            if yes {
                let flat = flatten_cats(&self.categories);
                if flat.is_empty() { return; }
                let idx  = self.cat_state.cursor.min(flat.len() - 1);
                let path = flat[idx].path.clone();
                take_cat(&mut self.categories, &path);
                let new_flat = flatten_cats(&self.categories);
                self.cat_state.cursor =
                    self.cat_state.cursor.min(new_flat.len().saturating_sub(1));
                self.sync_dynamic_sections();
            }
        }
    }

    pub fn cat_confirm_delete_cancel(&mut self) {
        if matches!(self.cat_state.mode, CatMode::ConfirmDelete { .. }) {
            self.cat_state.mode = CatMode::Normal;
        }
    }

    pub fn cat_close_protected_warning(&mut self) {
        if matches!(self.cat_state.mode, CatMode::ProtectedWarning { .. }) {
            self.cat_state.mode = CatMode::Normal;
        }
    }

    // ── CatMgr tree restructuring ─────────────────────────────────────────────

    /// Promote: move current category up one level (become sibling of its parent).
    pub fn cat_promote(&mut self) {
        // Move mode does all of moving, levels included, so it is allowed here.
        if !matches!(self.cat_state.mode, CatMode::Normal | CatMode::Move) { return; }
        let flat = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        let idx  = self.cat_state.cursor.min(flat.len() - 1);
        let path = flat[idx].path.clone();
        if path.len() <= 2 { return; }  // already top-level, or would become a second top-level
        // After the two refusals above, not before: a promote at the top of the
        // tree used to push a step that undid nothing, so a u following one did
        // nothing either and the real edit under it took a second press.
        //
        // And not at all inside Reposition, where this is one step of a single
        // edit that `cat_move_confirm` records once at the end.
        if self.cat_move_start.is_none() { self.push_undo(); }

        let cat_id     = flat[idx].id;
        let parent_idx = path[path.len() - 2];
        let gp_path    = &path[..path.len() - 2];

        let cat = take_cat(&mut self.categories, &path);
        // Insert after parent in grandparent's children
        insert_at(&mut self.categories, gp_path, parent_idx + 1, cat);

        let new_flat = flatten_cats(&self.categories);
        if let Some(pos) = new_flat.iter().position(|e| e.id == cat_id) {
            self.cat_state.cursor = pos;
        }
        self.sync_dynamic_sections();
    }

    /// Demote: make current category the last child of its previous sibling.
    pub fn cat_demote(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal | CatMode::Move) { return; }
        let flat = flatten_cats(&self.categories);
        if flat.is_empty() { return; }
        let idx  = self.cat_state.cursor.min(flat.len() - 1);
        let path = flat[idx].path.clone();
        let my_idx = *path.last().unwrap();
        if my_idx == 0 { return; }  // no previous sibling
        // After the refusals, and not inside Reposition -- see cat_promote.
        if self.cat_move_start.is_none() { self.push_undo(); }

        let cat_id    = flat[idx].id;
        let prev_idx  = my_idx - 1;
        let parent    = &path[..path.len() - 1];

        let cat = take_cat(&mut self.categories, &path);

        // Previous sibling is still at prev_idx (we only removed current, which came after)
        let mut prev_sib_path = parent.to_vec();
        prev_sib_path.push(prev_idx);
        let n = children_count(&self.categories, &prev_sib_path);
        insert_at(&mut self.categories, &prev_sib_path, n, cat);

        let new_flat = flatten_cats(&self.categories);
        if let Some(pos) = new_flat.iter().position(|e| e.id == cat_id) {
            self.cat_state.cursor = pos;
        }
        self.sync_dynamic_sections();
    }

    // ── Category Reposition (Category > Reposition) ──────────────────────────

    /// Category Reposition (Category > Reposition): hjkl and the arrows walk the
    /// category through the tree, bare, until Enter or Esc.
    pub fn cat_begin_move(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Normal) { return; }
        // Taken before the first step, because it is both what Esc puts back and
        // what tells a real move from a walk that wandered off and came home.
        self.sync_cursor_to_view();
        self.cat_move_start = Some(CatMoveStart {
            snap:   self.snapshot(),
            cursor: self.cat_state.cursor,
            dirty:  self.dirty,
        });
        self.cat_state.mode = CatMode::Move;
    }

    /// Enter: keep the category where the walk left it, and record the walk as
    /// the one edit it was -- or as no edit at all, if the shape it ends in is
    /// the shape it began in.
    pub fn cat_move_confirm(&mut self) {
        self.cat_state.mode = CatMode::Normal;
        // Moving a category changes tree order, which Category order sections follow.
        self.resort_sections();
        let Some(start) = self.cat_move_start.take() else { return };
        if cat_shape(&start.snap.categories) == cat_shape(&self.categories) { return; }
        // The pre-walk state, pushed after the fact rather than before: only the
        // end of the walk can say whether there was an edit to record. The stack
        // holds pre-states either way, so undo finds what it expects.
        self.push_undo_snapshot(start.snap);
    }

    /// Esc: put the category back where the walk started, as Esc does in the
    /// item's Reposition. Restores the snapshot whole and leaves the undo stack
    /// alone -- nothing happened, so there is nothing to undo.
    pub fn cat_move_cancel(&mut self) {
        if !matches!(self.cat_state.mode, CatMode::Move) { return; }
        self.cat_state.mode = CatMode::Normal;
        let Some(start) = self.cat_move_start.take() else { return };
        self.apply_snapshot(start.snap);
        // apply_snapshot clamps the Category Manager's cursor but cannot know
        // which row the walk began on, and marks the file dirty the way undo's
        // restore does. Both go back as they were found.
        self.cat_state.cursor = start.cursor;
        self.dirty = start.dirty;
    }

    pub fn cat_move_up(&mut self) {
        let flat = flatten_cats(&self.categories);
        let Some(entry) = flat.get(self.cat_state.cursor) else { return };
        let id = entry.id;
        let path = entry.path.clone();
        // Snapshot first, because only the swap itself can say whether there
        // was anywhere to go -- and through push_undo_snapshot, so that the
        // save point is invalidated the way every other edit invalidates it.
        // None of it inside Reposition, which records the walk once at the end.
        let snap = self.cat_move_start.is_none().then(|| {
            self.sync_cursor_to_view();
            self.snapshot()
        });
        if swap_cat_in_tree(&mut self.categories, &path, true) {
            if let Some(snap) = snap { self.push_undo_snapshot(snap); }
            let new_flat = flatten_cats(&self.categories);
            if let Some(pos) = new_flat.iter().position(|f| f.id == id) {
                self.cat_state.cursor = pos;
            }
            // Reordering siblings changes tree order, which a view sorted by
            // CategoryOrder follows.  cat_promote and cat_demote have always
            // done this; these two did it only when Move mode was left, so a
            // Ctrl+k outside the mode left the section order stale.
            self.sync_dynamic_sections();
        }
    }

    pub fn cat_move_down(&mut self) {
        let flat = flatten_cats(&self.categories);
        let Some(entry) = flat.get(self.cat_state.cursor) else { return };
        let id = entry.id;
        let path = entry.path.clone();
        let snap = self.cat_move_start.is_none().then(|| {   // see cat_move_up
            self.sync_cursor_to_view();
            self.snapshot()
        });
        if swap_cat_in_tree(&mut self.categories, &path, false) {
            if let Some(snap) = snap { self.push_undo_snapshot(snap); }
            let new_flat = flatten_cats(&self.categories);
            if let Some(pos) = new_flat.iter().position(|f| f.id == id) {
                self.cat_state.cursor = pos;
            }
            self.sync_dynamic_sections();   // see cat_move_up
        }
    }

    /// DEL on an item's column cell: drop that assignment.
    ///
    /// A date column holds one value under the column's own category. A standard
    /// column can show several sub-category assignments stacked in sub-rows, so
    /// only the one under `sub_row` goes.
    pub fn col_clear_item_value(&mut self) {
        if self.col_cursor == 0 { return; }
        let Some(col) = self.cur_col() else { return };
        let (col_cat_id, is_date) = (col.cat_id, col.date_fmt.is_some());
        let CursorPos::Item { section, item } = self.cursor else { return };
        let Some(gi) = self.global_item_idx(section, item) else { return };
        let cat_id = if is_date {
            col_cat_id
        } else {
            let ids = item_col_assigned_cat_ids(&self.items[gi].values, col_cat_id, &self.categories);
            match ids.get(self.sub_row) { Some(&id) => id, None => return }
        };
        if !self.items[gi].values.contains_key(&cat_id) { return; }
        self.push_undo();
        self.items[gi].values.remove(&cat_id);
        self.items[gi].cond_cats.remove(&cat_id);
        // The stack of sub-rows just got shorter; keep the cursor inside it.
        let left = item_col_assigned_cat_ids(&self.items[gi].values, col_cat_id, &self.categories).len();
        self.sub_row = self.sub_row.min(left.saturating_sub(1));
        self.dirty = true;
        self.sort_after_item_change();
    }

    // ── Calendar picker ───────────────────────────────────────────────────────

    pub fn col_open_calendar(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        if self.col_cursor == 0 { return; }
        let col_idx = self.col_cursor - 1;
        let Some(col) = self.col_at(col_idx) else { return };
        if col.date_fmt.is_none() { return; }
        let cat_id = col.cat_id;
        if !matches!(self.cursor, CursorPos::Item { .. }) { return; }
        let val = match &self.cursor {
            CursorPos::Item { section, item } => {
                let gi = self.global_item_idx(*section, *item).unwrap_or(usize::MAX);
                self.items.get(gi)
                    .and_then(|it| it.values.get(&cat_id)).cloned().unwrap_or_default()
            }
            _ => String::new(),
        };
        let (year, month, day, hour, min, sec) =
            parse_datetime(&val).unwrap_or_else(|| {
                let (y, mo, d) = today();
                (y, mo, d, 0, 0, 0)
            });
        self.col_mode = ColMode::Calendar { year, month, day, hour, min, sec };
    }

    // ── Sub-category picker (F3 on standard columns) ──────────────────────────

    /// Returns (cat_id, name, relative_depth) for the column head and all its
    /// descendants, in depth-first tree order.
    /// relative_depth 0 = the column head itself; 1 = direct children; etc.
    pub fn col_sub_cat_list(&self, col_idx: usize) -> Vec<(usize, String, usize)> {
        let Some(col) = self.col_at(col_idx) else { return vec![] };
        let head_id = col.cat_id;
        let flat = flatten_cats(&self.categories);
        let head = flat.iter().find(|e| e.id == head_id);
        let (head_path, head_depth) = match head {
            Some(h) => (h.path.clone(), h.depth),
            None    => return vec![],
        };
        // Include the head itself (depth 0) then all descendants.
        flat.iter()
            .filter(|e| e.id == head_id || e.path.starts_with(&head_path))
            .map(|e| (e.id, e.name.clone(), e.depth.saturating_sub(head_depth)))
            .collect()
    }

    pub fn col_open_sub_pick(&mut self) {
        if !matches!(self.mode, Mode::Normal) { return; }
        if self.col_cursor == 0 { return; }
        let col_idx = self.col_cursor - 1;
        let is_date = self.col_at(col_idx)
            .map(|c| c.date_fmt.is_some())
            .unwrap_or(true);
        if is_date { return; }
        if !matches!(self.cursor, CursorPos::Item { .. }) { return; }
        let subs = self.col_sub_cat_list(col_idx);
        if subs.is_empty() { return; }
        // Start on the first already-assigned entry, or index 0.
        let gi = match self.cursor {
            CursorPos::Item { section, item } => self.global_item_idx(section, item),
            _ => None,
        };
        let start = gi.and_then(|gi| {
            let vals = &self.items[gi].values;
            subs.iter().position(|(id, _, _)| vals.contains_key(id))
        }).unwrap_or(0);
        self.col_mode = ColMode::SubPick { col_idx, picker_cursor: start, picker_scroll: start.saturating_sub(15) };
    }

    pub fn col_sub_pick_up(&mut self) {
        if let ColMode::SubPick { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if *picker_cursor > 0 {
                *picker_cursor -= 1;
                if *picker_cursor < *picker_scroll { *picker_scroll = *picker_cursor; }
            }
        }
    }

    pub fn col_sub_pick_down(&mut self) {
        let vis = self.list_view.rows();
        let len = match &self.col_mode {
            ColMode::SubPick { col_idx, .. } => self.col_sub_cat_list(*col_idx).len(),
            _ => return,
        };
        if let ColMode::SubPick { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if *picker_cursor + 1 < len {
                *picker_cursor += 1;
                if *picker_cursor >= *picker_scroll + vis { *picker_scroll = *picker_cursor + 1 - vis; }
            }
        }
    }
    pub fn col_sub_pick_pgup(&mut self) {
        let page = self.list_view.rows();
        if let ColMode::SubPick { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            *picker_cursor = picker_cursor.saturating_sub(page);
            *picker_scroll = picker_scroll.saturating_sub(page);
        }
    }
    pub fn col_sub_pick_pgdn(&mut self) {
        let page = self.list_view.rows();
        let vis  = page;
        let len = match &self.col_mode {
            ColMode::SubPick { col_idx, .. } => self.col_sub_cat_list(*col_idx).len(),
            _ => return,
        };
        if let ColMode::SubPick { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if len > 0 {
                *picker_cursor = (*picker_cursor + page).min(len - 1);
                if *picker_cursor >= *picker_scroll + vis { *picker_scroll = *picker_cursor + 1 - vis; }
            }
        }
    }
    pub fn col_sub_pick_home(&mut self) {
        if let ColMode::SubPick { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            *picker_cursor = 0;
            *picker_scroll = 0;
        }
    }
    pub fn col_sub_pick_end(&mut self) {
        let vis = self.list_view.rows();
        let len = match &self.col_mode {
            ColMode::SubPick { col_idx, .. } => self.col_sub_cat_list(*col_idx).len(),
            _ => return,
        };
        if let ColMode::SubPick { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            if len > 0 {
                *picker_cursor = len - 1;
                *picker_scroll = picker_cursor.saturating_sub(vis.saturating_sub(1));
            }
        }
    }
    pub fn col_sub_pick_screen_top(&mut self) {
        let vis = self.list_view.rows();
        if let ColMode::SubPick { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            *picker_cursor = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
        }
    }
    pub fn col_sub_pick_screen_mid(&mut self) {
        let vis = self.list_view.rows();
        let len = match &self.col_mode {
            ColMode::SubPick { col_idx, .. } => self.col_sub_cat_list(*col_idx).len(),
            _ => return,
        };
        if let ColMode::SubPick { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            let start = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
            *picker_cursor = (start + vis / 2).min(len.saturating_sub(1));
        }
    }
    pub fn col_sub_pick_screen_bot(&mut self) {
        let vis = self.list_view.rows();
        let len = match &self.col_mode {
            ColMode::SubPick { col_idx, .. } => self.col_sub_cat_list(*col_idx).len(),
            _ => return,
        };
        if let ColMode::SubPick { picker_cursor, picker_scroll, .. } = &mut self.col_mode {
            let start = stored_scroll_start(*picker_scroll, *picker_cursor, vis);
            *picker_cursor = (start + vis.saturating_sub(1)).min(len.saturating_sub(1));
        }
    }

    /// Sync `cat_state.cursor` to the flat-cats index of the category at `picker_cursor`.
    fn col_sub_pick_sync_cursor(&mut self) -> bool {
        let (col_idx, picker_cursor) = match &self.col_mode {
            ColMode::SubPick { col_idx, picker_cursor, .. } => (*col_idx, *picker_cursor),
            _ => return false,
        };
        let subs = self.col_sub_cat_list(col_idx);
        let Some(&(cat_id, _, _)) = subs.get(picker_cursor) else { return false; };
        let flat = flatten_cats(&self.categories);
        let Some(flat_idx) = flat.iter().position(|e| e.id == cat_id) else { return false; };
        self.cat_state.cursor = flat_idx;
        true
    }
    pub fn col_sub_pick_begin_edit(&mut self) {
        if self.col_sub_pick_sync_cursor() { self.cat_begin_edit(); }
    }
    pub fn col_sub_pick_open_props(&mut self) {
        if self.col_sub_pick_sync_cursor() { self.cat_open_props(); }
    }
    pub fn col_sub_pick_open_confirm_delete(&mut self) {
        if self.col_sub_pick_sync_cursor() { self.cat_open_confirm_delete(); }
    }
    /// Ins / o / O — a new category in the picker, `insert` relative to the row
    /// the cursor is on.
    ///
    /// The head row is special, because a sibling of the column head is outside
    /// the subtree and so could never appear in this column.  `Below` there
    /// means the head's first child — Ins and o have somewhere sensible to go,
    /// and the category lands on the row the input row was drawn on.  (It was
    /// `LastChild` until this commit, which typed the name under the head and
    /// then put the result at the far end of the list.)  `Above` there has
    /// nowhere to go at all, so O on the head row does nothing rather than
    /// quietly doing what o does.
    pub fn col_sub_pick_begin_create(&mut self, insert: CatInsert) {
        let picker_cursor = match &self.col_mode {
            ColMode::SubPick { picker_cursor, .. } => *picker_cursor,
            _ => return,
        };
        let insert = if picker_cursor == 0 {
            if insert == CatInsert::Above { return; }
            CatInsert::FirstChild
        } else {
            insert
        };
        if self.col_sub_pick_sync_cursor() { self.cat_begin_create(insert); }
    }

    /// Toggle assignment of the highlighted entry.
    ///
    /// Rules:
    /// - Selecting the head: clears all descendant assignments, toggles the head.
    /// - Selecting a descendant: clears the head assignment, toggles the descendant.
    pub fn col_sub_pick_toggle(&mut self) {
        let (col_idx, picker_cursor) = match &self.col_mode {
            ColMode::SubPick { col_idx, picker_cursor, .. } => (*col_idx, *picker_cursor),
            _ => return,
        };
        let subs = self.col_sub_cat_list(col_idx);
        let Some(&(cat_id, _, _)) = subs.get(picker_cursor) else { return };
        let head_id = self.col_at(col_idx).map(|c| c.cat_id).unwrap_or(0);

        let gi = match self.cursor {
            CursorPos::Item { section, item } => self.global_item_idx(section, item),
            _ => return,
        };
        let Some(gi) = gi else { return };
        // After the guards, as in `item_mark_done`: the cursor reaches this
        // picker from a section head as readily as from an item, and returns
        // at the match above when it does.
        self.push_undo();
        let item = &mut self.items[gi];

        if cat_id == head_id {
            // Toggling the head: clear all descendant assignments, then toggle head.
            for &(desc_id, _, _) in subs.iter().filter(|(id, _, _)| *id != head_id) {
                item.values.remove(&desc_id);
            }
            if item.values.contains_key(&head_id) {
                item.values.remove(&head_id);
            } else {
                item.values.insert(head_id, String::new());
            }
        } else {
            // Toggling a descendant: clear head assignment, toggle this descendant.
            item.values.remove(&head_id);
            if item.values.contains_key(&cat_id) {
                item.values.remove(&cat_id);
            } else {
                item.values.insert(cat_id, String::new());
            }
        }
        self.sort_after_item_change();
    }

    pub fn col_sub_pick_close(&mut self) {
        self.col_mode   = ColMode::Normal;
        self.cat_search = None;   // don't leak the search into the next picker
    }

    pub fn col_calendar_step(&mut self, step: CalStep) {
        if let ColMode::Calendar { year, month, day, .. } = &mut self.col_mode {
            cal_step(year, month, day, step);
        }
    }

    pub fn col_calendar_confirm(&mut self) {
        self.push_undo();
        let (year, month, day, hour, min, sec) = match &self.col_mode {
            ColMode::Calendar { year, month, day, hour, min, sec } =>
                (*year, *month, *day, *hour, *min, *sec),
            _ => return,
        };
        self.col_mode = ColMode::Normal;
        if self.col_cursor == 0 { return; }
        let col_idx = self.col_cursor - 1;
        let Some(cat_id) = self.col_at(col_idx).map(|c| c.cat_id) else { return };
        let val = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", year, month, day, hour, min, sec);
        if let CursorPos::Item { section, item } = &self.cursor {
            if let Some(gi) = self.global_item_idx(*section, *item) {
                self.items[gi].values.insert(cat_id, val);
            }
        }
        self.sort_after_item_change();
    }

    pub fn col_calendar_cancel(&mut self) {
        self.col_mode = ColMode::Normal;
    }

    // ── SetTime modal ─────────────────────────────────────────────────────────

    pub fn col_open_set_time(&mut self) {
        let (year, month, day, hour, min, sec) = match &self.col_mode {
            ColMode::Calendar { year, month, day, hour, min, sec } =>
                (*year, *month, *day, *hour, *min, *sec),
            _ => return,
        };
        self.col_mode = ColMode::SetTime {
            year, month, day,
            hour_buf:  format!("{:02}", hour),
            min_buf:   format!("{:02}", min),
            sec_buf:   format!("{:02}", sec),
            active:    TimeField::Hour,
            orig_hour: hour,
            orig_min:  min,
            orig_sec:  sec,
        };
    }

    pub fn col_set_time_confirm(&mut self) {
        self.push_undo();
        let (year, month, day, h, m, s) = match &self.col_mode {
            ColMode::SetTime { year, month, day, hour_buf, min_buf, sec_buf, .. } => {
                let h = hour_buf.trim().parse::<u32>().unwrap_or(0).min(23);
                let m = min_buf.trim().parse::<u32>().unwrap_or(0).min(59);
                let s = sec_buf.trim().parse::<u32>().unwrap_or(0).min(59);
                (*year, *month, *day, h, m, s)
            }
            _ => return,
        };
        self.col_mode = ColMode::Normal;
        if self.col_cursor == 0 { return; }
        let col_idx = self.col_cursor - 1;
        let Some(cat_id) = self.col_at(col_idx).map(|c| c.cat_id) else { return };
        let val = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", year, month, day, h, m, s);
        if let CursorPos::Item { section, item } = &self.cursor {
            if let Some(gi) = self.global_item_idx(*section, *item) {
                self.items[gi].values.insert(cat_id, val);
            }
        }
        self.sort_after_item_change();
    }

    pub fn col_set_time_cancel(&mut self) {
        let (year, month, day, orig_hour, orig_min, orig_sec) = match &self.col_mode {
            ColMode::SetTime { year, month, day, orig_hour, orig_min, orig_sec, .. } =>
                (*year, *month, *day, *orig_hour, *orig_min, *orig_sec),
            _ => return,
        };
        self.col_mode = ColMode::Calendar {
            year, month, day,
            hour: orig_hour, min: orig_min, sec: orig_sec,
        };
    }

    pub fn col_set_time_left(&mut self) {
        if let ColMode::SetTime { active, .. } = &mut self.col_mode {
            *active = match active {
                TimeField::Hour => TimeField::Sec,
                TimeField::Min  => TimeField::Hour,
                TimeField::Sec  => TimeField::Min,
            };
        }
    }

    pub fn col_set_time_right(&mut self) {
        if let ColMode::SetTime { active, .. } = &mut self.col_mode {
            *active = match active {
                TimeField::Hour => TimeField::Min,
                TimeField::Min  => TimeField::Sec,
                TimeField::Sec  => TimeField::Hour,
            };
        }
    }

    pub fn col_set_time_backspace(&mut self) {
        if let ColMode::SetTime { active, hour_buf, min_buf, sec_buf, .. } = &mut self.col_mode {
            let buf = match active {
                TimeField::Hour => hour_buf,
                TimeField::Min  => min_buf,
                TimeField::Sec  => sec_buf,
            };
            buf.pop();
        }
    }

    pub fn col_set_time_input_char(&mut self, ch: char) {
        if !ch.is_ascii_digit() { return; }
        if let ColMode::SetTime { active, hour_buf, min_buf, sec_buf, .. } = &mut self.col_mode {
            let buf = match active {
                TimeField::Hour => hour_buf,
                TimeField::Min  => min_buf,
                TimeField::Sec  => sec_buf,
            };
            if buf.len() >= 2 { buf.clear(); }
            buf.push(ch);
        }
    }

    // ── Persistence ───────────────────────────────────────────────────────────

    /// Save to `file_path`. Encrypted if `session_password` is set, plain otherwise.
    /// No-op if no `file_path` is configured.
    pub fn save(&mut self) -> std::io::Result<()> {
        let path = match &self.file_path {
            Some(p) => p.clone(),
            None    => return Ok(()),
        };
        self.sync_cursor_to_view();
        let desc = self.file_description.clone();
        let result = if let Some(pw) = &self.session_password.clone() {
            persist::save_encrypted(&path, pw, &self.categories, &self.items, &self.view, &self.inactive_views, self.view_order_idx, self.next_id, &desc, &self.date_defaults, &self.date_globals)
        } else {
            persist::save_plain(&path, &self.categories, &self.items, &self.view, &self.inactive_views, self.view_order_idx, self.next_id, &desc, &self.date_defaults, &self.date_globals)
        };
        if result.is_ok() {
            self.dirty = false;
            self.save_depth = Some(self.undo_stack.len());
        }
        result
    }

    /// True when a buffer holds file data that `save` would miss.
    ///
    /// Narrower than `is_editing`, deliberately: the item search bar and the
    /// colour hex editor are editing states, but `save_plain` writes neither a
    /// search string nor a theme, so neither should hold a save back.
    pub fn has_pending_data_edit(&self) -> bool {
        matches!(&self.mode,
            Mode::Edit { .. } | Mode::Create { .. } |
            Mode::ItemProps { edit_buf: Some(_), .. })
        || matches!(&self.cat_state.mode,
            CatMode::Edit { .. } | CatMode::Create { .. } | CatMode::Props { .. })
        || matches!(&self.vmgr_state.mode,
            ViewMgrMode::Rename { .. } |
            ViewMgrMode::Props { name_editing: true, .. })
        || matches!(&self.col_mode, ColMode::Form { .. } | ColMode::Props { .. })
        || matches!(&self.sec_mode,
            SectionMode::Props { active_field: SecPropsField::Head, .. })
        || matches!(&self.save_state, SaveState::FileProps { .. })
    }

    /// Accept what the user has typed, where that can be done without
    /// finishing something they have not.
    ///
    /// An in-place edit of a single value is committed: its confirm writes the
    /// value and hands control back without closing anything unexpected, and
    /// item_props_text_confirm leaves its dialog standing. A multi-field dialog
    /// is left alone, because confirming a half-filled Column Add would create
    /// a column nobody asked for.
    ///
    /// Returns true if anything is still pending afterwards. That includes a
    /// commit that refused: `confirm` stays in edit mode on an invalid date,
    /// and the caller has to treat that as unsaved rather than assume it took.
    fn commit_pending_edit(&mut self) -> bool {
        if matches!(&self.mode, Mode::Edit { .. } | Mode::Create { .. }) {
            self.confirm();
        } else if matches!(&self.mode, Mode::ItemMove { .. }) {
            // A walk in flight is an uncommitted edit like any other.  Commit
            // it, so that what lands on disk is what the screen shows and a
            // later Esc cannot put the item back behind the save.
            self.item_move_confirm();
        } else if matches!(&self.mode, Mode::ItemProps { edit_buf: Some(_), .. }) {
            self.item_props_text_confirm();
        } else if matches!(&self.cat_state.mode,
                           CatMode::Edit { .. } | CatMode::Create { .. }) {
            self.cat_confirm();
        } else if matches!(&self.col_mode, ColMode::Move) {
            // Same as the item and category walks: a Reposition in flight is an
            // uncommitted edit, and a save must not leave an Esc able to put the
            // column back behind what has gone to disk.
            self.col_move_confirm();
        } else if matches!(&self.cat_state.mode, CatMode::Move) {
            // As with Mode::ItemMove above: a walk in flight is an uncommitted
            // edit, and a save must not leave an Esc able to put the category
            // back behind what has gone to disk.
            self.cat_move_confirm();
        } else if matches!(&self.vmgr_state.mode, ViewMgrMode::Rename { .. }) {
            self.vmgr_rename_confirm();
        }
        self.has_pending_data_edit()
    }

    /// Every deliberate save: Ctrl+S, Menu > File > Save, and Yes on the
    /// ask-save dialog. Commits what it can, writes the file, and refuses to
    /// call the result clean if a buffer was left out -- because `dirty` is
    /// what makes Ctrl+Q ask, and a save that clears it while holding an
    /// uncommitted edit is how that edit gets lost without a prompt.
    pub fn save_requested(&mut self) {
        let still_pending = self.commit_pending_edit();
        let _ = self.save();
        if still_pending {
            self.dirty = true;
            // No point in the undo stack corresponds to what is on disk, so
            // undoing back to one must not be read as "returned to saved".
            self.save_depth = None;
        }
    }

    // ── Dynamic section sync ──────────────────────────────────────────────────

    /// Ensure all views' sections match their `sec_subs`/`sec_all` rules against
    /// the current category tree.  Call after any structural category mutation.
    pub fn sync_dynamic_sections(&mut self) {
        let cats = self.categories.clone();  // clone to avoid split-borrow issues
        Self::sync_one_view_dynamic(&mut self.view, &cats, &mut self.next_id);
        for view in &mut self.inactive_views {
            Self::sync_one_view_dynamic(view, &cats, &mut self.next_id);
        }
        // Newly added auto sections are appended, so re-sort to put them in place.
        self.resort_sections();
    }

    /// Re-apply every view's section sorting, keeping the cursor on its section.
    pub fn resort_sections(&mut self) {
        let cats = self.categories.clone();
        let cur_sec_id = match self.cursor {
            CursorPos::SectionHead(s) | CursorPos::Item { section: s, .. } =>
                self.view.sections.get(s).map(|sec| sec.id),
        };
        sort_view_sections(&mut self.view, &cats);
        for view in &mut self.inactive_views { sort_view_sections(view, &cats); }
        if let Some(new_s) = cur_sec_id
            .and_then(|id| self.view.sections.iter().position(|s| s.id == id))
        {
            self.cursor = match self.cursor {
                CursorPos::SectionHead(_)    => CursorPos::SectionHead(new_s),
                CursorPos::Item { item, .. } => CursorPos::Item { section: new_s, item },
            };
        }
    }

    fn sync_one_view_dynamic(view: &mut View, cats: &[Category], next_id: &mut usize) {
        // No early return when both rule lists are empty: dropping a view's last
        // Subs/All rule is exactly when its auto sections need clearing out.
        let wanted = dynamic_wanted_ids(&view.sec_subs, &view.sec_all, cats);

        let mut existing_cats = std::collections::HashSet::new();
        collect_all_cat_ids(cats, &mut existing_cats);

        // Remove auto sections whose category was deleted, or that are no longer wanted.
        view.sections.retain(|s| {
            if !existing_cats.contains(&s.cat_id) { return false; }   // category gone
            if s.auto && !wanted.contains(&s.cat_id) { return false; } // rule removed
            true
        });

        // Add auto sections for wanted cat_ids not yet present (in flatten order).
        let current: std::collections::HashSet<usize> =
            view.sections.iter().map(|s| s.cat_id).collect();
        for entry in flatten_cats(cats) {
            if wanted.contains(&entry.id) && !current.contains(&entry.id) {
                let id = *next_id;
                *next_id += 1;
                view.sections.push(Section {
                    id, name: entry.name, cat_id: entry.id, auto: true,
                    sort_new:         SortNewItems::OnLeavingSection,
                    primary_on:       SortOn::None,   primary_order:   SortOrder::Ascending,  primary_na:   SortNa::Bottom,
                    primary_cat_id:   None,           primary_seq:     SortSeq::CategoryHierarchy,
                    secondary_on:     SortOn::None,   secondary_order: SortOrder::Ascending,  secondary_na: SortNa::Bottom,
                    secondary_cat_id: None,           secondary_seq:   SortSeq::CategoryHierarchy,
                    filter:           vec![], date_filter: None,
                    columns:          vec![], left_count: 0,
                });
            }
        }
        // Covers the sections pushed just above, and -- because every toggle of
        // the View Properties Sections picker ends by calling
        // `sync_dynamic_sections`, which runs this over every view -- the
        // manual sections that picker adds as well.  A section that joins a
        // view shows the view's linked columns; one that already has its own
        // is left alone, so this cannot undo an unlink.
        give_view_linked_cols(view);
    }

    /// Called when the user presses Ctrl+Q.
    /// If there are unsaved changes and a file is open, show the ask-save dialog.
    /// Otherwise quit immediately.
    pub fn trigger_quit(&mut self) {
        if self.dirty && self.file_path.is_some() {
            self.save_state = SaveState::AskOnQuit { choice: AskChoice::Yes };
        } else {
            self.quit = true;
        }
    }

    // ── Ask-save dialog ───────────────────────────────────────────────────────

    pub fn ask_save_confirm(&mut self) {
        self.save_requested();
        self.save_state = SaveState::Idle;
        self.quit = true;
    }

    pub fn ask_save_no(&mut self) {
        self.save_state = SaveState::Idle;
        self.quit = true;
    }

    pub fn ask_save_cancel(&mut self) {
        self.save_state = SaveState::Idle;
    }

    pub fn ask_save_set_choice(&mut self, choice: AskChoice) {
        if let SaveState::AskOnQuit { choice: c } = &mut self.save_state {
            *c = choice;
        }
    }

    pub fn ask_save_toggle(&mut self) {
        if let SaveState::AskOnQuit { choice } = &mut self.save_state {
            *choice = match choice {
                AskChoice::Yes => AskChoice::No,
                _              => AskChoice::Yes,
            };
        }
    }

    // ── Password-entry dialog ─────────────────────────────────────────────────

    // ── Menu action dispatch ──────────────────────────────────────────────────

    pub fn handle_file_save(&mut self) {
        self.save_requested();
    }



    // ── Printing ──────────────────────────────────────────────────────────────

    /// File > Print > Final.
    pub fn print_open_final(&mut self) {
        let file_buf = self.print_settings.file.clone();
        self.print_mode = PrintMode::Final {
            file_editing: false,
            file_pre_edit: None,
            field:     PrintField::What,
            what:      self.print_settings.what,
            include:   self.print_settings.include,
            dest:      self.print_settings.dest,
            width:     self.print_settings.width,
            width_buf: None,
            file_cur:  file_buf.chars().count(),
            file_buf,
        };
    }

    /// Any key at all dismisses the About box.  It is a statement, not a
    /// question, so there is nothing to confirm or cancel.
    pub fn about_close(&mut self) {
        self.about_open = false;
    }

    /// Any key dismisses the result message; ESC closes the Print Final box.
    pub fn print_cancel(&mut self) {
        self.print_mode = PrintMode::Normal;
    }

    pub fn print_field_next(&mut self) {
        self.print_end_edit();
        self.print_width_commit();
        if let PrintMode::Final { field, .. } = &mut self.print_mode {
            *field = match *field {
                PrintField::What    => PrintField::Include,
                PrintField::Include => PrintField::Dest,
                PrintField::Dest    => PrintField::Width,
                PrintField::Width   => PrintField::File,
                PrintField::File    => PrintField::What,
            };
        }
    }

    pub fn print_field_prev(&mut self) {
        self.print_end_edit();
        self.print_width_commit();
        if let PrintMode::Final { field, .. } = &mut self.print_mode {
            *field = match *field {
                PrintField::What    => PrintField::File,
                PrintField::Include => PrintField::What,
                PrintField::Dest    => PrintField::Include,
                PrintField::Width   => PrintField::Dest,
                PrintField::File    => PrintField::Width,
            };
        }
    }

    /// SPACE, and + and -, change the field the box is on: a choice field steps
    /// to its next choice, the width up or down by one.
    ///
    /// `up` is only consulted by the width, because a list of three choices
    /// walked in one direction reaches all of them.
    /// DEL: empty the file name.  See `col_props_clear_field`.
    pub fn print_clear_field(&mut self) {
        if let PrintMode::Final { field: PrintField::File, file_buf, file_cur,
                                  file_editing: false, .. } = &mut self.print_mode
        {
            file_buf.clear();
            *file_cur = 0;
        }
    }

    /// F2 (EDIT) or `i`: open the file name for text.
    pub fn print_begin_edit(&mut self) {
        let PrintMode::Final { field: PrintField::File, file_buf, .. } = &self.print_mode
            else { return };
        let before = file_buf.clone();
        if let PrintMode::Final { file_editing, file_pre_edit, file_cur, .. } = &mut self.print_mode {
            // Caret on the first character; see `col_props_begin_edit`.
            *file_cur      = 0;
            *file_editing  = true;
            *file_pre_edit = Some(before);
        }
    }

    pub fn print_editing(&self) -> bool {
        matches!(self.print_mode, PrintMode::Final { file_editing: true, .. })
    }

    pub fn print_end_edit(&mut self) {
        if let PrintMode::Final { file_editing, file_pre_edit, .. } = &mut self.print_mode {
            *file_editing  = false;
            *file_pre_edit = None;
        }
    }

    pub fn print_cancel_edit(&mut self) {
        let Some(before) = (match &self.print_mode {
            PrintMode::Final { file_pre_edit, .. } => file_pre_edit.clone(),
            _ => None,
        }) else { return };
        if let PrintMode::Final { file_buf, file_cur, file_editing, file_pre_edit, .. } =
            &mut self.print_mode
        {
            *file_cur = before.chars().count();
            *file_buf = before;
            *file_editing  = false;
            *file_pre_edit = None;
        }
    }

    pub fn print_step_field(&mut self, up: bool) {
        self.print_width_commit();
        if let PrintMode::Final { field, what, include, dest, width, .. } = &mut self.print_mode {
            match *field {
                PrintField::What    => *what    = what.next(),
                PrintField::Include => *include = include.next(),
                PrintField::Dest    => *dest    = dest.next(),
                PrintField::Width   => {
                    let v = if up { *width + 1 } else { width.saturating_sub(1) };
                    *width = crate::print::clamp_width(v);
                }
                PrintField::File    => {}
            }
        }
    }

    /// A digit begins or extends a typed width.
    pub fn print_width_type(&mut self, ch: char) {
        if let PrintMode::Final { field: PrintField::Width, width_buf, .. } = &mut self.print_mode {
            width_buf.get_or_insert_with(String::new).push(ch);
        }
    }

    pub fn print_width_backspace(&mut self) {
        if let PrintMode::Final { width_buf: Some(text), .. } = &mut self.print_mode {
            text.pop();
        }
    }

    /// Take whatever has been typed into the width and make it the width.
    ///
    /// A buffer that is not a number is dropped rather than zeroing the
    /// setting: the user was typing, and half a number is not an instruction.
    fn print_width_commit(&mut self) {
        if let PrintMode::Final { width, width_buf, .. } = &mut self.print_mode {
            if let Some(text) = width_buf.take() {
                if let Ok(v) = text.trim().parse::<usize>() {
                    *width = crate::print::clamp_width(v);
                }
            }
        }
    }

    /// The width as it would be if the digits being typed were accepted, which
    /// is what the box has to describe while they are being typed.
    pub fn print_pending_width(width: usize, buf: Option<&str>) -> usize {
        match buf.and_then(|t| t.trim().parse::<usize>().ok()) {
            Some(v) => crate::print::clamp_width(v),
            None    => width,
        }
    }

    /// ENTER in the Print Final box: keep the settings and write the file.
    pub fn print_confirm(&mut self) {
        // A width still being typed is taken first, so typing 40 and pressing
        // ENTER does what it looks like it does.
        self.print_width_commit();
        let PrintMode::Final { what, include, dest, width, file_buf, .. } = &self.print_mode
        else { return };
        self.print_settings = crate::print::PrintSettings {
            what:    *what,
            include: *include,
            dest:    *dest,
            width:   *width,
            file:    file_buf.trim().to_string(),
        };
        let path = crate::print::resolve_file(&self.print_settings, self.file_path.as_deref());
        let body = match self.print_settings.dest {
            crate::print::PrintDest::TextFile =>
                crate::print::text_document(self, &self.print_settings),
            crate::print::PrintDest::HtmlFile =>
                crate::print::html_document(self, &self.print_settings),
        };
        let message = match std::fs::write(&path, body.as_bytes()) {
            Ok(())  => format!("Written to {}", path.display()),
            Err(e)  => format!("Could not write {}: {}", path.display(), e),
        };
        self.print_mode = PrintMode::Done { message };
    }

    // ── File Properties dialog ────────────────────────────────────────────────

    pub fn open_file_props(&mut self) {
        let cursor = self.file_description.chars().count();
        self.save_state = SaveState::FileProps {
            desc_buf:      self.file_description.clone(),
            desc_cursor:   cursor,
            desc_editing:  false,
            desc_pre_edit: None,
            active_field:  FilePropsField::Description,
            dates_sub:     None,
            password_sub:  None,
        };
    }

    pub fn file_props_tab(&mut self) {
        if let SaveState::FileProps { active_field, desc_editing, desc_pre_edit,
                                      password_sub: None, .. } = &mut self.save_state {
            if *active_field == FilePropsField::Description {
                *desc_editing  = false;
                *desc_pre_edit = None;
            }
            *active_field = match *active_field {
                FilePropsField::Description => FilePropsField::Password,
                FilePropsField::Password    => FilePropsField::GlobalDates,
                FilePropsField::GlobalDates => FilePropsField::Description,
            };
        }
    }

    pub fn file_props_desc_begin_edit(&mut self) {
        if let SaveState::FileProps { active_field: FilePropsField::Description,
                                      desc_editing, desc_cursor, desc_buf,
                                      desc_pre_edit, .. } = &mut self.save_state {
            // Caret on the first character; see `col_props_begin_edit`.
            *desc_cursor   = 0;
            *desc_pre_edit = Some(desc_buf.clone());
            *desc_editing  = true;
        }
    }

    /// ENTER with the description open: keep what was typed, and leave the box
    /// open.  A second ENTER reaches the box and writes it.
    ///
    /// This box used to write and close on the first press, the one gated field
    /// in beeswax whose ENTER did not mean "complete the setting".  The value
    /// is buffered either way -- `file_props_confirm` is what copies `desc_buf`
    /// into `file_description` -- so completing the text writes nothing and
    /// costs nothing to undo.
    pub fn file_props_desc_end_edit(&mut self) {
        if let SaveState::FileProps { desc_editing, desc_pre_edit, .. } = &mut self.save_state {
            *desc_editing  = false;
            *desc_pre_edit = None;
        }
    }

    // ── Global date settings ──────────────────────────────────────────────
    //
    // File Properties > Global date settings, Agenda's box of fifteen.  Two
    // of its rows are doors to boxes of their own: Display format, holding
    // the seven settings a Date column also carries, and Input format.

    pub fn file_props_dates_open_p(&self) -> bool {
        matches!(&self.save_state, SaveState::FileProps { dates_sub: Some(_), .. })
    }

    pub fn file_props_dates_open(&mut self) {
        let (display, globals) = (self.date_defaults.clone(), self.date_globals.clone());
        if let SaveState::FileProps { active_field: FilePropsField::GlobalDates, dates_sub, .. }
            = &mut self.save_state
        {
            *dates_sub = Some(DatesBox {
                globals, display,
                active_field: DatesField::DisplayFormat,
                set_pick: None, text_buf: String::new(), text_cur: 0,
                editing: false, pre_edit: None,
                display_sub: None, input_sub: None,
            });
        }
    }

    pub fn file_props_dates_cancel(&mut self) {
        if let SaveState::FileProps { dates_sub, .. } = &mut self.save_state { *dates_sub = None; }
    }

    /// ENTER: the file's settings become what the box holds.
    pub fn file_props_dates_confirm(&mut self) {
        let Some(b) = self.file_props_dates_mut() else { return };
        let (display, globals) = (b.display.clone(), b.globals.clone());
        self.date_defaults = display;
        self.date_globals  = globals;
        self.dirty = true;
        self.file_props_dates_cancel();
    }

    pub fn file_props_dates_mut(&mut self) -> Option<&mut DatesBox> {
        match &mut self.save_state {
            SaveState::FileProps { dates_sub, .. } => dates_sub.as_mut(),
            _ => None,
        }
    }

    pub fn file_props_dates_ref(&self) -> Option<&DatesBox> {
        match &self.save_state {
            SaveState::FileProps { dates_sub: Some(b), .. } => Some(b),
            _ => None,
        }
    }

    /// The rows on show, in order.
    ///
    /// Two of the fifteen are conditional, exactly as `Show am/pm` is on the
    /// column box: Agenda asks for a day number only once a month alone
    /// means the Nth day, and for a time only once done items are going
    /// somewhere.
    pub fn file_props_dates_rows(&self) -> Vec<DatesField> {
        use crate::model::{MonthAlone, DoneAction};
        let Some(b) = self.file_props_dates_ref() else { return Vec::new() };
        let mut v = vec![DatesField::DisplayFormat, DatesField::InputFormat,
                         DatesField::Morning, DatesField::Afternoon, DatesField::Evening,
                         DatesField::WeekBegin, DatesField::WeekEnd,
                         DatesField::FirstQuarter, DatesField::YearBegin, DatesField::YearEnd,
                         DatesField::MonthAlone];
        if b.globals.month_alone == MonthAlone::NthDay { v.push(DatesField::MonthDay); }
        v.push(DatesField::DoneAction);
        if b.globals.done_action != DoneAction::NoAction { v.push(DatesField::DoneWhen); }
        v.push(DatesField::DoneFile);
        v
    }

    pub fn file_props_dates_step_field(&mut self, forward: bool) {
        let rows = self.file_props_dates_rows();
        if rows.is_empty() { return }
        let Some(b) = self.file_props_dates_mut() else { return };
        b.editing = false;
        let at = rows.iter().position(|f| *f == b.active_field).unwrap_or(0);
        let n  = rows.len();
        b.active_field = rows[if forward { (at + 1) % n } else { (at + n - 1) % n }];
    }

    pub fn file_props_dates_step(&mut self, forward: bool) {
        let Some(b) = self.file_props_dates_mut() else { return };
        let field = b.active_field;
        dates_choice_step(field, forward, &mut b.globals);
    }

    pub fn file_props_dates_choices_open_p(&self) -> bool {
        self.file_props_dates_ref().is_some_and(|b| b.set_pick.is_some())
    }

    pub fn file_props_dates_choices_open(&mut self) {
        let Some(b) = self.file_props_dates_mut() else { return };
        let field = b.active_field;
        if dates_choice_list(field).is_empty() { return }
        let cursor = dates_choice_current(field, &b.globals);
        b.set_pick = Some(DatesPick { field, cursor });
    }

    pub fn file_props_dates_choices_move(&mut self, down: bool) {
        let Some(b) = self.file_props_dates_mut() else { return };
        let Some(p) = b.set_pick else { return };
        let n = dates_choice_list(p.field).len();
        if n == 0 { return }
        if let Some(q) = b.set_pick.as_mut() {
            q.cursor = if down { (q.cursor + 1).min(n - 1) } else { q.cursor.saturating_sub(1) };
        }
    }

    pub fn file_props_dates_choices_confirm(&mut self) {
        let Some(b) = self.file_props_dates_mut() else { return };
        let Some(p) = b.set_pick else { return };
        dates_choice_apply(p.field, p.cursor, &mut b.globals);
        b.set_pick = None;
        self.file_props_dates_clamp();
    }

    pub fn file_props_dates_choices_cancel(&mut self) {
        if let Some(b) = self.file_props_dates_mut() { b.set_pick = None; }
    }

    /// Keep the cursor on a row that is still on show.
    ///
    /// Picking `No action` while sitting on `When` would otherwise leave the
    /// cursor on a row that is no longer drawn.
    fn file_props_dates_clamp(&mut self) {
        let rows = self.file_props_dates_rows();
        let Some(b) = self.file_props_dates_mut() else { return };
        if !rows.contains(&b.active_field) {
            if let Some(f) = rows.last() { b.active_field = *f; }
        }
    }

    /// F2 on a typed row: start editing, with what is there as the text.
    pub fn file_props_dates_begin_edit(&mut self) {
        let Some(b) = self.file_props_dates_mut() else { return };
        let field = b.active_field;
        if !dates_is_typed(field) { return }
        let cur = dates_value(field, &b.globals);
        b.pre_edit = Some(cur.clone());
        b.text_cur = cur.chars().count();
        b.text_buf = cur;
        b.editing  = true;
    }

    /// ENTER on a typed row: read the text back, and keep what was there if
    /// it cannot be read.
    ///
    /// Agenda also steps these with SPACEBAR and the grey +/- keys, hour and
    /// minute apart; beeswax takes the whole value typed, which the manual
    /// offers too -- *"Or simply type the entire time yourself"*.
    pub fn file_props_dates_end_edit(&mut self) {
        use crate::model::{MonthDay, HourMin};
        let Some(b) = self.file_props_dates_mut() else { return };
        let (field, text) = (b.active_field, b.text_buf.trim().to_string());
        match field {
            DatesField::Morning | DatesField::Afternoon | DatesField::Evening => {
                if let Some((h, m)) = parse_time_strict(&text) {
                    let t = HourMin { hour: h, min: m };
                    match field {
                        DatesField::Morning   => b.globals.morning   = t,
                        DatesField::Afternoon => b.globals.afternoon = t,
                        _                     => b.globals.evening   = t,
                    }
                }
            }
            DatesField::FirstQuarter | DatesField::YearBegin | DatesField::YearEnd => {
                if let Some(md) = parse_month_day(&text) {
                    match field {
                        DatesField::FirstQuarter => b.globals.first_quarter = md,
                        DatesField::YearBegin    => b.globals.year_begin    = md,
                        _                        => b.globals.year_end      = md,
                    }
                } else { let _: Option<MonthDay> = None; }
            }
            DatesField::MonthDay => {
                if let Ok(n) = text.parse::<u32>() {
                    if (1..=31).contains(&n) { b.globals.month_day = n; }
                }
            }
            DatesField::DoneFile => b.globals.done_file = text,
            _ => {}
        }
        b.editing  = false;
        b.pre_edit = None;
    }

    pub fn file_props_dates_cancel_edit(&mut self) {
        if let Some(b) = self.file_props_dates_mut() {
            b.pre_edit = None;
            b.editing  = false;
        }
    }

    /// F8: put one setting back to what a new file would have.
    pub fn file_props_dates_default_field(&mut self) {
        let def = crate::model::DateGlobals::default();
        let Some(b) = self.file_props_dates_mut() else { return };
        match b.active_field {
            DatesField::Morning      => b.globals.morning       = def.morning,
            DatesField::Afternoon    => b.globals.afternoon     = def.afternoon,
            DatesField::Evening      => b.globals.evening       = def.evening,
            DatesField::WeekBegin    => b.globals.week_begin    = def.week_begin,
            DatesField::WeekEnd      => b.globals.week_end      = def.week_end,
            DatesField::FirstQuarter => b.globals.first_quarter = def.first_quarter,
            DatesField::YearBegin    => b.globals.year_begin    = def.year_begin,
            DatesField::YearEnd      => b.globals.year_end      = def.year_end,
            DatesField::MonthAlone   => b.globals.month_alone   = def.month_alone,
            DatesField::MonthDay     => b.globals.month_day     = def.month_day,
            DatesField::DoneAction   => b.globals.done_action   = def.done_action,
            DatesField::DoneWhen     => b.globals.done_when     = def.done_when,
            DatesField::DoneFile     => b.globals.done_file     = def.done_file.clone(),
            DatesField::DisplayFormat => b.display = DateFmt::default(),
            DatesField::InputFormat   => b.globals.input = Default::default(),
        }
        self.file_props_dates_clamp();
    }

    // ── Input format ──────────────────────────────────────────────────────

    pub fn file_props_input_open_p(&self) -> bool {
        self.file_props_dates_ref().is_some_and(|b| b.input_sub.is_some())
    }

    pub fn file_props_input_open(&mut self) {
        let Some(b) = self.file_props_dates_mut() else { return };
        b.input_sub = Some(InputBox {
            fmt: b.globals.input.clone(),
            active_field: InputField::Order,
            set_pick: None,
        });
    }

    pub fn file_props_input_cancel(&mut self) {
        if let Some(b) = self.file_props_dates_mut() { b.input_sub = None; }
    }

    pub fn file_props_input_confirm(&mut self) {
        let Some(b) = self.file_props_dates_mut() else { return };
        if let Some(i) = b.input_sub.as_ref() { b.globals.input = i.fmt.clone(); }
        b.input_sub = None;
    }

    pub fn file_props_input_mut(&mut self) -> Option<&mut InputBox> {
        self.file_props_dates_mut().and_then(|b| b.input_sub.as_mut())
    }

    pub fn file_props_input_ref(&self) -> Option<&InputBox> {
        self.file_props_dates_ref().and_then(|b| b.input_sub.as_ref())
    }

    pub fn file_props_input_step_field(&mut self, forward: bool) {
        let Some(i) = self.file_props_input_mut() else { return };
        let order = [InputField::Order, InputField::Sep, InputField::Clock];
        let at = order.iter().position(|f| *f == i.active_field).unwrap_or(0);
        i.active_field = order[if forward { (at + 1) % 3 } else { (at + 2) % 3 }];
    }

    pub fn file_props_input_step(&mut self, forward: bool) {
        let Some(i) = self.file_props_input_mut() else { return };
        let field = i.active_field;
        let n = input_choice_list(field).len();
        if n == 0 { return }
        let at = input_choice_current(field, &i.fmt);
        let to = if forward { (at + 1) % n } else { (at + n - 1) % n };
        input_choice_apply(field, to, &mut i.fmt);
    }

    pub fn file_props_input_choices_open_p(&self) -> bool {
        self.file_props_input_ref().is_some_and(|i| i.set_pick.is_some())
    }

    pub fn file_props_input_choices_open(&mut self) {
        let Some(i) = self.file_props_input_mut() else { return };
        let field = i.active_field;
        i.set_pick = Some(input_choice_current(field, &i.fmt));
    }

    pub fn file_props_input_choices_move(&mut self, down: bool) {
        let Some(i) = self.file_props_input_mut() else { return };
        let n = input_choice_list(i.active_field).len();
        let Some(c) = i.set_pick else { return };
        i.set_pick = Some(if down { (c + 1).min(n - 1) } else { c.saturating_sub(1) });
    }

    pub fn file_props_input_choices_confirm(&mut self) {
        let Some(i) = self.file_props_input_mut() else { return };
        let (field, Some(c)) = (i.active_field, i.set_pick) else { return };
        input_choice_apply(field, c, &mut i.fmt);
        i.set_pick = None;
    }

    pub fn file_props_input_choices_cancel(&mut self) {
        if let Some(i) = self.file_props_input_mut() { i.set_pick = None; }
    }

    pub fn file_props_input_default_field(&mut self) {
        let def = crate::model::InputFmt::default();
        let Some(i) = self.file_props_input_mut() else { return };
        match i.active_field {
            InputField::Order => i.fmt.order = def.order,
            InputField::Sep   => i.fmt.sep   = def.sep,
            InputField::Clock => i.fmt.clock = def.clock,
        }
    }

    // ── The seven behind `Display format` ─────────────────────────────────

    pub fn file_props_display_open_p(&self) -> bool {
        self.file_props_dates_ref().is_some_and(|b| b.display_sub.is_some())
    }

    /// Open the Display Format box on the settings the box above it holds.
    pub fn file_props_display_open(&mut self) {
        let Some(b) = self.file_props_dates_mut() else { return };
        let fmt = b.display.clone();
        let pattern_buf = custom_pattern(Some(&fmt)).unwrap_or("").to_string();
        b.display_sub = Some(DisplayFormatSub {
            pattern_cur: pattern_buf.chars().count(),
            fmt, pattern_buf,
            active_field: PropsField::DateDisplay,
            set_pick: None, editing: false, pre_edit: None,
        });
    }

    pub fn file_props_display_cancel(&mut self) {
        if let Some(b) = self.file_props_dates_mut() { b.display_sub = None; }
    }

    /// ENTER: the seven go back to the box above, not to the file -- that
    /// box's own ENTER is what reaches the file.
    pub fn file_props_display_confirm(&mut self) {
        let Some(b) = self.file_props_dates_mut() else { return };
        let Some(d) = b.display_sub.as_ref() else { return };
        let mut f = d.fmt.clone();
        if let DateDisplay::Custom(_) = f.display {
            let p = d.pattern_buf.trim();
            f.display = DateDisplay::Custom(
                if p.is_empty() { DEFAULT_PATTERN.to_string() } else { p.to_string() });
        }
        b.display = f;
        b.display_sub = None;
    }

    pub fn file_props_display_step_field(&mut self, forward: bool) {
        let custom = matches!(self.file_props_display_fmt().map(|f| &f.display),
                              Some(DateDisplay::Custom(_)));
        let ampm = self.file_props_display_fmt().is_some_and(|f| f.clock == Clock::Hr12);
        let Some(d) = self.file_props_display_mut() else { return };
        d.editing = false;
        let order: Vec<PropsField> = if custom {
            vec![PropsField::DateDisplay, PropsField::Pattern]
        } else {
            let mut v = vec![PropsField::DateDisplay, PropsField::ShowDow, PropsField::Clock,
                             PropsField::DateFmtCode];
            if ampm { v.push(PropsField::ShowAmPm); }
            v.push(PropsField::DateSep);
            v.push(PropsField::TimeSep);
            v
        };
        let at = order.iter().position(|f| *f == d.active_field).unwrap_or(0);
        let n  = order.len();
        d.active_field = order[if forward { (at + 1) % n } else { (at + n - 1) % n }];
    }

    pub fn file_props_display_fmt(&self) -> Option<&DateFmt> {
        self.file_props_dates_ref().and_then(|b| b.display_sub.as_ref()).map(|d| &d.fmt)
    }

    pub fn file_props_display_mut(&mut self) -> Option<&mut DisplayFormatSub> {
        self.file_props_dates_mut().and_then(|b| b.display_sub.as_mut())
    }

    pub fn file_props_display_step(&mut self, forward: bool) {
        let Some(d) = self.file_props_display_mut() else { return };
        let (field, mut linked) = (d.active_field, true);
        if matches!(field, PropsField::Pattern) { return; }
        props_choice_step_pub(field, forward, &mut linked, Some(&mut d.fmt));
        let seeded = custom_pattern(Some(&d.fmt)).map(str::to_string);
        if let Some(p) = seeded {
            if d.pattern_buf.is_empty() { d.pattern_cur = p.chars().count(); d.pattern_buf = p; }
        }
    }

    pub fn file_props_display_choices_open(&mut self) {
        let Some(d) = self.file_props_display_mut() else { return };
        let field = d.active_field;
        if props_choice_list(field, Some(&d.fmt)).is_empty() { return; }
        let cursor = props_choice_current(field, true, Some(&d.fmt));
        d.set_pick = Some(SetPick { field, cursor });
    }

    pub fn file_props_display_choices_move(&mut self, down: bool) {
        let Some(d) = self.file_props_display_mut() else { return };
        let Some(p) = d.set_pick else { return };
        let n = props_choice_list(p.field, Some(&d.fmt)).len();
        if n == 0 { return; }
        if let Some(q) = d.set_pick.as_mut() {
            q.cursor = if down { (q.cursor + 1).min(n - 1) } else { q.cursor.saturating_sub(1) };
        }
    }

    pub fn file_props_display_choices_confirm(&mut self) {
        let Some(d) = self.file_props_display_mut() else { return };
        let Some(p) = d.set_pick else { return };
        let was_custom = matches!(d.fmt.display, DateDisplay::Custom(_));
        let mut linked = true;
        props_choice_apply(p.field, p.cursor, &mut linked, Some(&mut d.fmt));
        d.set_pick = None;
        if !was_custom {
            if let Some(q) = custom_pattern(Some(&d.fmt)).map(str::to_string) {
                d.pattern_cur = q.chars().count();
                d.pattern_buf = q;
            }
        }
    }

    pub fn file_props_display_choices_cancel(&mut self) {
        if let Some(d) = self.file_props_display_mut() { d.set_pick = None; }
    }

    pub fn file_props_display_choices_open_p(&self) -> bool {
        self.file_props_dates_ref().and_then(|b| b.display_sub.as_ref())
            .is_some_and(|d| d.set_pick.is_some())
    }

    /// F8: put one setting back to what a new file would have.
    pub fn file_props_display_default_field(&mut self) {
        let def = DateFmt::default();
        let Some(d) = self.file_props_display_mut() else { return };
        match d.active_field {
            PropsField::DateDisplay => d.fmt.display   = def.display,
            PropsField::ShowDow     => d.fmt.show_dow  = def.show_dow,
            PropsField::Clock       => d.fmt.clock     = def.clock,
            PropsField::DateFmtCode => d.fmt.code      = def.code,
            PropsField::ShowAmPm    => d.fmt.show_ampm = def.show_ampm,
            PropsField::DateSep     => d.fmt.date_sep  = def.date_sep,
            PropsField::TimeSep     => d.fmt.time_sep  = def.time_sep,
            _ => {}
        }
    }

    pub fn file_props_confirm(&mut self) {
        if let SaveState::FileProps { password_sub: Some(_), .. } = &self.save_state {
            self.file_props_pw_confirm();
            return;
        }
        let desc = match &self.save_state {
            SaveState::FileProps { desc_buf, .. } => desc_buf.clone(),
            _ => return,
        };
        self.file_description = desc;
        self.dirty = true;
        self.save_state = SaveState::Idle;
    }

    pub fn file_props_cancel(&mut self) {
        if let SaveState::FileProps { password_sub: Some(_), .. } = &self.save_state {
            if let SaveState::FileProps { password_sub, .. } = &mut self.save_state {
                *password_sub = None;
            }
            return;
        }
        if let SaveState::FileProps { desc_editing: true, .. } = &self.save_state {
            if let SaveState::FileProps { desc_buf, desc_cursor, desc_editing,
                                         desc_pre_edit, .. } = &mut self.save_state {
                if let Some(before) = desc_pre_edit.take() {
                    *desc_cursor = before.chars().count();
                    *desc_buf    = before;
                }
                *desc_editing = false;
            }
            return;
        }
        self.save_state = SaveState::Idle;
    }

    pub fn file_props_open_password(&mut self) {
        if !matches!(&self.save_state, SaveState::FileProps { active_field: FilePropsField::Password, password_sub: None, .. }) {
            return;
        }
        let has_current = self.session_password.is_some();
        if let SaveState::FileProps { password_sub, .. } = &mut self.save_state {
            *password_sub = Some(FilePropsPasswordSub {
                has_current,
                cur_buf:     String::new(),
                pw_buf:      String::new(),
                pw2_buf:     String::new(),
                active:      0,
                error:       None,
            });
        }
    }

    pub fn file_props_pw_tab(&mut self) {
        if let SaveState::FileProps { password_sub: Some(sub), .. } = &mut self.save_state {
            let max = if sub.has_current { 2u8 } else { 1u8 };
            sub.active = (sub.active + 1) % (max + 1);
            sub.error = None;
        }
    }

    pub fn file_props_pw_char(&mut self, ch: char) {
        if let SaveState::FileProps { password_sub: Some(sub), .. } = &mut self.save_state {
            match (sub.has_current, sub.active) {
                (false, 0) | (true, 1) => sub.pw_buf.push(ch),
                (false, 1) | (true, 2) => sub.pw2_buf.push(ch),
                (true,  0)             => sub.cur_buf.push(ch),
                _                      => {}
            }
        }
    }

    pub fn file_props_pw_backspace(&mut self) {
        if let SaveState::FileProps { password_sub: Some(sub), .. } = &mut self.save_state {
            match (sub.has_current, sub.active) {
                (false, 0) | (true, 1) => { sub.pw_buf.pop(); }
                (false, 1) | (true, 2) => { sub.pw2_buf.pop(); }
                (true,  0)             => { sub.cur_buf.pop(); }
                _                      => {}
            }
        }
    }

    pub fn file_props_pw_confirm(&mut self) {
        let (has_current, cur_buf, pw_buf, pw2_buf) = match &self.save_state {
            SaveState::FileProps { password_sub: Some(sub), .. } =>
                (sub.has_current, sub.cur_buf.clone(), sub.pw_buf.clone(), sub.pw2_buf.clone()),
            _ => return,
        };

        if has_current {
            if self.session_password.as_deref() != Some(&cur_buf) {
                if let SaveState::FileProps { password_sub: Some(sub), .. } = &mut self.save_state {
                    sub.error  = Some("Current password is incorrect".to_string());
                    sub.active = 0;
                }
                return;
            }
        }

        if pw_buf != pw2_buf {
            if let SaveState::FileProps { password_sub: Some(sub), .. } = &mut self.save_state {
                sub.error  = Some("Passwords do not match".to_string());
                sub.pw2_buf.clear();
                sub.active = if sub.has_current { 2 } else { 1 };
            }
            return;
        }

        self.session_password = if pw_buf.is_empty() { None } else { Some(pw_buf) };
        self.dirty = true;
        if let SaveState::FileProps { password_sub, .. } = &mut self.save_state {
            *password_sub = None;
        }
    }

    // ── View Manager ──────────────────────────────────────────────────────────

    pub fn open_view_mgr(&mut self) {
        self.mode       = Mode::Normal;
        self.vmgr_state = ViewMgrState { cursor: self.view_order_idx, mode: ViewMgrMode::Normal };
        self.screen     = AppScreen::ViewMgr;
    }

    pub fn close_view_mgr(&mut self) {
        self.vmgr_state.mode = ViewMgrMode::Normal;
        self.screen = AppScreen::View;
    }

    pub fn vmgr_cursor_up(&mut self) {
        if self.vmgr_state.cursor > 0 { self.vmgr_state.cursor -= 1; }
    }

    pub fn vmgr_cursor_down(&mut self) {
        let count = 1 + self.inactive_views.len();
        if self.vmgr_state.cursor + 1 < count { self.vmgr_state.cursor += 1; }
    }
    pub fn vmgr_cursor_pgup(&mut self) {
        let page = self.list_view.rows();
        self.vmgr_state.cursor = self.vmgr_state.cursor.saturating_sub(page);
    }
    pub fn vmgr_cursor_pgdn(&mut self) {
        let page = self.list_view.rows();
        let count = 1 + self.inactive_views.len();
        if count > 0 { self.vmgr_state.cursor = (self.vmgr_state.cursor + page).min(count - 1); }
    }
    /// gg, Ctrl+Home -- the first view.
    pub fn vmgr_cursor_home(&mut self) {
        self.vmgr_state.cursor = 0;
    }
    /// G, Ctrl+End -- the last view.
    pub fn vmgr_cursor_end(&mut self) {
        let count = 1 + self.inactive_views.len();
        self.vmgr_state.cursor = count - 1;
    }

    /// The first and last views on screen, for H/M/L. These three shared the
    /// list-absolute home/end until this commit, which made H and L twins of
    /// gg and G and left no way to say "the row at the top of the popup".
    fn vmgr_window(&self) -> (usize, usize) {
        let count = 1 + self.inactive_views.len();
        let off   = self.list_view.offset();
        let rows  = self.list_view.rows();
        (off.min(count - 1), (off + rows - 1).min(count - 1))
    }
    pub fn vmgr_cursor_screen_top(&mut self) {
        self.vmgr_state.cursor = self.vmgr_window().0;
    }
    pub fn vmgr_cursor_screen_mid(&mut self) {
        let (top, bot) = self.vmgr_window();
        self.vmgr_state.cursor = (top + bot) / 2;
    }
    pub fn vmgr_cursor_screen_bot(&mut self) {
        self.vmgr_state.cursor = self.vmgr_window().1;
    }

    pub fn vmgr_move_up(&mut self) {
        self.push_undo();
        let p   = self.vmgr_state.cursor;
        let voi = self.view_order_idx;
        if p == 0 { return; }
        if p == voi {
            // Active view moves up — just shift the boundary
            self.view_order_idx -= 1;
        } else if p == voi + 1 {
            // View right after active swaps with active — active shifts down
            self.view_order_idx += 1;
        } else if p < voi {
            // Both p and p-1 are before active → swap inactive[p-1] and inactive[p]
            self.inactive_views.swap(p - 1, p);
        } else {
            // Both p and p-1 are after active (p > voi+1) → swap inactive[p-2] and inactive[p-1]
            self.inactive_views.swap(p - 2, p - 1);
        }
        self.vmgr_state.cursor -= 1;
    }

    pub fn vmgr_move_down(&mut self) {
        self.push_undo();
        let p     = self.vmgr_state.cursor;
        let voi   = self.view_order_idx;
        let count = 1 + self.inactive_views.len();
        if p + 1 >= count { return; }
        if p == voi {
            // Active view moves down — shift boundary
            self.view_order_idx += 1;
        } else if p + 1 == voi {
            // View right before active swaps with active — active shifts up
            self.view_order_idx -= 1;
        } else if p < voi {
            // Both p and p+1 before active → swap inactive[p] and inactive[p+1]
            self.inactive_views.swap(p, p + 1);
        } else {
            // Both p and p+1 after active (p > voi) → swap inactive[p-1] and inactive[p]
            self.inactive_views.swap(p - 1, p);
        }
        self.vmgr_state.cursor += 1;
    }

    pub fn vmgr_select(&mut self) {
        let idx = self.vmgr_state.cursor;
        self.switch_to_view_at(idx);
        self.close_view_mgr();
    }

    /// Cycle to the next view in display order (wraps around).
    pub fn cycle_view_next(&mut self) {
        let count = 1 + self.inactive_views.len();
        if count <= 1 { return; }
        let new_idx = (self.view_order_idx + 1) % count;
        self.switch_to_view_at(new_idx);
    }

    /// Cycle to the previous view in display order (wraps around).
    pub fn cycle_view_prev(&mut self) {
        let count = 1 + self.inactive_views.len();
        if count <= 1 { return; }
        let new_idx = (self.view_order_idx + count - 1) % count;
        self.switch_to_view_at(new_idx);
    }

    fn switch_to_view_at(&mut self, idx: usize) {
        self.sync_cursor_to_view();
        let voi = self.view_order_idx;
        if idx != voi {
            let inact_from = Self::vmgr_inact_idx(idx, voi);
            let new_view   = self.inactive_views.remove(inact_from);
            let old_view   = std::mem::replace(&mut self.view, new_view);
            let insert_at  = if inact_from < voi { voi - 1 } else { voi };
            self.inactive_views.insert(insert_at, old_view);
            self.view_order_idx = idx;
        }
        self.restore_cursor_from_view();
        self.mode     = Mode::Normal;
        self.col_mode = ColMode::Normal;
        self.sec_mode = SectionMode::Normal;
    }

    /// Write the current cursor position into the active view's saved-cursor fields.
    /// Does not mark dirty — cursor position is saved opportunistically.
    fn sync_cursor_to_view(&mut self) {
        match self.cursor {
            CursorPos::SectionHead(s) => {
                self.view.cursor_section = s;
                self.view.cursor_item    = None;
            }
            CursorPos::Item { section, item } => {
                self.view.cursor_section = section;
                self.view.cursor_item    = Some(item);
            }
        }
        self.view.cursor_col = self.col_cursor;
    }

    /// Restore cursor from the active view's saved-cursor fields, clamping to valid bounds.
    fn restore_cursor_from_view(&mut self) {
        let n_sections = self.view.sections.len();
        let sec = self.view.cursor_section.min(n_sections.saturating_sub(1));
        let saved_item = self.view.cursor_item;
        self.cursor = match saved_item {
            None => CursorPos::SectionHead(sec),
            Some(item) => {
                let n_vis = visible_item_indices(&self.items, &self.view, sec, &self.categories).len();
                if n_vis == 0 {
                    CursorPos::SectionHead(sec)
                } else {
                    CursorPos::Item { section: sec, item: item.min(n_vis.saturating_sub(1)) }
                }
            }
        };
        let cc = self.view.cursor_col;
        self.set_col_cursor(cc);
    }

    /// Map an ordered display index to an `inactive_views` index.
    /// Panics if `ordered_idx == view_order_idx` (that's `self.view`, not inactive).
    fn vmgr_inact_idx(ordered_idx: usize, voi: usize) -> usize {
        if ordered_idx < voi { ordered_idx } else { ordered_idx - 1 }
    }

    fn vmgr_view_name_at_cursor(&self) -> &str {
        let c = self.vmgr_state.cursor;
        let voi = self.view_order_idx;
        if c == voi {
            &self.view.name
        } else {
            self.inactive_views
                .get(Self::vmgr_inact_idx(c, voi))
                .map(|v| v.name.as_str())
                .unwrap_or("")
        }
    }

    fn vmgr_set_view_name_at_cursor(&mut self, name: String) {
        let c   = self.vmgr_state.cursor;
        let voi = self.view_order_idx;
        if c == voi {
            self.view.name = name;
        } else if let Some(v) = self.inactive_views.get_mut(Self::vmgr_inact_idx(c, voi)) {
            v.name = name;
        }
    }

    // ── Rename (F2 — inline) ─────────────────────────────────────────────────

    pub fn vmgr_begin_rename(&mut self) {
        let name = self.vmgr_view_name_at_cursor().to_string();
        self.vmgr_state.mode = ViewMgrMode::Rename { buffer: name, cursor: 0 };
    }

    pub fn vmgr_rename_confirm(&mut self) {
        if let ViewMgrMode::Rename { buffer, .. } = &self.vmgr_state.mode {
            let name = buffer.trim().to_string();
            if !name.is_empty() {
                self.push_undo();
                self.vmgr_set_view_name_at_cursor(name);
            }
        }
        self.vmgr_state.mode = ViewMgrMode::Normal;
    }

    pub fn vmgr_rename_cancel(&mut self) {
        self.vmgr_state.mode = ViewMgrMode::Normal;
    }

    // ── Props (F6 — dialog) ───────────────────────────────────────────────────

    fn vmgr_view_ref(&self) -> &View {
        let c = self.vmgr_state.cursor;
        let voi = self.view_order_idx;
        if c == voi { &self.view }
        else { self.inactive_views.get(Self::vmgr_inact_idx(c, voi)).unwrap_or(&self.view) }
    }

    /// Copy the view under the cursor, putting the copy straight after it.
    ///
    /// The copy is inactive whichever view was copied -- duplicating the one on
    /// screen does not switch to the duplicate -- so it always goes into
    /// `inactive_views`, and the arithmetic is which slot of that list lands on
    /// the ordered position just after the cursor.  Below the active view the
    /// two indexes agree and the active view shifts right by one; at or above
    /// it the ordered position is one ahead of the inactive one, so the slot is
    /// the cursor's own and the active view does not move.
    pub fn vmgr_duplicate(&mut self) {
        if !matches!(self.vmgr_state.mode, ViewMgrMode::Normal) { return; }
        self.push_undo();
        let idx = self.vmgr_state.cursor;
        let voi = self.view_order_idx;
        let mut copy = self.vmgr_view_ref().clone();
        copy.id   = self.alloc_id();
        copy.name = format!("{} copy", copy.name);
        if idx < voi {
            self.inactive_views.insert(idx + 1, copy);
            self.view_order_idx += 1;
        } else {
            self.inactive_views.insert(idx, copy);
        }
        self.vmgr_state.cursor = idx + 1;
    }

    pub fn vmgr_begin_props(&mut self) {
        let v = self.vmgr_view_ref();
        let name_buf             = v.name.clone();
        let hide_empty_sections  = v.hide_empty_sections;
        let hide_done_items      = v.hide_done_items;
        let hide_dependent_items = v.hide_dependent_items;
        let hide_inherited_items = v.hide_inherited_items;
        let hide_column_heads    = v.hide_column_heads;
        let section_separators   = v.section_separators;
        let number_items         = v.number_items;
        let sec_sort_method      = v.section_sort_method;
        let sec_sort_order       = v.section_sort_order;
        let name_cur = name_buf.chars().count();
        self.vmgr_state.mode = ViewMgrMode::Props {
            is_new: false,
            name_buf, name_cur, name_scroll: 0,
            name_editing: false,
            sec_cursor:   0, sec_return_field: None, filter_return_field: None,
            sort_state:   SortState::Closed,
            sec_sort_method, sec_sort_order, sec_sort_picker: None,
            sec_add_picker: None,
            filter_state: FilterState::Closed, filter_scroll: 0, filter_cursor: 0,
            hide_empty_sections, hide_done_items, hide_dependent_items,
            hide_inherited_items, hide_column_heads, section_separators, number_items,
            active_field: ViewPropsField::Name,
            sec_scroll:   0,
            view_stats_open: false,
        };
    }

    /// Open View Properties for the active (current) view — used by menu.
    pub fn open_view_props(&mut self) {
        self.vmgr_state.cursor = self.view_order_idx;
        self.vmgr_begin_props();
    }

    pub fn vmgr_props_name_begin_edit(&mut self) {
        if let ViewMgrMode::Props { active_field: ViewPropsField::Name, name_editing, name_cur, name_scroll, .. }
            = &mut self.vmgr_state.mode
        {
            *name_editing = true;
            *name_cur = 0;
            *name_scroll = 0;
        }
    }

    pub fn vmgr_props_field_right(&mut self) {
        if let ViewMgrMode::Props { active_field, name_editing, sec_return_field, filter_return_field, .. } = &mut self.vmgr_state.mode {
            *name_editing = false;
            match *active_field {
                // All left-column fields from Name down to HideColumnHeads jump to Sections
                ViewPropsField::Name               |
                ViewPropsField::ItemSorting        |
                ViewPropsField::SectionSorting     |
                ViewPropsField::SectionSortOrder   |
                ViewPropsField::HideEmptySections  |
                ViewPropsField::HideDoneItems      |
                ViewPropsField::HideDependentItems |
                ViewPropsField::HideInheritedItems |
                ViewPropsField::HideColumnHeads    => {
                    *sec_return_field = Some(*active_field);
                    *active_field = ViewPropsField::Sections;
                }
                // Sections (right col): nothing further right → exit to left below, clear memory
                ViewPropsField::Sections => {
                    *sec_return_field = None;
                    *active_field = ViewPropsField::HideColumnHeads;
                }
                // SectionSeparators/NumberItems pair: right cycles down, filter reachable from HideColumnHeads
                ViewPropsField::SectionSeparators  => { *active_field = ViewPropsField::NumberItems; }
                ViewPropsField::NumberItems => {
                    *filter_return_field = Some(ViewPropsField::NumberItems);
                    *active_field = ViewPropsField::Filter;
                }
                // Filter (right col): jump to next left field below
                ViewPropsField::Filter         => { *active_field = ViewPropsField::ViewStatistics; }
                ViewPropsField::ViewStatistics => {
                    *filter_return_field = Some(ViewPropsField::ViewStatistics);
                    *active_field = ViewPropsField::Filter;
                }
                ViewPropsField::ViewProtection => { *active_field = ViewPropsField::Name; }
            }
        }
    }

    pub fn vmgr_props_field_left(&mut self) {
        if let ViewMgrMode::Props { active_field, name_editing, sec_sort_method, sec_return_field, filter_return_field, .. } = &mut self.vmgr_state.mode {
            *name_editing = false;
            if *active_field == ViewPropsField::Sections {
                // Return to the field we came from (set by RIGHT), or fall back to Name
                *active_field = sec_return_field.take().unwrap_or(ViewPropsField::Name);
            } else if *active_field == ViewPropsField::Filter {
                // Return to the field we came from (set by RIGHT), or fall back via prev()
                *active_field = filter_return_field.take().unwrap_or(ViewPropsField::NumberItems);
            } else if *active_field == ViewPropsField::NumberItems {
                *active_field = ViewPropsField::SectionSeparators;
            } else {
                // Already on left column → go to previous field
                let mut prev = active_field.prev();
                if prev == ViewPropsField::SectionSortOrder && *sec_sort_method == SectionSortMethod::None {
                    prev = prev.prev();
                }
                *active_field = prev;
            }
        }
    }

    pub fn vmgr_props_field_next(&mut self) {
        if let ViewMgrMode::Props { active_field, name_editing, sec_sort_method, sec_return_field, filter_return_field, .. } = &mut self.vmgr_state.mode {
            *name_editing = false;
            if *active_field == ViewPropsField::Sections { *sec_return_field = None; }
            if *active_field == ViewPropsField::Filter   { *filter_return_field = None; }
            let mut next = active_field.next();
            if next == ViewPropsField::SectionSortOrder && *sec_sort_method == SectionSortMethod::None {
                next = next.next();
            }
            *active_field = next;
        }
    }

    pub fn vmgr_props_field_prev(&mut self) {
        if let ViewMgrMode::Props { active_field, name_editing, sec_sort_method, sec_return_field, filter_return_field, .. } = &mut self.vmgr_state.mode {
            *name_editing = false;
            if *active_field == ViewPropsField::Sections { *sec_return_field = None; }
            if *active_field == ViewPropsField::Filter   { *filter_return_field = None; }
            let mut prev = active_field.prev();
            if prev == ViewPropsField::SectionSortOrder && *sec_sort_method == SectionSortMethod::None {
                prev = prev.prev();
            }
            *active_field = prev;
        }
    }

    pub fn vmgr_props_field_next_left(&mut self) {
        if let ViewMgrMode::Props { active_field, name_editing, sec_sort_method, .. } = &mut self.vmgr_state.mode {
            *name_editing = false;
            let mut next = active_field.next_left();
            if next == ViewPropsField::SectionSortOrder && *sec_sort_method == SectionSortMethod::None {
                next = next.next_left();
            }
            *active_field = next;
        }
    }

    pub fn vmgr_props_field_prev_left(&mut self) {
        if let ViewMgrMode::Props { active_field, name_editing, sec_sort_method, .. } = &mut self.vmgr_state.mode {
            *name_editing = false;
            let mut prev = active_field.prev_left();
            if prev == ViewPropsField::SectionSortOrder && *sec_sort_method == SectionSortMethod::None {
                prev = prev.prev_left();
            }
            *active_field = prev;
        }
    }

    pub fn vmgr_props_toggle(&mut self) {
        if let ViewMgrMode::Props { active_field, hide_empty_sections, hide_done_items,
            hide_dependent_items, hide_inherited_items, hide_column_heads,
            section_separators, number_items, .. } = &mut self.vmgr_state.mode
        {
            match active_field {
                ViewPropsField::HideEmptySections  => *hide_empty_sections  = !*hide_empty_sections,
                ViewPropsField::HideDoneItems      => *hide_done_items      = !*hide_done_items,
                ViewPropsField::HideDependentItems => *hide_dependent_items = !*hide_dependent_items,
                ViewPropsField::HideInheritedItems => *hide_inherited_items = !*hide_inherited_items,
                ViewPropsField::HideColumnHeads    => *hide_column_heads    = !*hide_column_heads,
                ViewPropsField::SectionSeparators  => *section_separators   = !*section_separators,
                ViewPropsField::NumberItems        => *number_items         = !*number_items,
                _ => {}
            }
        }
    }

    pub fn vmgr_props_confirm(&mut self) {
        let idx = self.vmgr_state.cursor;
        let (name, hes, hdi, hdep, hii, hch, ss, ni, ssm, sso, is_new) = match &self.vmgr_state.mode {
            ViewMgrMode::Props {
                name_buf, hide_empty_sections, hide_done_items, hide_dependent_items,
                hide_inherited_items, hide_column_heads, section_separators, number_items,
                sec_sort_method, sec_sort_order, is_new, ..
            } => (
                name_buf.trim().to_string(),
                *hide_empty_sections, *hide_done_items, *hide_dependent_items,
                *hide_inherited_items, *hide_column_heads, *section_separators, *number_items,
                *sec_sort_method, *sec_sort_order, *is_new,
            ),
            _ => return,
        };
        if name.is_empty() { return; }

        if is_new {
            let voi = self.view_order_idx;
            let ii  = Self::vmgr_inact_idx(idx, voi);
            // Require at least one section before confirming.
            let has_secs = self.inactive_views.get(ii)
                .map(|v| !v.sections.is_empty() || !v.sec_subs.is_empty() || !v.sec_all.is_empty())
                .unwrap_or(false);
            if !has_secs { return; }
            // Remove draft temporarily to snapshot the pre-create state.
            let mut draft = self.inactive_views.remove(ii);
            self.push_undo(); // captures state without draft
            // Apply properties to the draft.
            draft.name                = name;
            draft.hide_empty_sections  = hes;
            draft.hide_done_items      = hdi;
            draft.hide_dependent_items = hdep;
            draft.hide_inherited_items = hii;
            draft.hide_column_heads    = hch;
            draft.section_sort_method  = ssm;
            draft.section_sort_order   = sso;
            draft.section_separators   = ss;
            draft.number_items         = ni;
            sort_view_sections(&mut draft, &self.categories);
            // Re-insert draft and switch to it.
            self.inactive_views.insert(ii, draft);
            self.vmgr_state.mode = ViewMgrMode::Normal;
            self.switch_to_view_at(idx);
            self.close_view_mgr();
            return;
        }

        self.push_undo();
        self.vmgr_state.mode = ViewMgrMode::Normal;
        let voi  = self.view_order_idx;
        let cats = self.categories.clone();   // sort_view_sections needs it alongside &mut view
        let view = if idx == voi { &mut self.view }
                   else { match self.inactive_views.get_mut(Self::vmgr_inact_idx(idx, voi)) { Some(v) => v, None => return } };
        view.name                = name;
        view.hide_empty_sections  = hes;
        view.hide_done_items      = hdi;
        view.hide_dependent_items = hdep;
        view.hide_inherited_items = hii;
        view.hide_column_heads    = hch;
        view.section_separators   = ss;
        view.number_items         = ni;
        view.section_sort_method  = ssm;
        view.section_sort_order   = sso;
        // Apply section sort in place, then follow the cursor's section by ID.
        sort_view_sections(view, &cats);
        if ssm != SectionSortMethod::None && idx == voi {
            self.resort_sections();
            self.mode = Mode::Normal;
        }
    }

    pub fn vmgr_props_cancel(&mut self) {
        if matches!(&self.vmgr_state.mode, ViewMgrMode::Props { is_new: true, .. }) {
            let c   = self.vmgr_state.cursor;
            let voi = self.view_order_idx;
            if c != voi {
                let ii = Self::vmgr_inact_idx(c, voi);
                if ii < self.inactive_views.len() {
                    self.inactive_views.remove(ii);
                }
            }
        }
        self.vmgr_state.mode = ViewMgrMode::Normal;
    }

    pub fn vmgr_stats_open(&mut self) {
        if let ViewMgrMode::Props { active_field: ViewPropsField::ViewStatistics, view_stats_open, .. }
            = &mut self.vmgr_state.mode
        {
            *view_stats_open = true;
        }
    }

    pub fn vmgr_stats_close(&mut self) {
        if let ViewMgrMode::Props { view_stats_open, .. } = &mut self.vmgr_state.mode {
            *view_stats_open = false;
        }
    }

    pub fn vmgr_props_sec_up(&mut self) {
        if let ViewMgrMode::Props { sec_cursor, sec_scroll, .. } = &mut self.vmgr_state.mode {
            if *sec_cursor > 0 {
                *sec_cursor -= 1;
                if *sec_cursor < *sec_scroll {
                    *sec_scroll = *sec_cursor;
                }
            }
        }
    }

    pub fn vmgr_props_sec_down(&mut self) {
        let v_idx = self.vmgr_state.cursor;
        let voi   = self.view_order_idx;
        let sec_count = if v_idx == voi { self.view.sections.len() }
                        else { self.inactive_views.get(Self::vmgr_inact_idx(v_idx, voi)).map(|v| v.sections.len()).unwrap_or(0) };
        if let ViewMgrMode::Props { sec_cursor, sec_scroll, .. } = &mut self.vmgr_state.mode {
            if *sec_cursor + 1 < sec_count {
                *sec_cursor += 1;
                if *sec_cursor >= *sec_scroll + 6 {
                    *sec_scroll = sec_cursor.saturating_sub(5);
                }
            }
        }
    }

    pub fn vmgr_props_sec_move_up(&mut self) {
        let v_idx = self.vmgr_state.cursor;
        let voi   = self.view_order_idx;
        let sec_cursor = match &self.vmgr_state.mode {
            ViewMgrMode::Props { sec_cursor, active_field: ViewPropsField::Sections, .. } => *sec_cursor,
            _ => return,
        };
        if sec_cursor == 0 { return; }
        let sections = if v_idx == voi { &mut self.view.sections }
                       else if let Some(v) = self.inactive_views.get_mut(Self::vmgr_inact_idx(v_idx, voi)) { &mut v.sections }
                       else { return };
        sections.swap(sec_cursor, sec_cursor - 1);
        if let ViewMgrMode::Props { sec_cursor: sc, sec_scroll, .. } = &mut self.vmgr_state.mode {
            *sc -= 1;
            if *sc < *sec_scroll { *sec_scroll = *sc; }
        }
        if self.file_path.is_some() { self.dirty = true; }
    }

    pub fn vmgr_props_sec_move_down(&mut self) {
        let v_idx = self.vmgr_state.cursor;
        let voi   = self.view_order_idx;
        let sec_cursor = match &self.vmgr_state.mode {
            ViewMgrMode::Props { sec_cursor, active_field: ViewPropsField::Sections, .. } => *sec_cursor,
            _ => return,
        };
        let sections = if v_idx == voi { &mut self.view.sections }
                       else if let Some(v) = self.inactive_views.get_mut(Self::vmgr_inact_idx(v_idx, voi)) { &mut v.sections }
                       else { return };
        if sec_cursor + 1 >= sections.len() { return; }
        sections.swap(sec_cursor, sec_cursor + 1);
        if let ViewMgrMode::Props { sec_cursor: sc, sec_scroll, .. } = &mut self.vmgr_state.mode {
            *sc += 1;
            if *sc >= *sec_scroll + 6 { *sec_scroll = sc.saturating_sub(5); }
        }
        if self.file_path.is_some() { self.dirty = true; }
    }

    // ── Section Add picker (F3 on Sections field) ────────────────────────────

    pub fn vmgr_sec_pick_open(&mut self) {
        let sec_cursor = match &self.vmgr_state.mode {
            ViewMgrMode::Props { sec_cursor, active_field: ViewPropsField::Sections, .. } => *sec_cursor,
            _ => return,
        };
        let v_idx = self.vmgr_state.cursor;
        let voi   = self.view_order_idx;
        let view_ref = if v_idx == voi { &self.view }
                       else { match self.inactive_views.get(Self::vmgr_inact_idx(v_idx, voi)) {
                           Some(v) => v, None => return,
                       }};
        // Land on the category the Sections list cursor is sitting on.
        let (cursor, scroll) = sec_picker_start(
            &flatten_cats(&self.categories), &view_ref.sections, sec_cursor);
        if let ViewMgrMode::Props { sec_add_picker, .. } = &mut self.vmgr_state.mode {
            *sec_add_picker = Some((cursor, scroll));
        }
    }

    pub fn vmgr_sec_pick_up(&mut self) {
        if let ViewMgrMode::Props { sec_add_picker: Some((cursor, scroll)), .. } = &mut self.vmgr_state.mode {
            if *cursor > 0 {
                *cursor -= 1;
                if *cursor < *scroll { *scroll = *cursor; }
            }
        }
    }

    pub fn vmgr_sec_pick_down(&mut self) {
        let cats_len = flatten_cats(&self.categories).len();
        let max = cats_len.saturating_sub(1);
        let vis = self.list_view.rows();
        if let ViewMgrMode::Props { sec_add_picker: Some((cursor, scroll)), .. } = &mut self.vmgr_state.mode {
            if *cursor < max {
                *cursor += 1;
                if *cursor >= *scroll + vis { *scroll = *cursor + 1 - vis; }
            }
        }
    }

    pub fn vmgr_sec_pick_pgup(&mut self) {
        let page = self.list_view.rows();
        if let ViewMgrMode::Props { sec_add_picker: Some((cursor, scroll)), .. } = &mut self.vmgr_state.mode {
            *cursor = cursor.saturating_sub(page);
            *scroll = scroll.saturating_sub(page);
        }
    }

    pub fn vmgr_sec_pick_pgdn(&mut self) {
        let page = self.list_view.rows();
        let vis  = page;
        let cats_len = flatten_cats(&self.categories).len();
        let max = cats_len.saturating_sub(1);
        if let ViewMgrMode::Props { sec_add_picker: Some((cursor, scroll)), .. } = &mut self.vmgr_state.mode {
            *cursor = (*cursor + page).min(max);
            if *cursor >= *scroll + vis { *scroll = *cursor + 1 - vis; }
        }
    }

    pub fn vmgr_sec_pick_home(&mut self) {
        if let ViewMgrMode::Props { sec_add_picker: Some((cursor, scroll)), .. } = &mut self.vmgr_state.mode {
            *cursor = 0;
            *scroll = 0;
        }
    }

    pub fn vmgr_sec_pick_end(&mut self) {
        let cats_len = flatten_cats(&self.categories).len();
        let max = cats_len.saturating_sub(1);
        let vis = self.list_view.rows();
        if let ViewMgrMode::Props { sec_add_picker: Some((cursor, scroll)), .. } = &mut self.vmgr_state.mode {
            *cursor = max;
            *scroll = max.saturating_sub(vis.saturating_sub(1));
        }
    }

    pub fn vmgr_sec_pick_screen_top(&mut self) {
        let n = flatten_cats(&self.categories).len();
        if n == 0 { return; }
        let visible = self.list_view.rows();
        if let ViewMgrMode::Props { sec_add_picker: Some((cursor, scroll)), .. } = &mut self.vmgr_state.mode {
            let start = stored_scroll_start(*scroll, *cursor, visible);
            *cursor = start;
            *scroll = start;
        }
    }

    pub fn vmgr_sec_pick_screen_mid(&mut self) {
        let n = flatten_cats(&self.categories).len();
        if n == 0 { return; }
        let visible = self.list_view.rows();
        if let ViewMgrMode::Props { sec_add_picker: Some((cursor, scroll)), .. } = &mut self.vmgr_state.mode {
            let start = stored_scroll_start(*scroll, *cursor, visible);
            *cursor = (start + visible / 2).min(n - 1);
        }
    }

    pub fn vmgr_sec_pick_screen_bot(&mut self) {
        let n = flatten_cats(&self.categories).len();
        if n == 0 { return; }
        let visible = self.list_view.rows();
        if let ViewMgrMode::Props { sec_add_picker: Some((cursor, scroll)), .. } = &mut self.vmgr_state.mode {
            let start = stored_scroll_start(*scroll, *cursor, visible);
            *cursor = (start + visible - 1).min(n - 1);
        }
    }

    /// Space: cycle the cursor category through section-inclusion states.
    ///
    /// For leaf categories (no children): Off ↔ On.
    /// For parent categories: Off → On → Subs → All → Off, where:
    ///   On   – manual section for this category (marker `*`)
    ///   Subs – all descendant categories auto-managed as sections (marker `S`)
    ///   All  – self + all descendants auto-managed (marker `A`)
    ///
    /// Categories that are auto-governed by a parent's Subs/All rule cannot be
    /// toggled directly.
    pub fn vmgr_sec_pick_toggle(&mut self) {
        let idx = match &self.vmgr_state.mode {
            ViewMgrMode::Props { sec_add_picker: Some((cursor, _)), .. } => *cursor,
            _ => return,
        };
        let flat = flatten_cats(&self.categories);
        let entry = match flat.get(idx) { Some(e) => e, None => return };
        let cat_id   = entry.id;
        let cat_name = entry.name.clone();

        let has_children = find_cat_in_tree(&self.categories, cat_id)
            .map(|c| !c.children.is_empty())
            .unwrap_or(false);

        let v_idx = self.vmgr_state.cursor;
        let voi   = self.view_order_idx;

        // Phase 1: determine current state and whether this cat is governed.
        // State: 0=Off 1=On 2=Subs 3=All
        let (state, governed) = {
            let vr = if v_idx == voi { &self.view }
                     else { match self.inactive_views.get(Self::vmgr_inact_idx(v_idx, voi)) {
                         Some(v) => v, None => return,
                     }};
            let in_all  = vr.sec_all.contains(&cat_id);
            let in_subs = vr.sec_subs.contains(&cat_id);
            let has_sec = vr.sections.iter().any(|s| s.cat_id == cat_id);
            let st = if in_all { 3 } else if in_subs { 2 } else if has_sec { 1 } else { 0 };
            // Governed = wanted by a parent rule, but not itself a rule source.
            let wanted = dynamic_wanted_ids(&vr.sec_subs, &vr.sec_all, &self.categories);
            let gov = wanted.contains(&cat_id) && !in_all && !in_subs;
            (st, gov)
        };

        if governed { return; }

        // Phase 2: allocate id only when adding a manual section (Off → On).
        let new_sec_id = if state == 0 { Some(self.alloc_id()) } else { None };

        // Phase 3: mutate.
        {
            let view = if v_idx == voi { &mut self.view }
                       else { match self.inactive_views.get_mut(Self::vmgr_inact_idx(v_idx, voi)) {
                           Some(v) => v, None => return,
                       }};
            match state {
                0 => {
                    // Off → On: add manual section.
                    if let Some(id) = new_sec_id {
                        view.sections.push(Section {
                            id, name: cat_name, cat_id, auto: false,
                            sort_new:         SortNewItems::OnLeavingSection,
                            primary_on:       SortOn::None,   primary_order:   SortOrder::Ascending,  primary_na:   SortNa::Bottom,
                            primary_cat_id:   None,           primary_seq:     SortSeq::CategoryHierarchy,
                            secondary_on:     SortOn::None,   secondary_order: SortOrder::Ascending,  secondary_na: SortNa::Bottom,
                            secondary_cat_id: None,           secondary_seq:   SortSeq::CategoryHierarchy,
                            filter:           vec![], date_filter: None,
                            columns:          vec![], left_count: 0,
                        });
                    }
                }
                1 if has_children => {
                    // On → Subs: remove manual section, start tracking all descendants.
                    view.sections.retain(|s| s.cat_id != cat_id);
                    view.sec_subs.push(cat_id);
                }
                1 => {
                    // On → Off (leaf): remove section.
                    view.sections.retain(|s| s.cat_id != cat_id);
                }
                2 => {
                    // Subs → All: include self as well.
                    view.sec_subs.retain(|&id| id != cat_id);
                    view.sec_all.push(cat_id);
                }
                _ => {
                    // All → Off: remove dynamic tracking entirely.
                    view.sec_all.retain(|&id| id != cat_id);
                }
            }
        }

        // Sync auto sections for any state that touches sec_subs/sec_all.
        self.sync_dynamic_sections();
    }

    /// Enter: close the picker, accepting whatever toggles were made.
    pub fn vmgr_sec_pick_confirm(&mut self) {
        self.vmgr_sec_pick_close();
    }

    pub fn vmgr_sec_pick_cancel(&mut self) {
        self.vmgr_sec_pick_close();
    }

    /// Toggles apply as they are made, so the Sections list may have shrunk while
    /// the picker was open; pull its cursor back inside on the way out.
    fn vmgr_sec_pick_close(&mut self) {
        let count = self.vmgr_sec_count();
        if let ViewMgrMode::Props { sec_add_picker, sec_cursor, sec_scroll, .. } = &mut self.vmgr_state.mode {
            *sec_add_picker = None;
            clamp_list_cursor(sec_cursor, sec_scroll, count, SEC_VIS);
        }
    }

    /// Number of sections on the view being edited.
    fn vmgr_sec_count(&self) -> usize {
        let v_idx = self.vmgr_state.cursor;
        let voi   = self.view_order_idx;
        if v_idx == voi { self.view.sections.len() }
        else { self.inactive_views.get(Self::vmgr_inact_idx(v_idx, voi))
                   .map(|v| v.sections.len()).unwrap_or(0) }
    }

    // ── Section Sort picker ───────────────────────────────────────────────────

    pub fn vmgr_sec_sort_cycle(&mut self) {
        if let ViewMgrMode::Props { active_field: ViewPropsField::SectionSorting, sec_sort_method, .. }
            = &mut self.vmgr_state.mode
        {
            let pos = SectionSortMethod::ALL.iter().position(|m| m == sec_sort_method).unwrap_or(0);
            *sec_sort_method = SectionSortMethod::ALL[(pos + 1) % SectionSortMethod::ALL.len()];
        }
    }

    pub fn vmgr_sec_order_cycle(&mut self) {
        if let ViewMgrMode::Props { active_field: ViewPropsField::SectionSortOrder, sec_sort_order, .. }
            = &mut self.vmgr_state.mode
        {
            *sec_sort_order = match *sec_sort_order {
                SortOrder::Ascending  => SortOrder::Descending,
                SortOrder::Descending => SortOrder::Ascending,
            };
        }
    }

    pub fn vmgr_sec_sort_open_picker(&mut self) {
        if let ViewMgrMode::Props { active_field, sec_sort_method, sec_sort_order, sec_sort_picker, .. }
            = &mut self.vmgr_state.mode
        {
            match *active_field {
                ViewPropsField::SectionSorting => {
                    let pos = SectionSortMethod::ALL.iter().position(|m| m == sec_sort_method).unwrap_or(0);
                    *sec_sort_picker = Some((SecSortTarget::Method, pos));
                }
                ViewPropsField::SectionSortOrder => {
                    let pos = SortOrder::ALL.iter().position(|o| o == sec_sort_order).unwrap_or(0);
                    *sec_sort_picker = Some((SecSortTarget::Order, pos));
                }
                _ => {}
            }
        }
    }

    pub fn vmgr_sec_sort_picker_up(&mut self) {
        if let ViewMgrMode::Props { sec_sort_picker: Some((_, cursor)), .. } = &mut self.vmgr_state.mode {
            if *cursor > 0 { *cursor -= 1; }
        }
    }

    pub fn vmgr_sec_sort_picker_down(&mut self) {
        if let ViewMgrMode::Props { sec_sort_picker: Some((target, cursor)), .. } = &mut self.vmgr_state.mode {
            let len = match target {
                SecSortTarget::Method => SectionSortMethod::ALL.len(),
                SecSortTarget::Order  => SortOrder::ALL.len(),
            };
            if *cursor + 1 < len { *cursor += 1; }
        }
    }

    pub fn vmgr_sec_sort_picker_confirm(&mut self) {
        if let ViewMgrMode::Props { sec_sort_picker, sec_sort_method, sec_sort_order, active_field, .. }
            = &mut self.vmgr_state.mode
        {
            if let Some((target, cursor)) = sec_sort_picker.take() {
                match target {
                    SecSortTarget::Method => {
                        *sec_sort_method = SectionSortMethod::ALL[cursor.min(SectionSortMethod::ALL.len() - 1)];
                        // If method becomes None, move active_field back to SectionSorting
                        if *sec_sort_method == SectionSortMethod::None
                            && *active_field == ViewPropsField::SectionSortOrder
                        {
                            *active_field = ViewPropsField::SectionSorting;
                        }
                    }
                    SecSortTarget::Order => {
                        *sec_sort_order = SortOrder::ALL[cursor.min(SortOrder::ALL.len() - 1)];
                    }
                }
            }
        }
    }

    pub fn vmgr_sec_sort_picker_cancel(&mut self) {
        if let ViewMgrMode::Props { sec_sort_picker, .. } = &mut self.vmgr_state.mode {
            *sec_sort_picker = None;
        }
    }

    // ── Item Sorting sub-dialog (applies to all sections) ─────────────────────

    pub fn vmgr_open_item_sort(&mut self) {
        let v_idx = self.vmgr_state.cursor;
        let voi   = self.view_order_idx;
        let view_ref = if v_idx == voi { &self.view }
                       else { self.inactive_views.get(Self::vmgr_inact_idx(v_idx, voi)).unwrap_or(&self.view) };
        let (sn, po, poor, pna, pcid, pseq, so, soor, sna, scid, sseq) = (
            view_ref.sort_new,
            view_ref.sort_primary_on,   view_ref.sort_primary_order,   view_ref.sort_primary_na,
            view_ref.sort_primary_cat_id, view_ref.sort_primary_seq,
            view_ref.sort_secondary_on, view_ref.sort_secondary_order, view_ref.sort_secondary_na,
            view_ref.sort_secondary_cat_id, view_ref.sort_secondary_seq,
        );
        if let ViewMgrMode::Props { active_field: ViewPropsField::ItemSorting, ref mut sort_state, .. }
            = self.vmgr_state.mode
        {
            *sort_state = SortState::Dialog {
                sort_new:         sn,
                primary_on:       po,   primary_order:    poor,  primary_na:    pna,
                primary_cat_id:   pcid, primary_seq:      pseq,
                secondary_on:     so,   secondary_order:  soor,  secondary_na:  sna,
                secondary_cat_id: scid, secondary_seq:    sseq,
                active_field:     SortField::SortNewItems,
                picker:           None,
            };
        }
    }

    pub fn vmgr_sort_tab(&mut self) {
        if let ViewMgrMode::Props {
            sort_state: SortState::Dialog { active_field, primary_on, primary_cat_id, secondary_on, secondary_cat_id, .. }, ..
        } = &mut self.vmgr_state.mode {
            let fields = sort_visible_fields(*primary_on, *primary_cat_id, *secondary_on, *secondary_cat_id, &self.categories);
            let pos = fields.iter().position(|f| f == active_field).unwrap_or(0);
            *active_field = fields[(pos + 1) % fields.len()];
        }
    }

    pub fn vmgr_sort_tab_back(&mut self) {
        if let ViewMgrMode::Props {
            sort_state: SortState::Dialog { active_field, primary_on, primary_cat_id, secondary_on, secondary_cat_id, .. }, ..
        } = &mut self.vmgr_state.mode {
            let fields = sort_visible_fields(*primary_on, *primary_cat_id, *secondary_on, *secondary_cat_id, &self.categories);
            let pos = fields.iter().position(|f| f == active_field).unwrap_or(0);
            *active_field = if pos == 0 { *fields.last().unwrap_or(&SortField::SortNewItems) } else { fields[pos - 1] };
        }
    }

    pub fn vmgr_sort_confirm(&mut self) {
        self.push_undo();
        let v_idx = self.vmgr_state.cursor;
        let vals = match &self.vmgr_state.mode {
            ViewMgrMode::Props { sort_state: SortState::Dialog {
                sort_new, primary_on, primary_order, primary_na, primary_cat_id, primary_seq,
                secondary_on, secondary_order, secondary_na, secondary_cat_id, secondary_seq, ..
            }, .. } => (*sort_new, *primary_on, *primary_order, *primary_na, *primary_cat_id,
                        *primary_seq, *secondary_on, *secondary_order, *secondary_na,
                        *secondary_cat_id, *secondary_seq),
            _ => return,
        };
        let (sn, po, poor, pna, pcid, pseq, so, soor, sna, scid, sseq) = vals;
        // Apply to view-level sort defaults (sections with their own sort settings are unaffected).
        let voi = self.view_order_idx;
        let view = if v_idx == voi { &mut self.view }
                   else { match self.inactive_views.get_mut(Self::vmgr_inact_idx(v_idx, voi)) { Some(v) => v, None => return } };
        view.sort_new              = sn;
        view.sort_primary_on       = po;   view.sort_primary_order    = poor;  view.sort_primary_na    = pna;
        view.sort_primary_cat_id   = pcid; view.sort_primary_seq      = pseq;
        view.sort_secondary_on     = so;   view.sort_secondary_order  = soor;  view.sort_secondary_na  = sna;
        view.sort_secondary_cat_id = scid; view.sort_secondary_seq    = sseq;
        if let ViewMgrMode::Props { ref mut sort_state, .. } = self.vmgr_state.mode {
            *sort_state = SortState::Closed;
        }
    }

    pub fn vmgr_sort_cancel(&mut self) {
        if let ViewMgrMode::Props { ref mut sort_state, .. } = self.vmgr_state.mode {
            *sort_state = SortState::Closed;
        }
    }

    /// Space on a sort-dialog field: step it to the next of its fixed
    /// options.  The two Category fields are backed by the whole category
    /// tree rather than a short list, so Space opens their picker instead.
    pub fn vmgr_sort_space(&mut self) {
        let is_cat = matches!(&self.vmgr_state.mode,
            ViewMgrMode::Props { sort_state: SortState::Dialog { active_field:
                SortField::PrimaryCategory | SortField::SecondaryCategory, .. }, .. });
        if is_cat { self.vmgr_sort_open_picker(); return; }
        if let ViewMgrMode::Props { sort_state: SortState::Dialog {
                sort_new, primary_on, primary_order, primary_na, primary_seq,
                secondary_on, secondary_order, secondary_na, secondary_seq,
                active_field, .. }, .. } = &mut self.vmgr_state.mode
        {
            match active_field {
                SortField::SortNewItems      => *sort_new        = next_option(&SortNewItems::ALL, *sort_new),
                SortField::PrimaryOn         => *primary_on      = next_option(&SortOn::ALL,       *primary_on),
                SortField::PrimaryOrder      => *primary_order   = next_option(&SortOrder::ALL,    *primary_order),
                SortField::PrimaryNa         => *primary_na      = next_option(&SortNa::ALL,       *primary_na),
                SortField::PrimarySequence   => *primary_seq     = next_option(&SortSeq::ALL,      *primary_seq),
                SortField::SecondaryOn       => *secondary_on    = next_option(&SortOn::ALL,       *secondary_on),
                SortField::SecondaryOrder    => *secondary_order = next_option(&SortOrder::ALL,    *secondary_order),
                SortField::SecondaryNa       => *secondary_na    = next_option(&SortNa::ALL,       *secondary_na),
                SortField::SecondarySequence => *secondary_seq   = next_option(&SortSeq::ALL,      *secondary_seq),
                SortField::PrimaryCategory | SortField::SecondaryCategory => {}
            }
        }
    }

    pub fn vmgr_sort_open_picker(&mut self) {
        let flat_cats = flatten_cats(&self.categories);
        let (target, current_idx) = {
            let ViewMgrMode::Props {
                sort_state: SortState::Dialog {
                    active_field, primary_on, primary_order, primary_na, primary_cat_id, primary_seq,
                    secondary_on, secondary_order, secondary_na, secondary_cat_id, secondary_seq, ..
                }, ..
            } = &self.vmgr_state.mode else { return; };
            match active_field {
                SortField::SortNewItems      => (*active_field, 0),
                SortField::PrimaryOn         => (*active_field, SortOn::ALL.iter().position(|&x| x == *primary_on).unwrap_or(0)),
                SortField::PrimaryOrder      => (*active_field, SortOrder::ALL.iter().position(|&x| x == *primary_order).unwrap_or(0)),
                SortField::PrimaryNa         => (*active_field, SortNa::ALL.iter().position(|&x| x == *primary_na).unwrap_or(0)),
                SortField::PrimaryCategory   => (*active_field, primary_cat_id.and_then(|id| flat_cats.iter().position(|e| e.id == id)).unwrap_or(0)),
                SortField::PrimarySequence   => (*active_field, SortSeq::ALL.iter().position(|&x| x == *primary_seq).unwrap_or(0)),
                SortField::SecondaryOn       => (*active_field, SortOn::ALL.iter().position(|&x| x == *secondary_on).unwrap_or(0)),
                SortField::SecondaryOrder    => (*active_field, SortOrder::ALL.iter().position(|&x| x == *secondary_order).unwrap_or(0)),
                SortField::SecondaryNa       => (*active_field, SortNa::ALL.iter().position(|&x| x == *secondary_na).unwrap_or(0)),
                SortField::SecondaryCategory => (*active_field, secondary_cat_id.and_then(|id| flat_cats.iter().position(|e| e.id == id)).unwrap_or(0)),
                SortField::SecondarySequence => (*active_field, SortSeq::ALL.iter().position(|&x| x == *secondary_seq).unwrap_or(0)),
            }
        };
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.vmgr_state.mode {
            *picker = Some(SortPicker { cursor: current_idx, scroll: 0, target });
        }
    }

    fn vmgr_sort_picker_len(&self) -> usize {
        let flat_len = flatten_cats(&self.categories).len();
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { picker: Some(p), .. }, .. } = &self.vmgr_state.mode {
            match p.target {
                SortField::SortNewItems                                   => SortNewItems::ALL.len(),
                SortField::PrimaryOn | SortField::SecondaryOn             => SortOn::ALL.len(),
                SortField::PrimaryOrder | SortField::SecondaryOrder       => SortOrder::ALL.len(),
                SortField::PrimaryNa | SortField::SecondaryNa             => SortNa::ALL.len(),
                SortField::PrimaryCategory | SortField::SecondaryCategory => flat_len,
                SortField::PrimarySequence | SortField::SecondarySequence => SortSeq::ALL.len(),
            }
        } else { 0 }
    }

    pub fn vmgr_sort_picker_up(&mut self) {
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.vmgr_state.mode {
            if let Some(p) = picker {
                if p.cursor > 0 {
                    p.cursor -= 1;
                    if p.cursor < p.scroll { p.scroll = p.cursor; }
                }
            }
        }
    }
    pub fn vmgr_sort_picker_down(&mut self) {
        let vis = self.list_view.rows();
        let max = self.vmgr_sort_picker_len();
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.vmgr_state.mode {
            if let Some(p) = picker {
                if p.cursor + 1 < max {
                    p.cursor += 1;
                    if p.cursor >= p.scroll + vis { p.scroll = p.cursor + 1 - vis; }
                }
            }
        }
    }
    pub fn vmgr_sort_picker_pgup(&mut self) {
        let n = self.list_view.rows();
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.vmgr_state.mode {
            if let Some(p) = picker {
                p.cursor = p.cursor.saturating_sub(n);
                p.scroll = p.scroll.saturating_sub(n);
            }
        }
    }
    pub fn vmgr_sort_picker_pgdn(&mut self) {
        let n   = self.list_view.rows();
        let vis = n;
        let max = self.vmgr_sort_picker_len();
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.vmgr_state.mode {
            if let Some(p) = picker {
                if max > 0 {
                    p.cursor = (p.cursor + n).min(max - 1);
                    if p.cursor >= p.scroll + vis { p.scroll = p.cursor + 1 - vis; }
                }
            }
        }
    }
    pub fn vmgr_sort_picker_home(&mut self) {
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.vmgr_state.mode {
            if let Some(p) = picker { p.cursor = 0; p.scroll = 0; }
        }
    }
    pub fn vmgr_sort_picker_end(&mut self) {
        let vis = self.list_view.rows();
        let max = self.vmgr_sort_picker_len();
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.vmgr_state.mode {
            if let Some(p) = picker {
                if max > 0 {
                    p.cursor = max - 1;
                    p.scroll = p.cursor.saturating_sub(vis.saturating_sub(1));
                }
            }
        }
    }
    pub fn vmgr_sort_picker_screen_top(&mut self) {
        let vis = self.list_view.rows();
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.vmgr_state.mode {
            if let Some(p) = picker {
                p.cursor = stored_scroll_start(p.scroll, p.cursor, vis);
            }
        }
    }
    pub fn vmgr_sort_picker_screen_mid(&mut self) {
        let vis = self.list_view.rows();
        let max = self.vmgr_sort_picker_len();
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.vmgr_state.mode {
            if let Some(p) = picker {
                let start = stored_scroll_start(p.scroll, p.cursor, vis);
                p.cursor = (start + vis / 2).min(max.saturating_sub(1));
            }
        }
    }
    pub fn vmgr_sort_picker_screen_bot(&mut self) {
        let vis = self.list_view.rows();
        let max = self.vmgr_sort_picker_len();
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.vmgr_state.mode {
            if let Some(p) = picker {
                let start = stored_scroll_start(p.scroll, p.cursor, vis);
                p.cursor = (start + vis.saturating_sub(1)).min(max.saturating_sub(1));
            }
        }
    }

    pub fn vmgr_sort_picker_confirm(&mut self) {
        let flat_cats = flatten_cats(&self.categories);
        let (cursor, target) = {
            let ViewMgrMode::Props { sort_state: SortState::Dialog { picker, .. }, .. } = &self.vmgr_state.mode
            else { return; };
            match picker { Some(p) => (p.cursor, p.target), None => return }
        };
        if let ViewMgrMode::Props {
            sort_state: SortState::Dialog {
                ref mut sort_new, ref mut primary_on, ref mut primary_order, ref mut primary_na,
                ref mut primary_cat_id, ref mut primary_seq,
                ref mut secondary_on, ref mut secondary_order, ref mut secondary_na,
                ref mut secondary_cat_id, ref mut secondary_seq,
                ref mut picker, ..
            }, ..
        } = self.vmgr_state.mode {
            match target {
                SortField::SortNewItems => { if let Some(&v) = SortNewItems::ALL.get(cursor) { *sort_new = v; } }
                SortField::PrimaryOn => { if let Some(&v) = SortOn::ALL.get(cursor) { if v != SortOn::Category { *primary_cat_id = None; } *primary_on = v; } }
                SortField::PrimaryOrder => { if let Some(&v) = SortOrder::ALL.get(cursor) { *primary_order = v; } }
                SortField::PrimaryNa => { if let Some(&v) = SortNa::ALL.get(cursor) { *primary_na = v; } }
                SortField::PrimaryCategory => {
                    if let Some(e) = flat_cats.get(cursor) {
                        *primary_cat_id = Some(e.id);
                        if e.kind == CategoryKind::Date { *primary_seq = SortSeq::Date; }
                    }
                }
                SortField::PrimarySequence => { if let Some(&v) = SortSeq::ALL.get(cursor) { *primary_seq = v; } }
                SortField::SecondaryOn => { if let Some(&v) = SortOn::ALL.get(cursor) { if v != SortOn::Category { *secondary_cat_id = None; } *secondary_on = v; } }
                SortField::SecondaryOrder => { if let Some(&v) = SortOrder::ALL.get(cursor) { *secondary_order = v; } }
                SortField::SecondaryNa => { if let Some(&v) = SortNa::ALL.get(cursor) { *secondary_na = v; } }
                SortField::SecondaryCategory => {
                    if let Some(e) = flat_cats.get(cursor) {
                        *secondary_cat_id = Some(e.id);
                        if e.kind == CategoryKind::Date { *secondary_seq = SortSeq::Date; }
                    }
                }
                SortField::SecondarySequence => { if let Some(&v) = SortSeq::ALL.get(cursor) { *secondary_seq = v; } }
            }
            *picker = None;
        }
    }

    pub fn vmgr_sort_picker_cancel(&mut self) {
        if let ViewMgrMode::Props { sort_state: SortState::Dialog { ref mut picker, .. }, .. } = self.vmgr_state.mode {
            *picker = None;
        }
    }

    // ── Delete (F4) ───────────────────────────────────────────────────────────

    pub fn vmgr_open_confirm_delete(&mut self) {
        if 1 + self.inactive_views.len() <= 1 { return; }  // guard: can't delete last view
        self.vmgr_state.mode = ViewMgrMode::ConfirmDelete { yes: false };
    }

    pub fn vmgr_delete_confirm(&mut self) {
        self.push_undo();
        let idx = self.vmgr_state.cursor;
        let voi = self.view_order_idx;
        if idx == voi {
            // Deleting the active view — promote the neighbor (prefer next, else prev).
            let promote_inact = if voi < self.inactive_views.len() { voi } else { voi - 1 };
            let new_view = self.inactive_views.remove(promote_inact);
            self.view = new_view;
            self.cursor     = CursorPos::SectionHead(0);
            self.set_col_cursor(0);
            self.mode       = Mode::Normal;
            self.col_mode   = ColMode::Normal;
            self.sec_mode   = SectionMode::Normal;
            // After removing promote_inact, the ordered position of the new active view:
            self.view_order_idx = promote_inact.min(self.inactive_views.len());
            self.vmgr_state.cursor = self.view_order_idx;
        } else {
            let inact_idx = Self::vmgr_inact_idx(idx, voi);
            self.inactive_views.remove(inact_idx);
            // If the removed view was before the active view, active shifts left.
            if idx < voi { self.view_order_idx -= 1; }
            let count = 1 + self.inactive_views.len();
            if self.vmgr_state.cursor >= count { self.vmgr_state.cursor = count - 1; }
        }
        self.vmgr_state.mode = ViewMgrMode::Normal;
    }

    pub fn vmgr_delete_cancel(&mut self) {
        self.vmgr_state.mode = ViewMgrMode::Normal;
    }

    // ── Tools Customize ───────────────────────────────────────────────────────

    pub fn open_customize(&mut self) {
        use crate::theme::ColorScheme;
        self.menu = MenuState::Closed;
        let cfg   = crate::config::load();
        let scheme = ColorScheme::from_str(&cfg.colorscheme);
        let scheme_idx = ColorScheme::ALL.iter().position(|&s| s == scheme).unwrap_or(0);
        self.customize_state = Some(CustomizeState {
            cursor:     0,
            scheme_idx,
            custom:     cfg.custom_theme,
            sub_mode:   CustomizeSubMode::Normal,
            orig_theme: self.theme.clone(),
        });
    }

    pub fn close_customize(&mut self) {
        if let Some(ref st) = self.customize_state {
            self.theme = st.orig_theme.clone();
        }
        self.customize_state = None;
    }

    pub fn customize_confirm(&mut self) {
        use crate::theme::ColorScheme;
        let Some(st) = self.customize_state.take() else { return };
        let scheme = ColorScheme::ALL[st.scheme_idx];
        self.theme = if scheme == ColorScheme::Custom {
            crate::theme::Theme::from_custom(&st.custom)
        } else {
            crate::theme::Theme::for_scheme(scheme)
        };
        let cfg = crate::config::Config {
            colorscheme: scheme.to_str().to_string(),
            custom_theme: st.custom,
        };
        let _ = crate::config::save(&cfg);
    }

    pub fn customize_cursor_up(&mut self) {
        let Some(ref mut st) = self.customize_state else { return };
        if st.cursor > 0 { st.cursor -= 1; }
        self.customize_apply_live_theme();
    }

    pub fn customize_cursor_down(&mut self) {
        let Some(ref mut st) = self.customize_state else { return };
        if st.cursor + 1 < CUSTOMIZE_FIRST_COLOR + CUSTOMIZE_COLOR_COUNT { st.cursor += 1; }
        self.customize_apply_live_theme();
    }

    /// Move up one step in column order: left col → Color Theme →
    /// right col bottom → right col → left col bottom (wraps).
    pub fn customize_col_up(&mut self) {
        if let Some(ref mut st) = self.customize_state {
            if let Some(i) = CUSTOMIZE_NAV_SEQ.iter().position(|&c| c == st.cursor) {
                let len = CUSTOMIZE_NAV_SEQ.len();
                st.cursor = CUSTOMIZE_NAV_SEQ[(i + len - 1) % len];
            }
        }
        self.customize_apply_live_theme();
    }

    /// Move down one step in column order: Color Theme → left col →
    /// right col → Color Theme (wraps).
    pub fn customize_col_down(&mut self) {
        if let Some(ref mut st) = self.customize_state {
            if let Some(i) = CUSTOMIZE_NAV_SEQ.iter().position(|&c| c == st.cursor) {
                st.cursor = CUSTOMIZE_NAV_SEQ[(i + 1) % CUSTOMIZE_NAV_SEQ.len()];
            }
        }
        self.customize_apply_live_theme();
    }

    pub fn customize_scheme_prev(&mut self) {
        use crate::theme::ColorScheme;
        if let Some(ref mut st) = self.customize_state {
            st.scheme_idx = if st.scheme_idx == 0 { ColorScheme::ALL.len() - 1 } else { st.scheme_idx - 1 };
        }
        self.customize_apply_live_theme();
    }

    pub fn customize_scheme_next(&mut self) {
        use crate::theme::ColorScheme;
        if let Some(ref mut st) = self.customize_state {
            st.scheme_idx = (st.scheme_idx + 1) % ColorScheme::ALL.len();
        }
        self.customize_apply_live_theme();
    }

    pub fn customize_open_scheme_picker(&mut self) {
        let Some(ref st) = self.customize_state else { return };
        let cur = st.scheme_idx;
        if let Some(ref mut st) = self.customize_state {
            st.sub_mode = CustomizeSubMode::SchemePicker { cursor: cur };
        }
    }

    pub fn customize_picker_up(&mut self) {
        let Some(ref mut st) = self.customize_state else { return };
        if let CustomizeSubMode::SchemePicker { ref mut cursor } = st.sub_mode {
            if *cursor > 0 { *cursor -= 1; }
        }
    }

    pub fn customize_picker_down(&mut self) {
        use crate::theme::ColorScheme;
        let Some(ref mut st) = self.customize_state else { return };
        if let CustomizeSubMode::SchemePicker { ref mut cursor } = st.sub_mode {
            if *cursor + 1 < ColorScheme::ALL.len() { *cursor += 1; }
        }
    }

    pub fn customize_picker_confirm(&mut self) {
        use crate::theme::ColorScheme;
        let Some(ref mut st) = self.customize_state else { return };
        if let CustomizeSubMode::SchemePicker { cursor } = st.sub_mode {
            st.scheme_idx = cursor;
            st.sub_mode   = CustomizeSubMode::Normal;
            // If switching away from Custom while cursor is in color fields, pull back
            if ColorScheme::ALL[st.scheme_idx] != ColorScheme::Custom
                && st.cursor >= CUSTOMIZE_FIRST_COLOR {
                st.cursor = 0;
            }
        }
        self.customize_apply_live_theme();
    }

    pub fn customize_picker_cancel(&mut self) {
        if let Some(ref mut st) = self.customize_state {
            st.sub_mode = CustomizeSubMode::Normal;
        }
    }

    /// If the current scheme is not Custom, populate `st.custom` with the
    /// current theme's colors and switch scheme_idx to Custom.  This lets the
    /// user start from any built-in theme and tweak individual colors.
    pub fn customize_ensure_custom(&mut self) {
        use crate::theme::{ColorScheme, color_to_hex, theme_color_for_field};
        let is_custom = self.customize_state.as_ref()
            .map(|s| ColorScheme::ALL[s.scheme_idx] == ColorScheme::Custom)
            .unwrap_or(true);
        if is_custom { return; }
        let theme = self.theme.clone();
        let custom_idx = ColorScheme::ALL.iter()
            .position(|s| *s == ColorScheme::Custom)
            .unwrap_or(0);
        let Some(ref mut st) = self.customize_state else { return };
        for field_idx in 0..CUSTOMIZE_COLOR_COUNT {
            let hex = theme_color_for_field(&theme, field_idx).and_then(color_to_hex);
            set_custom_field(&mut st.custom, field_idx, hex);
        }
        st.scheme_idx = custom_idx;
        self.customize_apply_live_theme();
    }

    /// Begin editing the hex value for the color field under the cursor.
    /// Auto-switches to Custom scheme (seeding from current theme) if needed.
    pub fn customize_begin_edit_hex(&mut self) {
        let (field_idx, _) = {
            let Some(ref st) = self.customize_state else { return };
            if st.cursor < CUSTOMIZE_FIRST_COLOR { return; }
            let vi = st.cursor - CUSTOMIZE_FIRST_COLOR;
            if vi >= CUSTOMIZE_COLOR_COUNT { return; }
            (CURSOR_TO_FIELD[vi], ())
        };
        self.customize_ensure_custom();
        let existing = {
            let Some(ref st) = self.customize_state else { return };
            get_custom_field(&st.custom, field_idx)
                .and_then(|v| v.as_deref())
                .unwrap_or("")
                .to_string()
        };
        if let Some(ref mut st) = self.customize_state {
            // Caret on the first character; see `col_props_begin_edit`.
            //
            // This one was held back when the rest moved, on the grounds that
            // Customize is a grid of colour values rather than a box of
            // settings and a hex colour is replaced rather than edited.  It
            // was the only F2 editor left opening at the end, which is a worse
            // thing to be than inconsistent with its own nature.
            st.sub_mode = CustomizeSubMode::EditHex { field_idx, buf: existing, char_cur: 0 };
        }
    }

    pub fn customize_hex_char(&mut self, ch: char) {
        let Some(ref mut st) = self.customize_state else { return };
        if let CustomizeSubMode::EditHex { ref mut buf, ref mut char_cur, .. } = st.sub_mode {
            let byte_pos = char_to_byte(buf, *char_cur);
            buf.insert(byte_pos, ch);
            *char_cur += 1;
        }
    }

    pub fn customize_hex_confirm(&mut self) {
        let Some(ref st) = self.customize_state else { return };
        let (field_idx, new_val) = if let CustomizeSubMode::EditHex { field_idx, ref buf, .. } = st.sub_mode {
            let trimmed = buf.trim().to_string();
            let val = if trimmed.is_empty() { None } else { Some(trimmed) };
            (field_idx, val)
        } else {
            return;
        };
        if let Some(ref mut st) = self.customize_state {
            set_custom_field(&mut st.custom, field_idx, new_val);
            st.sub_mode = CustomizeSubMode::Normal;
        }
        self.customize_apply_live_theme();
    }

    pub fn customize_hex_cancel(&mut self) {
        if let Some(ref mut st) = self.customize_state {
            st.sub_mode = CustomizeSubMode::Normal;
        }
    }

    pub fn customize_apply_live_theme_pub(&mut self) {
        self.customize_apply_live_theme();
    }

    fn customize_apply_live_theme(&mut self) {
        use crate::theme::ColorScheme;
        let Some(ref st) = self.customize_state else { return };
        let scheme = ColorScheme::ALL[st.scheme_idx];
        self.theme = if scheme == ColorScheme::Custom {
            crate::theme::Theme::from_custom(&st.custom)
        } else {
            crate::theme::Theme::for_scheme(scheme)
        };
    }

    // ── Kill buffer / readline-style editing ──────────────────────────────────

    /// True when any text-editing field is active (Ctrl+Y should yank, not redo).
    /// Whether anything is layered over the screen: a dialog, a picker, a
    /// confirmation, a move mode, a search bar.
    ///
    /// Written as the negation of six idle states rather than a list of the
    /// thirty-odd busy ones, which is both shorter and the thing that stays
    /// right when a new dialog is added: every one of these enums has a
    /// `Normal`, and a new variant is busy by construction.
    ///
    /// Not `is_editing`, which is a different question -- that one asks whether
    /// a text buffer is open and so whether a bare letter is text, and it
    /// answers true for the properties dialogs and false for the pickers.  This
    /// asks whether the thing the menus act on is still the thing on screen.
    pub fn overlay_open(&self) -> bool {
        !matches!(self.mode, Mode::Normal)
            || !matches!(self.col_mode, ColMode::Normal)
            || !matches!(self.sec_mode, SectionMode::Normal)
            || !matches!(self.cat_state.mode, CatMode::Normal)
            || !matches!(self.vmgr_state.mode, ViewMgrMode::Normal)
            || !matches!(self.assign_mode, AssignMode::Normal)
            || self.customize_state.is_some()
            || self.item_search.is_some()
    }

    // ── F8 (DEFAULT): restore the highlighted setting ────────────────────────
    //
    // Agenda's own words, from the dialog-box page of the help file and from
    // Everyday Skills in the User's Guide:
    //
    //     F8 (DEFAULT)      Restore the highlighted setting to its
    //                       default value
    //     ALT-F8 (DFLTALL)  Restore all settings in the box to their
    //                       default values
    //
    // So the key is scoped to one setting, not to the box -- which is why it
    // could not be bound before the bar learned to follow the field, and why
    // each of these returns false on the fields that have no default to go
    // back to.  A name, a note, a list of sections: those hold what the user
    // put there, and "default" is not a thing they have.
    //
    // Each of these resets the dialog's own buffer, not the model.  Every one
    // of these dialogs commits on Enter and pushes its undo step there, so F8
    // is an edit inside an edit and Esc still abandons the lot.
    //
    // ALT-F8 is not bound.  Nothing in beeswax binds a modified F-key at all,
    // and the bar's shift/ctrl/alt rows were deleted when that became true.

    /// Column Properties: Width, Format, and the seven date-format settings
    /// have defaults; the column head is a category name and does not.
    pub fn col_props_default_field(&mut self) -> bool {
        use crate::model::ColFormat;
        // Read before the box is borrowed: F8 puts back the file's defaults,
        // not the compiled-in ones.
        let d = self.date_defaults.clone();
        let ColMode::Props { active_field, width_buf, width_cur, width_scroll,
                             format, date_fmt, linked, .. } = &mut self.col_mode else { return false };
        match active_field {
            PropsField::Head => return false,
            PropsField::Width => {
                *width_buf    = crate::model::DEFAULT_COL_WIDTH.to_string();
                *width_cur    = width_buf.chars().count();
                *width_scroll = 0;
            }
            PropsField::Format => *format = ColFormat::default(),
            // Agenda's default, and `Column::linked`'s serde default: a new
            // column is linked, and unlinking is the deliberate act.
            PropsField::Link   => *linked = true,
            other => {
                let Some(f) = date_fmt.as_mut() else { return false };
                match other {
                    PropsField::DateDisplay => f.display   = d.display,
                    PropsField::ShowDow     => f.show_dow  = d.show_dow,
                    PropsField::Clock       => f.clock     = d.clock,
                    PropsField::DateFmtCode => f.code      = d.code,
                    PropsField::ShowAmPm    => f.show_ampm = d.show_ampm,
                    PropsField::DateSep     => f.date_sep  = d.date_sep,
                    PropsField::TimeSep     => f.time_sep  = d.time_sep,
                    _ => return false,
                }
            }
        }
        self.dirty = true;
        true
    }

    /// The Column Add form: Width and Position have defaults, the head is the
    /// category being added and does not.
    pub fn col_form_default_field(&mut self) -> bool {
        let ColMode::Form { active_field, width_buf, width_cur, position, insert_in, .. }
            = &mut self.col_mode else { return false };
        match active_field {
            ColFormField::Head => return false,
            ColFormField::Width => {
                *width_buf = crate::model::DEFAULT_COL_WIDTH.to_string();
                *width_cur = width_buf.chars().count();
            }
            ColFormField::InsertIn => *insert_in = ColScope::AllSections,
            ColFormField::Position => *position = ColPos::Right,
        }
        self.dirty = true;
        true
    }

    /// Category Properties: the three match settings have defaults, taken from
    /// what every construction site in this file gives a new category.  Name,
    /// short name, also-match, note and note file hold what the user typed.
    pub fn cat_props_default_field(&mut self) -> bool {
        if !self.cat_props_standard_only() { return false; }
        let CatMode::Props { active_field, excl_children, match_cat_name,
                             match_short_name, .. } = &mut self.cat_state.mode
            else { return false };
        match active_field {
            CatPropsField::ExclChildren   => *excl_children    = false,
            CatPropsField::MatchCatName   => *match_cat_name   = true,
            CatPropsField::MatchShortName => *match_short_name = true,
            _ => return false,
        }
        self.dirty = true;
        true
    }

    /// View Properties: the seven display flags and the two section-sort
    /// settings, whose defaults are the ones `vmgr_begin_add` writes for a
    /// brand-new view, which are in turn the enums' own `Default`.
    ///
    /// Not Name or Sections or Filter, which hold what the user set; not Item
    /// sorting or View statistics, which are the ellipsis fields that open a
    /// box of their own, and restoring a box is ALT-F8's job; not View
    /// protection, which this file does not store.
    pub fn vmgr_props_default_field(&mut self) -> bool {
        let ViewMgrMode::Props {
            active_field, sec_sort_method, sec_sort_order,
            hide_empty_sections, hide_done_items, hide_dependent_items,
            hide_inherited_items, hide_column_heads, section_separators,
            number_items, ..
        } = &mut self.vmgr_state.mode else { return false };
        match active_field {
            ViewPropsField::SectionSorting      => *sec_sort_method = SectionSortMethod::default(),
            ViewPropsField::SectionSortOrder    => *sec_sort_order  = SortOrder::default(),
            ViewPropsField::HideEmptySections   => *hide_empty_sections   = false,
            ViewPropsField::HideDoneItems       => *hide_done_items       = false,
            ViewPropsField::HideDependentItems  => *hide_dependent_items  = false,
            ViewPropsField::HideInheritedItems  => *hide_inherited_items  = false,
            ViewPropsField::HideColumnHeads     => *hide_column_heads     = false,
            ViewPropsField::SectionSeparators   => *section_separators    = false,
            ViewPropsField::NumberItems         => *number_items          = false,
            _ => return false,
        }
        self.dirty = true;
        true
    }

    /// True when F8 would do something where the cursor is: the predicate the
    /// bar asks before naming the key, so the label and the binding cannot
    /// disagree about a field.
    /// True when a box is drawn over the date filter: the F1 help popup or
    /// the F3 calendar.  Both sit on top of it, and the filter's own border
    /// must not name keys that belong to them -- see `ui::box_footer`.
    ///
    /// Asked of both twins, the filter being reachable from Section Properties
    /// and from View Properties alike.
    pub fn date_filter_child_open(&self) -> bool {
        matches!(&self.sec_mode,
                 SectionMode::Props { filter_state: FilterState::DateFilter { help, cal, .. }, .. }
                     if *help || cal.is_some())
        || matches!(&self.vmgr_state.mode,
                    ViewMgrMode::Props { filter_state: FilterState::DateFilter { help, cal, .. }, .. }
                        if *help || cal.is_some())
    }

    pub fn default_field_available(&self) -> bool {
        match (&self.col_mode, &self.cat_state.mode, &self.vmgr_state.mode) {
            (ColMode::Props { active_field, date_fmt, .. }, _, _) => match active_field {
                PropsField::Head   => false,
                PropsField::Width | PropsField::Format | PropsField::Link => true,
                _ => date_fmt.is_some(),
            },
            (ColMode::Form { active_field, .. }, _, _) =>
                !matches!(active_field, ColFormField::Head),
            (_, CatMode::Props { active_field, kind, .. }, _) =>
                matches!(kind, CategoryKind::Standard)
                && matches!(active_field,
                    CatPropsField::ExclChildren | CatPropsField::MatchCatName
                        | CatPropsField::MatchShortName),
            // Every sub-layer of this dialog has to bar the key, not just the
            // field: the section-sort picker opens from SectionSorting and
            // leaves `active_field` pointing at it, so asking the field alone
            // would name F8 over a picker that does not bind it.  The sort
            // dialog, the filter picker, the date filter and the statistics
            // popup all leave a field that has no default, so they are safe
            // already -- listed here anyway, because the next sub-dialog added
            // should not have to be safe by luck.
            (_, _, ViewMgrMode::Props { active_field, sort_state, filter_state,
                                        sec_sort_picker, sec_add_picker,
                                        view_stats_open, .. }) =>
                matches!(sort_state, SortState::Closed)
                && matches!(filter_state, FilterState::Closed)
                && sec_sort_picker.is_none()
                && sec_add_picker.is_none()
                && !*view_stats_open
                && (matches!(active_field,
                        ViewPropsField::SectionSorting | ViewPropsField::SectionSortOrder)
                    || active_field.is_bool()),
            _ => false,
        }
    }

    // ── F2 (EDIT) and F3 (CHOICES) inside a dialog ───────────────────────────
    //
    // The same shape as F8 above, and for the same reason: both keys mean
    // whatever the highlighted field has behind them, so the answer belongs to
    // the field rather than to the box.  Each dialog that has learned to answer
    // gets an arm; the rest fall through to false and stay dim, which is where
    // every dialog started.
    //
    // Only one of these states can be open at a time, so the arms cannot
    // collide -- Item Properties lives in `mode`, Category Properties in the
    // Category Manager's, and a dialog of one is never up with a dialog of
    // another.
    pub fn edit_field_available(&self) -> bool {
        // Print's File name, the one typed setting in that box.  F2 has been
        // bound there since the box was written -- `handle_print` sends it to
        // `print_begin_edit`, which answers on File and nowhere else -- and
        // nothing said so: this predicate had no arm for it, so the bar stayed
        // dim and the border that now reads from it said nothing either.
        if matches!(self.print_mode,
                    PrintMode::Final { field: PrintField::File, file_editing: false, .. })
        {
            return true;
        }
        // A typed setting that is closed names the key that opens it; once it
        // is open the bar has nothing left to offer, the keys being the text's.
        if matches!(self.col_mode,
                    ColMode::Props { active_field: PropsField::Head | PropsField::Width,
                                     editing: false, head_pick: None, .. })
        {
            return true;
        }
        if matches!(self.sec_mode,
                    SectionMode::Props { active_field: SecPropsField::Head,
                                         editing: false, head_pick: None, .. })
        {
            return true;
        }
        match (&self.mode, &self.cat_state.mode) {
            (Mode::ItemProps { .. }, _)   => self.item_props_can_edit(),
            (_, CatMode::Props { .. })    => self.cat_props_can_edit(),
            _ => false,
        }
    }

    pub fn choices_field_available(&self) -> bool {
        // A Head setting answers to both F2 and F3, so it reaches this
        // predicate and `edit_field_available` alike: one renames the head,
        // the other picks which category it is.
        if matches!(self.col_mode,
                    ColMode::Props { active_field: PropsField::Head, head_pick: None, .. })
            && !flatten_cats(&self.categories).is_empty()
        {
            return true;
        }
        if matches!(self.sec_mode,
                    SectionMode::Props { active_field: SecPropsField::Head, head_pick: None, .. })
            && !flatten_cats(&self.categories).is_empty()
        {
            return true;
        }
        match (&self.mode, &self.cat_state.mode) {
            (Mode::ItemProps { .. }, _)   => self.item_props_can_choose(),
            (_, CatMode::Props { .. })    => self.cat_props_can_choose(),
            _ => false,
        }
    }

    /// True when a filter picker is open and its highlighted row is a Date
    /// category -- the one row on which F3 does anything there.  Both
    /// `sec_filter_date_open` and `vmgr_filter_date_open` return early on any
    /// other kind, so the label has to follow the cursor down the list rather
    /// than sit on the bar for the whole dialog.
    ///
    /// One method for both pickers: only one of the two can be open, the
    /// Section and View properties dialogs being mutually exclusive.
    pub fn filter_picker_on_date(&self) -> bool {
        let cursor = if let SectionMode::Props {
            filter_state: FilterState::Open { cursor, .. }, ..
        } = &self.sec_mode { *cursor }
        else if let ViewMgrMode::Props {
            filter_state: FilterState::Open { cursor, .. }, ..
        } = &self.vmgr_state.mode { *cursor }
        else { return false };
        flatten_cats(&self.categories).get(cursor)
            .map(|c| c.kind == crate::model::CategoryKind::Date)
            .unwrap_or(false)
    }

    /// Whether a screen-level chord must be refused: Ctrl+Z/Y/R, Ctrl+PgDn/PgUp
    /// and Ctrl+P, each gated on `!is_editing()` in `handle_event`.
    ///
    /// The name is narrower than the job.  This is not "a text field is open" --
    /// several arms below match a whole box with no field open in it -- but "a
    /// text field is open, *or* a box is open that these chords must not reach
    /// past".  Undoing under an open dialog restored a snapshot its cursor then
    /// pointed into, and cycling the view under one did the same; a box refuses
    /// them all.
    ///
    /// **Most of these arms never run.** The gates sit at the end of
    /// `handle_event`, and a mode dispatched above them has already returned by
    /// the time they are read, refusing the chord by never offering it a match.
    /// Only three arms are reachable, and each for its own reason:
    ///
    /// - `Mode::Edit` / `Mode::Create` are dispatched *below* the Ctrl+Z block,
    ///   so without them Ctrl+Y would redo instead of yanking in the item editor.
    /// - The `CatMode` arms: `AppScreen::CatMgr` is dispatched below both gates,
    ///   so these are the only thing giving that screen's dialogs the refusal
    ///   every other screen's dialogs get from dispatch order alone.  This is
    ///   why `CatMode::Props` matches the whole box rather than an editing flag
    ///   -- narrowed to the flag, Ctrl+Z would fire inside Category Properties.
    /// - The `ViewMgrMode` arms, for Ctrl+P alone: that screen is dispatched
    ///   between the two gates, below Ctrl+P and above Ctrl+Z.
    ///
    /// The rest -- ItemProps, both column modes, the Section Properties head,
    /// Customize, File Properties and the item search -- are all dispatched
    /// above both gates and are dead as written.  They are kept rather than cut
    /// because they are what would hold if a dispatch ever moved below a gate,
    /// and cutting them would leave that behaviour resting on nothing but the
    /// order of the `if`s.  Dead, not wrong: do not read them as evidence that
    /// a box without an open field counts as editing.
    pub fn is_editing(&self) -> bool {
        matches!(&self.mode,
            Mode::Edit { .. } | Mode::Create { .. } |
            Mode::ItemProps { edit_buf: Some(_), .. })
        || matches!(&self.cat_state.mode,
            CatMode::Edit { .. } | CatMode::Create { .. } | CatMode::Props { .. })
        || matches!(&self.vmgr_state.mode,
            ViewMgrMode::Rename { .. } |
            ViewMgrMode::Props { name_editing: true, .. })
        || matches!(&self.col_mode, ColMode::Form { .. } | ColMode::Props { .. })
        || matches!(&self.sec_mode,
            SectionMode::Props { active_field: SecPropsField::Head, .. })
        || self.customize_state.as_ref()
               .map_or(false, |s| matches!(&s.sub_mode, CustomizeSubMode::EditHex { .. }))
        || matches!(&self.save_state, SaveState::FileProps { .. })
        || self.item_search.is_some()
    }

    // ── Mode::Edit / Mode::Create (view item text & column values) ────────────

    pub fn edit_ctrl_u(&mut self) {
        let (new_buf, killed, new_cur) = match &self.mode {
            Mode::Edit { buffer, cursor, .. } | Mode::Create { buffer, cursor } =>
                kb_kill_to_start(buffer, *cursor),
            _ => return,
        };
        self.kill_buffer = killed;
        match &mut self.mode {
            Mode::Edit { buffer, cursor, .. } | Mode::Create { buffer, cursor } => {
                *buffer = new_buf; *cursor = new_cur;
            }
            _ => {}
        }
    }

    pub fn edit_ctrl_k(&mut self) {
        let (new_buf, killed, new_cur) = match &self.mode {
            Mode::Edit { buffer, cursor, .. } | Mode::Create { buffer, cursor } =>
                kb_kill_to_end(buffer, *cursor),
            _ => return,
        };
        self.kill_buffer = killed;
        match &mut self.mode {
            Mode::Edit { buffer, cursor, .. } | Mode::Create { buffer, cursor } => {
                *buffer = new_buf; *cursor = new_cur;
            }
            _ => {}
        }
    }

    pub fn edit_ctrl_y(&mut self) {
        let kill = self.kill_buffer.clone();
        let (new_buf, new_cur) = match &self.mode {
            Mode::Edit { buffer, cursor, .. } | Mode::Create { buffer, cursor } =>
                kb_yank(buffer, *cursor, &kill),
            _ => return,
        };
        match &mut self.mode {
            Mode::Edit { buffer, cursor, .. } | Mode::Create { buffer, cursor } => {
                *buffer = new_buf; *cursor = new_cur;
            }
            _ => {}
        }
    }

    // ── Mode::ItemProps text editing ──────────────────────────────────────────

    // ── CustomizeSubMode::EditHex ─────────────────────────────────────────────

    // ── item_search ───────────────────────────────────────────────────────────

}

// ── Customize helper functions ────────────────────────────────────────────────

pub fn get_custom_field(ct: &crate::config::CustomTheme, idx: usize) -> Option<&Option<String>> {
    match idx {
        0  => Some(&ct.bar_fg),
        1  => Some(&ct.bar_bg),
        2  => Some(&ct.selected_item_fg),
        3  => Some(&ct.selected_item_bg),
        4  => Some(&ct.view_selected_fg),
        5  => Some(&ct.view_selected_bg),
        6  => Some(&ct.dialog_bg),
        7  => Some(&ct.dialog_item),
        8  => Some(&ct.dialog_label),
        9  => Some(&ct.dialog_label_sel_fg),
        10 => Some(&ct.dialog_border_fg),
        11 => Some(&ct.dialog_border_bg),
        12 => Some(&ct.view_bg),
        13 => Some(&ct.view_item),
        14 => Some(&ct.view_col_entry),
        15 => Some(&ct.view_col_head),
        16 => Some(&ct.view_sec_head),
        17 => Some(&ct.view_head_bg),
        _  => None,
    }
}

pub fn set_custom_field(ct: &mut crate::config::CustomTheme, idx: usize, value: Option<String>) {
    match idx {
        0  => ct.bar_fg              = value,
        1  => ct.bar_bg              = value,
        2  => ct.selected_item_fg    = value,
        3  => ct.selected_item_bg    = value,
        4  => ct.view_selected_fg    = value,
        5  => ct.view_selected_bg    = value,
        6  => ct.dialog_bg           = value,
        7  => ct.dialog_item         = value,
        8  => ct.dialog_label        = value,
        9  => ct.dialog_label_sel_fg = value,
        10 => ct.dialog_border_fg    = value,
        11 => ct.dialog_border_bg    = value,
        12 => ct.view_bg             = value,
        13 => ct.view_item           = value,
        14 => ct.view_col_entry      = value,
        15 => ct.view_col_head       = value,
        16 => ct.view_sec_head       = value,
        17 => ct.view_head_bg        = value,
        _  => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The eighteen fixed date codes against the help file's own worked
    /// examples: 30 Nov 1990, separator `/`.  The two relative ones are told
    /// against today, so they are checked separately below.
    ///
    /// The help file prints these as a two-column table, which is the only
    /// statement of what the codes mean -- beeswax had three of the twenty
    /// and guessed at their spelling, baking a `/` into the label.
    #[test]
    fn the_twenty_date_codes_match_the_help_files_examples() {
        let cases: [(DateFmtCode, &str); 18] = [
            (DateFmtCode::MMDDYY,      "11/30/90"),
            (DateFmtCode::MMDDYYYY,    "11/30/1990"),
            (DateFmtCode::DDMMYY,      "30/11/90"),
            (DateFmtCode::DDMMYYYY,    "30/11/1990"),
            (DateFmtCode::YYMMDD,      "90/11/30"),
            (DateFmtCode::YYYYMMDD,    "1990/11/30"),
            (DateFmtCode::YYDDMM,      "90/30/11"),
            (DateFmtCode::YYYYDDMM,    "1990/30/11"),
            (DateFmtCode::MMMDD,       "Nov/30"),
            (DateFmtCode::MMMDDYY,     "Nov/30/90"),
            (DateFmtCode::MMMDDYYYY,   "Nov/30/1990"),
            (DateFmtCode::DDMMM,       "30/Nov"),
            (DateFmtCode::DDMMMYY,     "30/Nov/90"),
            (DateFmtCode::DDMMMYYYY,   "30/Nov/1990"),
            (DateFmtCode::DayNumBare,  "334"),
            (DateFmtCode::DayNum,      "Day 334"),
            (DateFmtCode::WeekNumBare, "47"),
            (DateFmtCode::WeekNum,     "Week 47"),
        ];
        for (code, want) in &cases[..18] {
            assert_eq!(&format_date_part(1990, 11, 30, code, DateSep::Slash), want,
                       "code {}", date_code_label(code));
        }
    }

    #[test]
    fn the_date_separator_is_not_baked_into_a_code() {
        // The label used to read `MM/DD/YY`, contradicting this setting.
        assert_eq!(format_date_part(1990, 11, 30, &DateFmtCode::MMDDYY, DateSep::Hyphen), "11-30-90");
        assert_eq!(format_date_part(1990, 11, 30, &DateFmtCode::MMMDD, DateSep::Period), "Nov.30");
        assert_eq!(date_code_label(&DateFmtCode::MMDDYY), "MMDDYY");
        // Custom is no longer one of the codes: it is a fifth answer to
        // `Display date and/or time`, which owns the whole cell.
        assert_eq!(DATE_CODES.len(), 20);
        // `(none)` is why this could not stay a char either.
        assert_eq!(format_date_part(1990, 11, 30, &DateFmtCode::MMDDYY, DateSep::None),
                   "113090");
        assert_eq!(format_date_part(1990, 11, 30, &DateFmtCode::MMDDYY, DateSep::Space),
                   "11 30 90");
    }

    #[test]
    fn a_relative_code_is_told_against_today() {
        let (y, m, d) = today();
        let t = chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let on = |n: i64| {
            let x = t + chrono::Duration::days(n);
            use chrono::Datelike;
            (x.year(), x.month(), x.day())
        };
        let (y0, m0, d0) = on(0);
        assert_eq!(format_relative(y0, m0, d0, false), "today");
        assert_eq!(format_relative(y0, m0, d0, true),  "today");
        let (y1, m1, d1) = on(1);
        assert_eq!(format_relative(y1, m1, d1, false), "tomorrow");
        assert_eq!(format_relative(y1, m1, d1, true),  "1 day");
        let (y7, m7, d7) = on(7);
        assert_eq!(format_relative(y7, m7, d7, true),  "7 days");
        let (yb, mb, db) = on(-1);
        assert_eq!(format_relative(yb, mb, db, false), "yesterday");
        assert_eq!(format_relative(yb, mb, db, true),  "1 day ago");
    }

    /// Agenda's four, including the one beeswax could not say before.
    #[test]
    fn the_four_display_options_order_date_and_time() {
        let mut f = DateFmt::default();
        f.show_ampm = true;
        let at = |f: &DateFmt| format_date_value("1990-11-30 12:15:00", f);
        f.display = DateDisplay::DateOnly;
        assert_eq!(at(&f), "11/30/90");
        f.display = DateDisplay::TimeOnly;
        assert_eq!(at(&f), "12:15pm");
        f.display = DateDisplay::DateTime;
        assert_eq!(at(&f), "11/30/90 12:15pm");
        f.display = DateDisplay::TimeDate;
        assert_eq!(at(&f), "12:15pm 11/30/90");
    }

    #[test]
    fn the_time_separator_can_say_more_than_a_char_could() {
        let mut f = DateFmt::default();
        f.display = DateDisplay::TimeOnly;
        f.clock = Clock::Hr24;
        for (sep, want) in [(TimeSep::Colon, "14:56"), (TimeSep::Dot, "14.56"),
                            (TimeSep::HM, "14h56m"), (TimeSep::None, "1456")] {
            f.time_sep = sep;
            assert_eq!(format_date_value("2026-03-04 14:56:00", &f), want);
        }
        // On a 12 hr clock `hm` takes a space before am/pm; the others do
        // not, so `2:56pm` but `2h56m pm`.
        f.clock = Clock::Hr12;
        f.show_ampm = true;
        for (sep, want) in [(TimeSep::Colon, "2:56pm"), (TimeSep::Dot, "2.56pm"),
                            (TimeSep::HM, "2h56m pm"), (TimeSep::None, "256pm")] {
            f.time_sep = sep;
            assert_eq!(format_date_value("2026-03-04 14:56:00", &f), want);
        }
        // Without am/pm there is nothing to separate, so no trailing space.
        f.show_ampm = false;
        f.time_sep = TimeSep::HM;
        assert_eq!(format_date_value("2026-03-04 14:56:00", &f), "2h56m");
    }

    /// The pattern is spelt as Unicode CLDR spells it, so `MM` is the month
    /// and `mm` the minute -- the one thing worth not copying from
    /// spreadsheet formats, which spell both `mm` and tell them apart by
    /// what precedes them.
    #[test]
    fn a_custom_pattern_says_what_agendas_settings_cannot() {
        let at = |pat: &str| format_custom(1990, 11, 30, 14, 56, pat);
        assert_eq!(at("yyyy-MM-dd"),         "1990-11-30");
        assert_eq!(at("EEE, MMM d"),         "Fri, Nov 30");
        assert_eq!(at("yy/M/d"),             "90/11/30");
        // Case is what tells the month from the minute.
        assert_eq!(at("MM:mm"),              "11:56");
        assert_eq!(at("yyyy-MM-dd HH:mm"),   "1990-11-30 14:56");
        assert_eq!(at("h:mm a"),             "2:56 pm");
        assert_eq!(at("hh:mm A"),            "02:56 PM");
        assert_eq!(at("H'h'mm"),             "14h56");
        // Day and week of the year, and seconds, which a value does not keep.
        assert_eq!(at("D 'of' yyyy"),        "334 of 1990");
        assert_eq!(at("'Week' w"),           "Week 47");
        assert_eq!(at("HH:mm:ss"),           "14:56:00");
        // Quoted text is kept as it stands; '' is one literal quote.
        assert_eq!(at("'Week' w 'of' yyyy"), "Week 47 of 1990");
        assert_eq!(at("''yyyy"),             "'1990");
        // Longer tokens match first, so MMM is not MM and a stray M.
        assert_eq!(at("MMM"),                "Nov");
        // Midnight and noon are the two the 12-hour clock gets wrong easily.
        assert_eq!(format_custom(1990, 11, 30,  0, 5, "h:mm a"),  "12:05 am");
        assert_eq!(format_custom(1990, 11, 30, 12, 5, "h:mm a"),  "12:05 pm");
    }

    /// A pattern describes the whole cell, so none of the assembly applies.
    #[test]
    fn a_pattern_overrides_the_settings_it_replaces() {
        let mut f = DateFmt::default();
        // Settings that would all show, were the pattern not in charge.
        f.show_dow  = true;
        f.date_sep  = DateSep::Hyphen;
        f.time_sep  = TimeSep::HM;
        f.clock     = Clock::Hr24;
        f.code      = DateFmtCode::YYYYDDMM;
        f.display   = DateDisplay::Custom("yyyy-MM-dd h:mm a".to_string());
        assert_eq!(format_date_value("1990-11-30 14:56:00", &f), "1990-11-30 2:56 pm");
    }

    #[test]
    fn the_input_format_says_which_number_is_which() {
        use crate::model::{InputFmt, NumOrder, DateSep};
        // 11/12/90 read six ways.  The manual gives the first six examples
        // verbatim; all of them mean a day in November or December 1990.
        let read = |order, s: &str| {
            let f = InputFmt { order, sep: DateSep::Slash, clock: Clock::Hr12 };
            parse_date_fields(s, &f, 2026)
        };
        assert_eq!(read(NumOrder::MDY, "11/12/90"), Some((1990, 11, 12)));
        assert_eq!(read(NumOrder::MYD, "11/90/12"), Some((1990, 11, 12)));
        assert_eq!(read(NumOrder::DMY, "12/11/90"), Some((1990, 11, 12)));
        assert_eq!(read(NumOrder::DYM, "12/90/11"), Some((1990, 11, 12)));
        assert_eq!(read(NumOrder::YDM, "90/12/11"), Some((1990, 11, 12)));
        assert_eq!(read(NumOrder::YMD, "90/11/12"), Some((1990, 11, 12)));
        // Two numbers: the year is missing, and the pair is read in whichever
        // order the setting puts month and day.
        assert_eq!(read(NumOrder::MDY, "3/4"), Some((2026, 3, 4)));
        assert_eq!(read(NumOrder::DMY, "3/4"), Some((2026, 4, 3)));
        // The order used to be guessed from the display code, which left
        // every code but DDMMYY reading month-first.
        assert_eq!(read(NumOrder::DMY, "25/12/90"), Some((1990, 12, 25)));
        assert_eq!(read(NumOrder::MDY, "25/12/90"), None);
    }

    #[test]
    fn a_separator_set_for_typing_does_not_shut_the_others_out() {
        use crate::model::{InputFmt, NumOrder, DateSep};
        // The file's own separator is tried first, but a date typed with
        // another is still read rather than refused.
        let f = InputFmt { order: NumOrder::MDY, sep: DateSep::Hyphen, clock: Clock::Hr12 };
        assert_eq!(parse_date_fields("3-4-26", &f, 2026), Some((2026, 3, 4)));
        assert_eq!(parse_date_fields("3/4/26", &f, 2026), Some((2026, 3, 4)));
    }

    #[test]
    fn the_words_for_parts_of_the_day_mean_what_the_file_says() {
        use crate::model::{DateGlobals, HourMin};
        let mut g = DateGlobals::default();
        let (ty, tm, td) = today();
        // Agenda's own example for Morning is 9:15am.
        assert_eq!(parse_date_input("morning", &DateFmtCode::MMDDYY, &g),
                   Some((ty, tm, td, 9, 15, 0)));
        g.evening = HourMin { hour: 20, min: 30 };
        assert_eq!(parse_date_input("evening", &DateFmtCode::MMDDYY, &g),
                   Some((ty, tm, td, 20, 30, 0)));
        // A date in front of the word dates it; the word still says the time.
        assert_eq!(parse_date_input("3/4/26 evening", &DateFmtCode::MMDDYY, &g),
                   Some((2026, 3, 4, 20, 30, 0)));
    }

    #[test]
    fn a_month_on_its_own_means_the_day_the_file_says() {
        use crate::model::{DateGlobals, MonthAlone};
        let (ty, _, _) = today();
        let mut g = DateGlobals::default();
        assert_eq!(parse_date_input("May", &DateFmtCode::MMDDYY, &g),
                   Some((ty, 5, 1, 0, 0, 0)));
        g.month_alone = MonthAlone::LastDay;
        assert_eq!(parse_date_input("May", &DateFmtCode::MMDDYY, &g),
                   Some((ty, 5, 31, 0, 0, 0)));
        // February's last day follows the year, not a fixed 31.
        assert_eq!(parse_date_input("feb", &DateFmtCode::MMDDYY, &g),
                   Some((ty, 2, days_in_month(ty, 2), 0, 0, 0)));
        g.month_alone = MonthAlone::NthDay;
        g.month_day = 15;
        assert_eq!(parse_date_input("May", &DateFmtCode::MMDDYY, &g),
                   Some((ty, 5, 15, 0, 0, 0)));
        // An Nth past the end of a short month lands on its last day.
        g.month_day = 31;
        assert_eq!(parse_date_input("feb", &DateFmtCode::MMDDYY, &g),
                   Some((ty, 2, days_in_month(ty, 2), 0, 0, 0)));
    }

    #[test]
    fn a_typed_setting_is_read_whole_or_left_alone() {
        // `parse_time_str` is forgiving because it reads a time out of a
        // date value; a setting cannot afford that -- `9:15amX` came back
        // as 9:00, the malformed minute falling back to zero.
        assert_eq!(parse_time_strict("6:30pm"), Some((18, 30)));
        assert_eq!(parse_time_strict("9:15am"), Some((9, 15)));
        assert_eq!(parse_time_strict("15:40"),  Some((15, 40)));
        assert_eq!(parse_time_strict("1430"),   Some((14, 30)));
        assert_eq!(parse_time_strict("9:15amX"), None);
        assert_eq!(parse_time_strict("25:00"),   None);
        assert_eq!(parse_time_strict("9:99"),    None);
        assert_eq!(parse_time_strict("9:"),      None);
        assert_eq!(parse_time_strict("zzz"),     None);
        assert_eq!(parse_time_strict(""),        None);
    }

    #[test]
    fn a_month_and_day_setting_reads_both_spellings() {
        use crate::model::MonthDay;
        assert_eq!(parse_month_day("Jun 1"),  Some(MonthDay { month: 6,  day: 1 }));
        assert_eq!(parse_month_day("mar 31"), Some(MonthDay { month: 3,  day: 31 }));
        assert_eq!(parse_month_day("4/1"),    Some(MonthDay { month: 4,  day: 1 }));
        assert_eq!(parse_month_day("12-25"),  Some(MonthDay { month: 12, day: 25 }));
        assert_eq!(parse_month_day("junk"),   None);
        assert_eq!(parse_month_day("13/1"),   None);
        assert_eq!(parse_month_day("Jun 32"), None);
    }

    #[test]
    fn day_and_week_of_year_count_from_january() {
        assert_eq!(day_of_year(1990, 11, 30), 334);
        assert_eq!(day_of_year(1990, 1, 1), 1);
        // A leap year puts the extra day in before March.
        assert_eq!(day_of_year(2024, 3, 1), 61);
        assert_eq!(day_of_year(2023, 3, 1), 60);
        // Whole weeks elapsed, which is what the help file's one example says.
        assert_eq!(week_of_year(1990, 11, 30), 47);
    }

    use super::*;
    use std::collections::HashSet;

    /// The column heads of a section, in order, for the placement tests.
    fn heads(s: &Section) -> Vec<&str> {
        s.columns.iter().map(|c| c.name.as_str()).collect()
    }

    /// A column with a head id of its own, for the linkage tests.
    fn col_named(id: usize, name: &str, cat_id: usize) -> Column {
        Column { id, name: name.to_string(), cat_id, width: 12,
                 format: ColFormat::NameOnly, date_fmt: None, linked: true }
    }

    /// `parse_date_token` reads today from the clock, so these check the shape
    /// of the answer against today rather than against a date written down:
    /// a fixture date would have to be injected through `today()`, which every
    /// other date path also calls, and the arithmetic being checked here is
    /// `date_add_days`/`date_add_months`, both already covered elsewhere.
    fn tok(s: &str) -> Option<chrono::NaiveDate> {
        let (y, m, d) = parse_date_token(s)?;
        chrono::NaiveDate::from_ymd_opt(y, m, d)
    }

    #[test]
    fn token_dates_step_from_today() {
        use chrono::Datelike;
        let (y, m, d) = today();
        let today_d = chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert_eq!(tok("t"), Some(today_d));
        assert_eq!(tok("t+1"), Some(today_d + chrono::Duration::days(1)));
        assert_eq!(tok("t-7"), Some(today_d - chrono::Duration::days(7)));
        assert_eq!(tok("w+2"), Some(today_d + chrono::Duration::days(14)));
        assert_eq!(tok("w-1"), Some(today_d - chrono::Duration::days(7)));
        // Months and years clamp the day into the target month, as `a month`
        // does; it is the same helper underneath.
        assert_eq!(tok("m+5").map(|x| (x.year(), x.month())),
                   Some({ let (a, b, _) = date_add_months(y, m, d, 5); (a, b) }));
        assert_eq!(tok("y+1").map(|x| x.year()), Some(y + 1));
        assert_eq!(tok("y-1").map(|x| x.year()), Some(y - 1));
        assert_eq!(tok("T+1"), tok("t+1"), "anchors are case-insensitive");
    }

    #[test]
    fn month_bounds_land_on_the_first_and_the_last() {
        use chrono::Datelike;
        let (y, m, _) = today();
        let mb = tok("mb").unwrap();
        assert_eq!((mb.year(), mb.month(), mb.day()), (y, m, 1));
        let me = tok("me").unwrap();
        assert_eq!((me.year(), me.month(), me.day()), (y, m, days_in_month(y, m)));
        // Stepping is by whole months from the first, so a long month does not
        // drag a short one back: `mb+1` is the 1st whatever today's day is.
        assert_eq!(tok("mb+1").unwrap().day(), 1);
        assert_eq!(tok("mb-1").unwrap().day(), 1);
        let prev = tok("me-1").unwrap();
        assert_eq!(prev.day(), days_in_month(prev.year(), prev.month()));
    }

    #[test]
    fn a_token_without_a_sign_is_not_a_token() {
        // `w`, `m` and `y` need an offset; `t`, `mb` and `me` stand alone.
        for s in ["w", "m", "y", "t7", "t+", "t+x", "t++1", "my", "mb1", ""] {
            assert_eq!(tok(s), None, "{s:?} should not parse as a token");
        }
        for s in ["t", "mb", "me"] {
            assert!(tok(s).is_some(), "{s:?} should stand alone");
        }
    }

    /// The reason the token block sits where it does in `parse_date_input`.
    /// Each of these parsed before it was added -- into an hour, off today --
    /// so a regression here is silent and plausible rather than an error.
    #[test]
    fn token_dates_beat_the_time_fallback() {
        use chrono::Datelike;
        let (y, m, d) = today();
        for (s, want) in [("t-7", date_add_days(y, m, d, -7)),
                          ("w+2", date_add_days(y, m, d, 14))] {
            let got = parse_date_input(s, &DateFmtCode::MMDDYY, &Default::default()).unwrap();
            assert_eq!((got.0, got.1, got.2), want, "{s:?} read as a date");
            assert_eq!((got.3, got.4, got.5), (0, 0, 0), "{s:?} left no time");
        }
        // And a time after a token is still a time.
        let got = parse_date_input("t+1 3pm", &DateFmtCode::MMDDYY, &Default::default()).unwrap();
        let (ty, tm, td) = date_add_days(y, m, d, 1);
        assert_eq!((got.0, got.1, got.2, got.3), (ty, tm, td, 15));
        // Words still win: `tomorrow` is not `t` with "omorrow" after it.
        let got = parse_date_input("tomorrow", &DateFmtCode::MMDDYY, &Default::default()).unwrap();
        assert_eq!((got.0, got.1, got.2), date_add_days(y, m, d, 1));
        let _ = chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap().year();
    }

    /// The point of `parse_token_bound`: the same text the value parser already
    /// understood, landing on a bound that is re-read every render instead of
    /// one frozen when it was typed.  `t+1` reached `DateBound::Absolute`
    /// before this went in, so the regression would again be a working field
    /// that quietly stops following the clock.
    #[test]
    fn token_bounds_float_rather_than_freezing() {
        use OffsetUnit::*;
        let b = |s: &str| parse_date_bound(s, &DateFmtCode::MMDDYY, &Default::default());
        assert!(matches!(b("t"),   Some(DateBound::Today)));
        assert!(matches!(b("t+1"), Some(DateBound::Offset { n:  1, unit: Days })));
        assert!(matches!(b("t-7"), Some(DateBound::Offset { n: -7, unit: Days })));
        assert!(matches!(b("w-2"), Some(DateBound::Offset { n: -2, unit: Weeks })));
        assert!(matches!(b("m+5"), Some(DateBound::Offset { n:  5, unit: Months })));
        assert!(matches!(b("y-1"), Some(DateBound::Offset { n: -1, unit: Years })));
        // The caller lowers and trims, so neither reaches the parser raw.
        assert!(matches!(b("  T+1 "), Some(DateBound::Offset { n: 1, unit: Days })));
    }

    #[test]
    fn a_bare_unit_is_no_bound_and_the_month_edges_still_freeze() {
        let b = |s: &str| parse_date_bound(s, &DateFmtCode::MMDDYY, &Default::default());
        for s in ["w", "m", "y", "t+", "t+x", "my"] {
            assert!(b(s).is_none(), "{s:?} should not be a bound");
        }
        // `mb` and `me` have no floating bound to map onto -- that would be two
        // new variants in an enum the save file carries -- so they go on to the
        // value parser and freeze.  Still a usable bound, just a fixed one.
        for s in ["mb", "me", "mb-1", "me-1"] {
            let (ty, tm, td) = parse_date_token(s).unwrap();
            let want = chrono::NaiveDate::from_ymd_opt(ty, tm, td).unwrap();
            match b(s) {
                Some(DateBound::Absolute(got)) => assert_eq!(got, want, "{s:?}"),
                _ => panic!("{s:?} should freeze to an absolute date"),
            }
        }
    }

    /// A column list belonging to the view is moved down into the sections.
    ///
    /// The one view-wide list behaved exactly as a fully linked set of
    /// copies, so that is what it has to become: every section gets the lot,
    /// every copy linked, and the view's own list emptied so the migration
    /// cannot run a second time over the same view.
    #[test]
    fn a_legacy_column_list_moves_down_into_the_sections() {
        let mut app = App::new();
        app.view.sections.push(app.view.sections[0].clone());
        app.view.columns    = vec![col_named(7, "A", 1), col_named(8, "B", 2)];
        app.view.left_count = 1;
        migrate_view_columns(&mut app.view);

        assert!(app.view.columns.is_empty(), "the legacy list is emptied");
        assert_eq!(app.view.left_count, 0);
        for sec in &app.view.sections {
            assert_eq!(sec.columns.iter().map(|c| c.id).collect::<Vec<_>>(), vec![7, 8]);
            assert_eq!(sec.left_count, 1);
            assert!(sec.columns.iter().all(|c| c.linked), "migrated columns are linked");
        }

        // Emptied means idempotent: a second pass finds nothing to move and
        // cannot overwrite a section that has since diverged.
        app.view.sections[1].columns[0].width = 40;
        migrate_view_columns(&mut app.view);
        assert_eq!(app.view.sections[1].columns[0].width, 40);
    }

    /// An edit travels to the columns that share the head *and* say yes.
    ///
    /// Agenda's rule is "columns in other sections with same head", so the
    /// group is derived each time from the head and the flag rather than
    /// stored: an unlinked column is not in it at either end, and a column
    /// under a different head is not in it however linked it says it is.
    #[test]
    fn a_linked_edit_reaches_the_same_head_and_stops_at_an_unlinked_one() {
        let mut app = App::new();
        for _ in 0..3 { app.view.sections.push(app.view.sections[0].clone()); }
        for sec in &mut app.view.sections {
            sec.columns = vec![col_named(1, "Status", 50), col_named(2, "Owner", 60)];
        }
        // Section 1 unlinks its Status; section 3's Status stays linked.
        app.view.sections[1].columns[0].linked = false;

        app.cursor = CursorPos::SectionHead(0);
        app.col_cursor = 1;                       // Status, in section 0
        if let Some(c) = app.col_at_mut(0) { c.width = 40; }
        app.propagate_linked(0, 0, 50);

        assert_eq!(app.view.sections[0].columns[0].width, 40, "the edited one");
        assert_eq!(app.view.sections[1].columns[0].width, 12, "unlinked, left alone");
        assert_eq!(app.view.sections[2].columns[0].width, 40, "linked, same head");
        assert_eq!(app.view.sections[3].columns[0].width, 40, "linked, same head");
        assert!(app.view.sections.iter().all(|s| s.columns[1].width == 12),
                "a different head is a different group");

        // And an edit made *from* an unlinked column goes nowhere.
        app.cursor = CursorPos::SectionHead(1);
        if let Some(c) = app.col_at_mut(0) { c.width = 7; }
        app.propagate_linked(1, 0, 50);
        assert_eq!(app.view.sections[1].columns[0].width, 7);
        assert_eq!(app.view.sections[0].columns[0].width, 40, "unchanged by an unlinked edit");
    }

    /// Changing a linked column's head takes the whole group with it.
    ///
    /// Which is why `propagate_linked` is told the head the column had rather
    /// than reading the one it now has: the group is the one it was in.
    #[test]
    fn changing_a_linked_head_moves_the_group_to_the_new_head() {
        let mut app = App::new();
        app.view.sections.push(app.view.sections[0].clone());
        for sec in &mut app.view.sections {
            sec.columns = vec![col_named(1, "Status", 50)];
        }
        app.cursor = CursorPos::SectionHead(0);
        app.col_cursor = 1;
        if let Some(c) = app.col_at_mut(0) { c.cat_id = 99; c.name = "Phase".into(); }
        app.propagate_linked(0, 0, 50);           // the head it *had*

        for sec in &app.view.sections {
            assert_eq!(sec.columns[0].cat_id, 99);
            assert_eq!(sec.columns[0].name, "Phase");
        }
    }

    /// `Insert in: All sections` places the column by head, not by index.
    ///
    /// This is the Agenda test, transcribed.  Section 0 holds `Shared`;
    /// section 1 holds `Only2 Shared`, so `Shared` sits at a different index
    /// in each.  Adding `New` to the right of `Shared` from section 0 put it
    /// right of `Shared` in section 1 as well -- `Only2 Shared New`.  Reusing
    /// section 0's index would have given `Only2 New Shared`.
    #[test]
    fn an_all_sections_add_lands_beside_the_same_head() {
        let mut app = App::new();
        app.view.sections.push(app.view.sections[0].clone());
        app.view.sections[0].columns = vec![col_named(1, "Shared", 50)];
        app.view.sections[1].columns = vec![col_named(2, "Only2", 60),
                                            col_named(3, "Shared", 50)];
        for sec in &mut app.view.sections { sec.left_count = 0; }

        app.cursor     = CursorPos::SectionHead(0);
        app.col_cursor = 1;                       // Shared, index 0 in section 0
        let anchor = app.col_add_anchor(ColPos::Right);
        app.insert_col_all_sections(anchor, col_named(9, "New", 70));

        assert_eq!(heads(&app.view.sections[0]), ["Shared", "New"]);
        assert_eq!(heads(&app.view.sections[1]), ["Only2", "Shared", "New"],
                   "beside the head, not at section 0's index");
    }

    /// The side of the item column carries; the count does not.
    ///
    /// The second half of the same Agenda test: nothing of the other section's
    /// moved to the left of its item text.  Section 0 has one column left of
    /// the items and section 1 has none, so handing section 1 section 0's
    /// `left_count` would drag its `Shared` across -- which is the bug this
    /// replaced.
    #[test]
    fn an_all_sections_add_leaves_each_sections_own_split_alone() {
        let mut app = App::new();
        app.view.sections.push(app.view.sections[0].clone());
        app.view.sections[0].columns = vec![col_named(1, "Lft", 80),
                                            col_named(2, "Shared", 50)];
        app.view.sections[0].left_count = 1;
        app.view.sections[1].columns = vec![col_named(3, "Shared", 50)];
        app.view.sections[1].left_count = 0;

        app.cursor     = CursorPos::SectionHead(0);
        app.col_cursor = 2;                       // Shared, on section 0's right side
        let anchor = app.col_add_anchor(ColPos::Right);
        assert!(!anchor.left_side, "added on the right");
        app.insert_col_all_sections(anchor, col_named(9, "New", 70));

        assert_eq!(app.view.sections[0].left_count, 1, "its own split, unchanged");
        assert_eq!(app.view.sections[1].left_count, 0, "not given section 0's count");

        // And a left-side add raises the count only where the head is found.
        // Section 1 has no `Lft`, so it gets the column against its item
        // column on the right and its split is left alone -- see
        // `an_all_sections_add_does_not_push_a_section_that_lacks_the_head`.
        app.col_cursor = 1;                       // Lft, on section 0's left side
        let anchor = app.col_add_anchor(ColPos::Right);
        assert!(anchor.left_side, "a neighbour on the left puts it on the left");
        app.insert_col_all_sections(anchor, col_named(10, "New2", 90));
        assert_eq!(app.view.sections[0].left_count, 2, "the head was here");
        assert_eq!(app.view.sections[1].left_count, 0, "and not here");
    }

    /// The side carries only as far as the head does.
    ///
    /// Agenda, verified: a view with `When Done | item | Entry` in one section
    /// and nothing left of the item column in the other put a column added
    /// beside `When` at `| item | Done Entry` in the second -- against the
    /// item column on its *right*, leaving that section's split alone. An
    /// earlier reading carried the side regardless, which pushed a column
    /// across the item text in a section the user had never touched.
    #[test]
    fn an_all_sections_add_does_not_push_a_section_that_lacks_the_head() {
        let mut app = App::new();
        app.view.sections.push(app.view.sections[0].clone());
        app.view.sections[0].columns = vec![col_named(1, "When", 80),
                                            col_named(2, "Entry", 50)];
        app.view.sections[0].left_count = 1;      // When is left of the items
        app.view.sections[1].columns = vec![col_named(3, "Entry", 50)];
        app.view.sections[1].left_count = 0;      // and section 1 has nothing there

        app.cursor     = CursorPos::SectionHead(0);
        app.col_cursor = 1;                       // When
        let anchor = app.col_add_anchor(ColPos::Right);
        assert!(anchor.left_side);
        app.insert_col_all_sections(anchor, col_named(9, "Done", 70));

        assert_eq!((heads(&app.view.sections[0]), app.view.sections[0].left_count),
                   (vec!["When", "Done", "Entry"], 2), "beside When, on the left");
        assert_eq!((heads(&app.view.sections[1]), app.view.sections[1].left_count),
                   (vec!["Done", "Entry"], 0), "against the item column, on the right");
    }

    /// The column cursor is a slot counted from the right, and a row move
    /// carries that slot.
    ///
    /// Agenda, verified on the same pair of sections. Counting from the left
    /// would send the item column to `Entry` and `Done` to `Done`; counting
    /// from the right sends them to `Done` and to the item column, which is
    /// what Agenda does. The two agree whenever the sections are the same
    /// width, which is how a first test missed the difference entirely.
    #[test]
    fn a_row_move_carries_the_column_slot_counted_from_the_right() {
        let mut app = App::new();
        app.view.sections.push(app.view.sections[0].clone());
        app.view.sections[0].columns = vec![col_named(1, "When", 80),
                                            col_named(2, "Done", 70),
                                            col_named(3, "Entry", 50)];
        app.view.sections[0].left_count = 2;      // When Done | item | Entry
        app.view.sections[1].columns = vec![col_named(4, "Done", 70),
                                            col_named(5, "Entry", 50)];
        app.view.sections[1].left_count = 0;      // item | Done Entry

        let wide   = app.view.sections[0].clone();
        let narrow = app.view.sections[1].clone();
        // col_cursor: 0 = item column, 1..=n = columns[c-1].
        let slot = |c| col_slot_from_right(&wide, c);
        assert_eq!((slot(1), slot(2), slot(0), slot(3)), (3, 2, 1, 0),
                   "When, Done, item, Entry");

        // What each of those slots names in the narrower section.
        let at = |s| col_cursor_at_slot(&narrow, s);
        assert_eq!(at(3), 0, "no fourth slot: clamps to the item column");
        assert_eq!(at(2), 0, "the item column");
        assert_eq!(at(1), 1, "Done");
        assert_eq!(at(0), 2, "Entry");
    }

    /// A slot the narrower section cannot show survives the trip through it.
    ///
    /// Agenda, verified: down from `When` shows the item column, and back up
    /// returns to `When` rather than to `Done`. A deliberate move rewrites the
    /// goal, so after stepping sideways the same screen position goes back up
    /// to `Done` instead.
    #[test]
    fn a_clamped_column_slot_is_remembered_until_a_deliberate_move() {
        let mut app = App::new();
        app.view.sections.push(app.view.sections[0].clone());
        app.view.sections[0].columns = vec![col_named(1, "When", 80),
                                            col_named(2, "Done", 70),
                                            col_named(3, "Entry", 50)];
        app.view.sections[0].left_count = 2;
        app.view.sections[1].columns = vec![col_named(4, "Done", 70),
                                            col_named(5, "Entry", 50)];
        app.view.sections[1].left_count = 0;

        app.cursor = CursorPos::SectionHead(0);
        app.set_col_cursor(1);                    // When, slot 3
        assert_eq!(app.col_goal, 3);

        app.cursor = CursorPos::SectionHead(1);   // a row move, so: carry
        app.carry_col_cursor();
        assert_eq!(app.col_cursor, 0, "clamped to the item column");
        assert_eq!(app.col_goal, 3, "but the slot is still wanted");

        app.cursor = CursorPos::SectionHead(0);
        app.carry_col_cursor();
        assert_eq!(app.col_cursor, 1, "back on When, not on Done");

        // A deliberate sideways move rewrites the goal, and then the same
        // position in the narrow section goes back up somewhere else.
        app.cursor = CursorPos::SectionHead(1);
        app.carry_col_cursor();
        app.set_col_cursor(0);                    // step onto the item column
        assert_eq!(app.col_goal, 2);
        app.cursor = CursorPos::SectionHead(0);
        app.carry_col_cursor();
        assert_eq!(app.col_cursor, 2, "slot 2 is Done now, not When");
    }

    /// A head the other section hasn't got leaves nothing to sit beside.
    ///
    /// Reachable once a column can be unlinked or added to one section alone.
    /// Agenda's behaviour here was not tested, so the column goes against the
    /// item column on its own side -- keeping the side, which was verified,
    /// and declining to guess the rest.
    #[test]
    fn an_add_beside_a_head_the_other_section_lacks_falls_back_to_the_item_column() {
        let mut app = App::new();
        app.view.sections.push(app.view.sections[0].clone());
        app.view.sections[0].columns = vec![col_named(1, "Only0", 80),
                                            col_named(2, "Shared", 50)];
        app.view.sections[1].columns = vec![col_named(3, "Shared", 50)];
        for sec in &mut app.view.sections { sec.left_count = 0; }

        app.cursor     = CursorPos::SectionHead(0);
        app.col_cursor = 1;                       // Only0, which section 1 lacks
        let anchor = app.col_add_anchor(ColPos::Right);
        app.insert_col_all_sections(anchor, col_named(9, "New", 70));

        assert_eq!(heads(&app.view.sections[0]), ["Only0", "New", "Shared"]);
        assert_eq!(heads(&app.view.sections[1]), ["New", "Shared"],
                   "against the item column, on the same side");
        assert_eq!(app.view.sections[1].left_count, 0);
    }

    /// Why the token block sits below the keyword and weekday tables rather
    /// than above them: every one of these starts with an anchor letter.
    #[test]
    fn the_words_outrank_the_tokens_in_a_bound() {
        use OffsetUnit::*;
        let b = |s: &str| parse_date_bound(s, &DateFmtCode::MMDDYY, &Default::default());
        assert!(matches!(b("today"),     Some(DateBound::Today)));
        assert!(matches!(b("tomorrow"),  Some(DateBound::Tomorrow)));
        assert!(matches!(b("yesterday"), Some(DateBound::Yesterday)));
        assert!(matches!(b("tues"),      Some(DateBound::Weekday(chrono::Weekday::Tue))));
        assert!(matches!(b("mon"),       Some(DateBound::Weekday(chrono::Weekday::Mon))));
        assert!(matches!(b("wed"),       Some(DateBound::Weekday(chrono::Weekday::Wed))));
        // The signed spelling the field already took is untouched, and is the
        // one a token round-trips to when the dialog is reopened.
        assert!(matches!(b("+7d"), Some(DateBound::Offset { n: 7, unit: Days })));
        assert_eq!(format_date_bound(&b("t+1").unwrap()), "+1d");
        assert_eq!(format_date_bound(&b("t").unwrap()),   "today");
    }

    /// Item > Reposition rests on `section_item_indices_sorted` being stable.
    ///
    /// The comparator answers Equal for any pair it cannot tell apart, so items
    /// it ties come out in the order they sit in `self.items` -- the order
    /// Reposition exists to set.  A section sorted on a date category keeps the
    /// items carrying no such date in a block at one end, and arranging that
    /// block by hand is the only ordering it will ever have.
    ///
    /// The fixture is deliberately 32 items in two key groups rather than a
    /// couple of tied ones: `sort_unstable_by` leaves a short run alone and
    /// leaves an all-equal run of any length alone, so a smaller case would
    /// pass whether the sort were stable or not.  At this size it does permute
    /// within a group, which is the regression this is here to catch.
    #[test]
    fn a_sorted_section_keeps_tied_items_in_physical_order() {
        const N: usize = 32;

        let mut app = App::new();
        let sec_cat = app.view.sections[0].cat_id;
        let when = flatten_cats(&app.categories).iter()
            .find(|c| c.name == "When").map(|c| c.id).expect("the When category");

        // Sorted on a date category half the items are not assigned to.  Within
        // each half every pair is Equal -- the key is the category, not the
        // value -- so only stability decides the order inside a half.
        app.view.sections[0].primary_on     = SortOn::Category;
        app.view.sections[0].primary_cat_id = Some(when);
        app.view.sections[0].primary_na     = SortNa::Bottom;

        for i in 0..N {
            let mut values = HashMap::new();
            values.insert(sec_cat, String::new());
            if i % 2 == 0 { values.insert(when, "01/02/03".to_string()); }
            app.items.push(Item {
                id: 100 + i, text: format!("item {i}"), values,
                cond_cats: HashSet::new(), note: String::new(), note_file: String::new(),
            });
        }

        let order = |app: &App| {
            section_item_indices_sorted(&app.items, &app.view, 0, &app.categories)
                .iter().map(|&gi| app.items[gi].id).collect::<Vec<_>>()
        };
        let dated:   Vec<usize> = (0..N).filter(|i| i % 2 == 0).map(|i| 100 + i).collect();
        let undated: Vec<usize> = (0..N).filter(|i| i % 2 == 1).map(|i| 100 + i).collect();
        let expect   = [dated.clone(), undated.clone()].concat();
        assert_eq!(order(&app), expect, "ties must come out in physical order");

        // Exactly what one move step does, to two items in the undated block.
        app.items.swap(1, 3);
        let mut swapped = undated.clone();
        swapped.swap(0, 1);
        assert_eq!(order(&app), [dated, swapped].concat(),
                   "a reposition inside a tied block must show through the sort");
    }
}
