#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DateDisplay { Date, Time, DateTime }

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Clock { Hr12, Hr24 }

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DateFmtCode { MMDDYY, DDMMYY, YYYYMMDD }

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DateFmt {
    pub display:   DateDisplay,
    pub show_dow:  bool,
    pub clock:     Clock,
    pub code:      DateFmtCode,
    pub show_ampm: bool,
    pub date_sep:  char,
    pub time_sep:  char,
}

impl Default for DateFmt {
    fn default() -> Self {
        DateFmt {
            display:   DateDisplay::DateTime,
            show_dow:  false,
            clock:     Clock::Hr12,
            code:      DateFmtCode::MMDDYY,
            show_ampm: true,
            date_sep:  '/',
            time_sep:  ':',
        }
    }
}

/// Display format for a Standard-category column.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ColFormat {
    NameOnly,       // name of the assigned subcategory (default)
    ParentCategory, // "Parent:Name"
    Ancestor,       // immediate child of column head that is ancestor of assigned cat
    Star,           // "*" if assigned, blank if not
    YesNo,          // "Y" if assigned, "N" if not
    CategoryNote,   // one line from the category's note (notes not yet implemented)
}

impl Default for ColFormat {
    fn default() -> Self { ColFormat::NameOnly }
}

/// The width a column gets when nothing says otherwise, and the value F8
/// restores on the Width setting of the Add form and of Column Properties.
/// Agenda's F8 (DEFAULT) restores the highlighted setting to its default, so
/// the dialog's seed and the key's answer have to be the same number in one
/// place rather than two literals that can drift.
pub const DEFAULT_WIDTH: usize = 12;

/// A column lives in a section, not in a view: Agenda gives each section its
/// own, and two sections showing "the same" column are really two columns that
/// agree.  What keeps them agreeing is `linked`.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Column {
    pub id:       usize,
    pub name:     String,   // "Column head" (category name)
    pub cat_id:   usize,    // ID of the backing category
    pub width:    usize,    // default 12
    pub format:   ColFormat,         // display format for Standard columns
    pub date_fmt: Option<DateFmt>,   // Some only for Date-type backing category
    /// Whether edits to this column reach the same-headed columns in the
    /// view's other sections, and theirs reach it.
    ///
    /// Agenda's wording is the definition to hold on to: "Link this column to
    /// columns in other sections *with same head*."  So the group an edit
    /// travels to is worked out, every time, as the columns whose `cat_id`
    /// matches this one's and whose own flag is also set -- it is not a stored
    /// relation, and there is no group object.  Two columns added separately
    /// are a unit if their heads match and both say yes; one that is unlinked
    /// and later re-linked rejoins the unit it left.
    ///
    /// Defaults to true, which is both Agenda's default and what every column
    /// in a file written before sections owned their columns has to become:
    /// one view-wide list behaved exactly as a fully linked set of copies.
    #[serde(default = "linked_default")] pub linked: bool,
}

fn linked_default() -> bool { true }
