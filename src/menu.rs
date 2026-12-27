/// Action executed when a sub-menu item is selected.
#[derive(Clone, Copy, PartialEq)]
pub enum MenuAction {
    Noop,
    Quit,
    About,
    ColumnAdd,
    ColumnDelete,              // was ColumnRemove, and labelled Remove
    ColumnProperties,
    ColumnReposition,          // was ColumnMove
    SectionAdd,
    SectionRemove,
    ViewManager,               // F8, the View Manager popup
    ViewAdd,
    ViewProperties,
    CategoryManager,           // F9, the Category Manager screen
    CategoryReposition,
    FileSave,
    FileProperties,
    Customize,
    PrintFinal,
    Undo,
    Redo,
    Edit,
    Note,
    Find,
    Properties,
    Choices,                   // F3
    Delete,
    Duplicate,
    Discard,
    BrkAssign,
    Reposition,
    MarkDone,                  // F4
}

pub struct SubSubItem {
    pub label:       &'static str,
    pub description: &'static str,
    /// The key that does this same thing without the menu, as the panel shows
    /// it on the right, or empty where there is none.
    pub key:         &'static str,
    pub action:      MenuAction,
}

pub struct SubItem {
    pub label:       &'static str,
    pub description: &'static str,
    /// The key that does this same thing without the menu, as the panel shows
    /// it on the right, or empty where there is none.
    ///
    /// Most of these are empty, and truthfully so: a menu entry and the
    /// nearest key often differ.  Only a key that does the same thing goes
    /// here.
    ///
    /// Menu > View > Column > Properties used to be the example of that, and
    /// was really an example of a bug: it opened the column *form* while F6 on
    /// a column opened the column properties dialog, two boxes of one title.
    /// Agenda has one -- "F10 View Column Properties ... SHORTCUT Highlight the
    /// column head and press F6 (PROPS)" -- so the entry opens that one now,
    /// and names F6 as the key that does the same thing.
    pub key:         &'static str,
    pub action:      MenuAction,
    pub children:    Option<&'static [SubSubItem]>,
}

pub struct TopItem {
    pub label: &'static str,
    pub sub:   &'static [SubItem],
}

/// The marker a label may put before the letter that picks it, where that
/// letter is not the first one.
///
/// `"E&xit beeswax"` is drawn `Exit beeswax` with the x underlined, and x is
/// what chooses it from an open panel.  Every other entry in these tables goes
/// unmarked and is picked by its first letter, which is the usual case and
/// needs saying nowhere.  The marker is never drawn.
pub const PICK_MARK: char = '&';

/// A label split for drawing: what comes before the picking letter, that letter,
/// and what comes after.  The marker is in none of the three.
pub fn split_pick(label: &str) -> (&str, &str, &str) {
    let (head, rest) = match label.find(PICK_MARK) {
        Some(i) => (&label[..i], &label[i + PICK_MARK.len_utf8()..]),
        None    => ("", label),
    };
    let n = rest.chars().next().map(char::len_utf8).unwrap_or(0);
    (head, &rest[..n], &rest[n..])
}

/// The letter that picks this entry, upper-cased, or nothing for an empty
/// label.  The one place that decides, so the panel cannot underline a letter
/// that does not choose.
pub fn pick_letter(label: &str) -> Option<char> {
    split_pick(label).1.chars().next().map(|c| c.to_ascii_uppercase())
}

/// The label as it is drawn, with the marker gone.
pub fn pick_text(label: &str) -> String {
    let (head, pick, tail) = split_pick(label);
    format!("{head}{pick}{tail}")
}

/// How many columns the label takes on the screen.  One less than the string
/// where a marker is standing in it.
pub fn pick_width(label: &str) -> usize {
    label.chars().count() - usize::from(label.contains(PICK_MARK))
}

// ── View screen sub-menus ─────────────────────────────────────────────────────

static FILE_SUB: &[SubItem] = &[
    SubItem { label: "Save",        description: "Save current work to disk",                key: "Ctrl+S",   action: MenuAction::FileSave,       children: None },
    // Print and Properties both want a P.  Print keeps it, as a File menu
    // always gives it to Print, and Properties is picked by its i.
    //
    // Neither carries the ellipsis an entry that opens a box conventionally
    // has.  Four entries had one, and several that open a box just as squarely
    // had not -- Customize, both Adds, and the two Properties below -- so the
    // mark said nothing about which entries open a box.  They all come off
    // until there is a rule worth applying evenly.
    SubItem { label: "Print",          description: "Print the current view to a file",        key: "Ctrl+P",   action: MenuAction::PrintFinal,     children: None },
    SubItem { label: "Propert&ies",    description: "View or change file properties",          key: "",         action: MenuAction::FileProperties, children: None },
    // Picked by the x of Exit rather than the E, which is how a File menu has
    // spelled this since DOS.  Nothing else in this panel wants an E, so the
    // convention is speaking here and not a collision -- though the Edit menu
    // on the bar above does want one, and has it.
    SubItem { label: "E&xit beeswax", description: "Leave beeswax, asking about unsaved work",  key: "Ctrl+Q",   action: MenuAction::Quit,           children: None },
];

// The generic editor verbs, every one of which already works and already has a
// key to put in the right-hand column.  They are generic on purpose: what each
// one edits is whatever the cursor is on, which is why Properties lives here
// and not under Item.  F6 is three dialogs -- section, item, column on the View
// screen, category in the Category Manager -- and an Item menu could only
// honestly name one of them.
static EDIT_SUB: &[SubItem] = &[
    SubItem { label: "Undo",           description: "Undo the last change",                    key: "Ctrl+Z",  action: MenuAction::Undo,       children: None },
    SubItem { label: "Redo",           description: "Redo the change just undone",             key: "Ctrl+R",  action: MenuAction::Redo,       children: None },
    // Delete keeps the D a Delete entry has always had, so Duplicate is picked
    // by the l of Dup&licate.  It had the p, which collided with nothing, but
    // Print and Reposition hold that letter in other panels and a third claim
    // on it is a collision waiting for whichever entry is added next; the l is
    // spoken for nowhere but Tools > Launch.  An l is barred only on the bar
    // itself, where it would swallow the quick add that Alt+l is -- a panel is
    // already open by the time its letters are read, and nothing in a panel
    // walks by h/j/k/l.
    SubItem { label: "Delete",         description: "Delete whatever the cursor is on",        key: "x",       action: MenuAction::Delete,    children: None },
    SubItem { label: "Dup&licate",     description: "Make a copy just after this one",         key: "",        action: MenuAction::Duplicate, children: None },
    SubItem { label: "Edit",           description: "Edit whatever the cursor is on",          key: "F2",      action: MenuAction::Edit,       children: None },
    SubItem { label: "Choices",        description: "Pick a value or category for this row",  key: "F3",      action: MenuAction::Choices,    children: None },
    SubItem { label: "Note",           description: "Open the note for this item in $EDITOR",  key: "F5",      action: MenuAction::Note,       children: None },
    SubItem { label: "Mark",           description: "Mark a row, or every item in a section",  key: "F7",      action: MenuAction::Noop,       children: None },
    SubItem { label: "Find",           description: "Search forward for matching text",        key: "/",       action: MenuAction::Find,       children: None },
    SubItem { label: "Propert&ies",    description: "View or change properties of this row",   key: "F6",      action: MenuAction::Properties, children: None },
];

// Properties used to head this list.  It went to the Edit menu, where the key
// behind it already lived; what is left here is Agenda's assignment model,
// which is beeswax's own subject rather than any editor's.
//
// Two entries left as well.  MakeAssign was F3 in the main column, which is
// the main-column half of Edit > Choices -- one key named twice.  Undisc was
// a name for taking a discard back, which is what Edit > Undo does within a
// session, and a trash that outlives one is not a thing the file format has.
static ITEM_SUB: &[SubItem] = &[
    // Picked by the o of D&one, the D belonging to Discard below.
    SubItem { label: "D&one",       description: "Mark the item done, or clear it again",     key: "F4",       action: MenuAction::MarkDone,   children: None },
    SubItem { label: "Discard",     description: "Discard the item from the file entirely",  key: "X",        action: MenuAction::Discard,    children: None },
    SubItem { label: "BrkAssign",   description: "Drop the item from this section, as Edit > Delete does", key: "x", action: MenuAction::BrkAssign, children: None },
    SubItem { label: "Re&position", description: "Move the item up or down its section",     key: "",         action: MenuAction::Reposition, children: None },
    SubItem { label: "Alarm",       description: "Set or edit an alarm for this item",      key: "",         action: MenuAction::Noop, children: None },
];

// One Category menu for every screen, as there is one bar.  Reposition is the
// Category Manager's and dims elsewhere; Manager is the way in and dims there,
// F9 shutting that screen rather than opening it.
//
// The three Noops in the middle were two sets of three until the bars merged:
// on the View screen they named Agenda's commands for the item's *assignment*
// to a category, in the Category Manager the category itself.  Nothing
// implements either, so the wording here is the Manager's, the more general of
// the two -- and the distinction has to come back when they are written.
static CATEGORY_SUB: &[SubItem] = &[
    SubItem { label: "Manager",     description: "Open the Category Manager",                           key: "F9", action: MenuAction::CategoryManager, children: None },
    SubItem { label: "Propert&ies", description: "View or change category properties",                  key: "",   action: MenuAction::Noop,            children: None },
    SubItem { label: "Add",         description: "Add a new category",                                  key: "",   action: MenuAction::Noop,            children: None },
    SubItem { label: "Discard",     description: "Discard the current category",                        key: "",   action: MenuAction::Noop,            children: None },
    SubItem { label: "Re&position", description: "Move the category up or down, or in and out a level", key: "",   action: MenuAction::CategoryReposition, children: None },
];

// Properties is picked by the i of Propert&ies, as it is on every other panel
// that has one.  It had the P here and in Category below, the only two of the
// five that did; File gave its P to Print and the rest followed, and these two
// were simply missed.  Nothing in either panel wants an I.
static COLUMN_SUB: &[SubSubItem] = &[
    SubSubItem { label: "Propert&ies", description: "View or change column properties",        key: "F6", action: MenuAction::ColumnProperties },
    SubSubItem { label: "Add",         description: "Add a new column to the view",            key: "",   action: MenuAction::ColumnAdd },
    SubSubItem { label: "Remove",      description: "Remove the current column from the view", key: "",   action: MenuAction::ColumnDelete },
    SubSubItem { label: "Re&position", description: "Move the current column left or right",   key: "",   action: MenuAction::ColumnReposition },
];

// Remove keeps its own R in both panels.  Reposition wanted that letter in the
// Column panel, which is the only one holding both -- so Reposition took the p
// of Re&position instead, in all three panels that have one, rather than one
// label answering to two letters depending on which panel it was read in.
static SECTION_SUB: &[SubSubItem] = &[
    SubSubItem { label: "Add",    description: "Add a new section to the view",            key: "",  action: MenuAction::SectionAdd },
    SubSubItem { label: "Remove", description: "Remove the current section from the view", key: "x", action: MenuAction::SectionRemove },
];

static VIEW_SUB: &[SubItem] = &[
    SubItem { label: "Manager",     description: "Browse, reorder and select among all views", key: "F8",    action: MenuAction::ViewManager,     children: None },
    SubItem { label: "Propert&ies", description: "View or change view properties",          key: "",         action: MenuAction::ViewProperties, children: None },
    SubItem { label: "Add",         description: "Add a new view",                          key: "",         action: MenuAction::ViewAdd, children: None },
    SubItem { label: "Discard",     description: "Discard the current view",                key: "",         action: MenuAction::Noop, children: None },
    SubItem { label: "Column",      description: "Edit view column definitions",            key: "",         action: MenuAction::Noop, children: Some(COLUMN_SUB) },
    SubItem { label: "Section",     description: "Edit view section definitions",           key: "",         action: MenuAction::Noop, children: Some(SECTION_SUB) },
];

static UTILITIES_SUB: &[SubItem] = &[
    SubItem { label: "Customize",   description: "Customize beeswax settings",               key: "",         action: MenuAction::Customize, children: None },
    SubItem { label: "Execute",     description: "Execute a macro",                         key: "",         action: MenuAction::Noop, children: None },
    SubItem { label: "Show",        description: "Show system or beeswax information",       key: "",         action: MenuAction::Noop, children: None },
    SubItem { label: "Questions",   description: "Answer beeswax setup questions",           key: "",         action: MenuAction::Noop, children: None },
    SubItem { label: "Trash",       description: "Empty the trash",                         key: "",         action: MenuAction::Noop, children: None },
    SubItem { label: "Launch",      description: "Launch another program",                  key: "",         action: MenuAction::Noop, children: None },
];

// Opened by Alt+p, not Alt+h.  The four quick adds have h, j, k and l, and
// `open_menu_at` is tried before them, so a menu picked by one of those letters
// would take the chord and the add would stop happening with nothing to say so.
// Naming this menu Help did exactly that until the test below was written.
//
// It held the e for two commits.  The Edit menu wants that letter far more --
// nobody drives a Help menu from the keyboard -- and p came free when Print
// moved into File, so Help has it now.
static HELP_SUB: &[SubItem] = &[
    SubItem { label: "Context",       description: "Help for whatever the cursor is on",                        key: "F1", action: MenuAction::Noop,  children: None },
    SubItem { label: "About beeswax", description: "What beeswax is, where it lives, and which version this is", key: "",   action: MenuAction::About, children: None },
];

/// The menu bar, and the only one: the same seven names on every screen, with
/// the entries under them going live or dim according to where the cursor is
/// and which screen is showing.
///
/// It was two bars until now -- the View screen's seven and the Category
/// Manager's five, which had a Return menu of its own holding one entry.  A bar
/// that changes shape underneath you is a bar you have to read again each time,
/// and a Return menu was one entry saying what F9 and Esc both already do.
/// Dimming is the honest way to say an entry means nothing here, and it is what
/// the panels already did for everything beeswax has not written yet.
pub static MENU_BAR: &[TopItem] = &[
    TopItem { label: "File",        sub: FILE_SUB },
    TopItem { label: "Edit",        sub: EDIT_SUB },
    TopItem { label: "Item",        sub: ITEM_SUB },
    TopItem { label: "Category",    sub: CATEGORY_SUB },
    TopItem { label: "View",        sub: VIEW_SUB },
    TopItem { label: "Tools",       sub: UTILITIES_SUB },
    TopItem { label: "Hel&p",       sub: HELP_SUB },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A letter picks an entry out of an open panel, so no two entries of one
    /// menu may answer to the same one.
    ///
    /// Nothing else holds the tables to this.  The panels underline whatever
    /// `pick_letter` returns and `App::menu_char` takes the first entry that
    /// matches, so a second entry with the same letter would be unreachable and
    /// nothing would say so.  It is the picking letter that has to be unique,
    /// not the initial: `E&xit beeswax` answers to x, and an entry beginning
    /// with E would be no clash at all.
    #[test]
    fn menu_entry_letters_are_unique() {
        fn unique(whose: &str, labels: Vec<&str>) {
            let mut seen: Vec<char> = Vec::new();
            for label in labels {
                let pick = pick_letter(label)
                    .unwrap_or_else(|| panic!("{whose} has an entry with no name"));
                assert!(!seen.contains(&pick),
                        "{whose} has two entries picked by {pick}");
                seen.push(pick);
            }
        }

        unique("the bar", MENU_BAR.iter().map(|t| t.label).collect());
        for top in MENU_BAR {
            unique(top.label, top.sub.iter().map(|s| s.label).collect());
            for sub in top.sub {
                if let Some(children) = sub.children {
                    unique(sub.label, children.iter().map(|c| c.label).collect());
                }
            }
        }
    }

    /// Every entry named Properties is picked by the i of `Propert&ies`.
    ///
    /// Five panels have one -- File, Edit, Category, View and View > Column --
    /// and two of them held the P until this test was written.  One of those
    /// two is dim and unimplemented, so no check of behaviour can reach it by
    /// any key: this is the only thing that holds it to the rule.
    #[test]
    fn properties_is_always_picked_by_its_i() {
        fn holds(whose: &str, label: &str, seen: &mut usize) {
            if pick_text(label).starts_with("Properties") {
                *seen += 1;
                assert_eq!(pick_letter(label), Some('I'),
                           "{whose} picks {} by {:?} rather than I",
                           pick_text(label), pick_letter(label));
            }
        }
        let mut seen = 0usize;
        for top in MENU_BAR {
            for sub in top.sub {
                holds(pick_text(top.label).as_str(), sub.label, &mut seen);
                for child in sub.children.unwrap_or(&[]) {
                    holds(pick_text(sub.label).as_str(), child.label, &mut seen);
                }
            }
        }
        // Or the walk could find none and pass having proved nothing.
        assert_eq!(seen, 5, "the bar should carry five Properties entries");
    }

    /// No menu may be opened by `h`, `j`, `k` or `l`.
    ///
    /// Those four are the quick adds -- a column either side, a section above
    /// or below -- and `App::open_menu_at` is tried before them, so a menu
    /// whose letter is one of the four takes the chord and the add simply
    /// stops happening: no compile error, nothing on the screen, no failing
    /// check.  Naming the Help menu Help did precisely that, which is why this
    /// test exists; it is the assertion MODKEYS finding F5 asked for.
    #[test]
    fn no_menu_is_opened_by_a_quick_add_letter() {
        for top in MENU_BAR {
            let pick = pick_letter(top.label)
                .unwrap_or_else(|| panic!("the bar has a menu with no name"));
            assert!(!matches!(pick, 'H' | 'J' | 'K' | 'L'),
                    "the bar opens {} with Alt+{}, which is a quick add",
                    pick_text(top.label), pick.to_ascii_lowercase());
        }
    }
}
