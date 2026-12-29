/// Agenda's four, in its own order.  The help file's examples:
/// `Date only`...11/30/90, `Time Date`...12:15pm 11/30/90,
/// `Date Time`...11/30/90 12:15pm, `Time only`...12:15pm.
///
/// beeswax had three, named `Date`, `Time` and `DateTime`: no way to put the
/// time before the date, which is what `Time date` is for.  The old names are
/// kept as serde aliases so files written before this still load.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DateDisplay {
    #[serde(alias = "Date")]
    DateOnly,
    DateTime,
    TimeDate,
    #[serde(alias = "Time")]
    TimeOnly,
    /// Not Agenda's: a pattern spelling out the whole value.
    ///
    /// It lives here rather than under `Date format` because it describes
    /// the whole cell, and this is the setting that says what the cell
    /// holds.  Everything below it in the box -- the clock, both
    /// separators, the day of week, the date code -- is what the pattern
    /// replaces, so choosing this takes all of them off the box.  Under
    /// `Date format` it would have had to override the setting above it,
    /// which reads as a bug rather than a rule.
    Custom(String),
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Clock { Hr12, Hr24 }

/// Agenda's twenty date format codes, and one of beeswax's own.
///
/// The help file carries a worked example for each, for 30 Nov 1990 with a
/// `/` separator; they are tabulated in the README.  The date separator is
/// what falls between the elements, so none of these spell it.
///
/// The last six are not date layouts at all: two give the day of the year,
/// two the week of the year, and two a date relative to today -- each pair
/// bare, then with its word.  Agenda writes the bare ones `<Day>#` and
/// `<Week>#`, which is what the `Bare` suffix here stands for.
///
/// A pattern of one's own is not here but on `DateDisplay`, which is the
/// setting that owns the whole cell; see its `Custom`.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DateFmtCode {
    MMDDYY,
    MMDDYYYY,
    DDMMYY,
    DDMMYYYY,
    YYMMDD,
    YYYYMMDD,
    YYDDMM,
    YYYYDDMM,
    MMMDD,
    MMMDDYY,
    MMMDDYYYY,
    DDMMM,
    DDMMMYY,
    DDMMMYYYY,
    /// `<Day>#`: 334
    DayNumBare,
    /// `Day#`: Day 334
    DayNum,
    /// `<Week>#`: 47
    WeekNumBare,
    /// `Week#`: Week 47
    WeekNum,
    /// `Relative`: next Fri
    Relative,
    /// `Relative#`: 7 days
    RelativeNum,
}

/// What falls between the elements of a date.
///
/// Agenda offers six; `None` is beeswax's own, as `Dot` and `None` are on
/// [`TimeSep`].  Not a char, because `None` is the absence of one.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DateSep {
    Slash,
    Hyphen,
    Period,
    Comma,
    Space,
    Colon,
    /// `113090`, nothing between them at all
    None,
}

impl DateSep {
    pub fn as_str(self) -> &'static str {
        match self {
            DateSep::Slash  => "/",
            DateSep::Hyphen => "-",
            DateSep::Period => ".",
            DateSep::Comma  => ",",
            DateSep::Space  => " ",
            DateSep::Colon  => ":",
            DateSep::None   => "",
        }
    }
}

/// What falls between the hour and the minute.
///
/// Agenda offers two, `Colon`...1:30 and `HM`...1h30m.  The dot and running
/// them together are beeswax's own.  Not a char, because `hm` is a rendering
/// rather than a separator, and a char could not hold it.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum TimeSep {
    Colon,
    Dot,
    /// `1h30m`
    HM,
    /// `130`, nothing between them at all
    None,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DateFmt {
    pub display:   DateDisplay,
    pub show_dow:  bool,
    pub clock:     Clock,
    pub code:      DateFmtCode,
    pub show_ampm: bool,
    #[serde(deserialize_with = "date_sep_compat")]
    pub date_sep:  DateSep,
    #[serde(deserialize_with = "time_sep_compat")]
    pub time_sep:  TimeSep,
}

/// Read `date_sep` whether it was written as a `DateSep` or as the bare char
/// it used to be.  The twin of `time_sep_compat` below, and there for the
/// same reason: `(none)` cannot be a char, so the type had to change.
fn date_sep_compat<'de, D>(d: D) -> Result<DateSep, D::Error>
where D: serde::Deserializer<'de> {
    use serde::Deserialize;
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either { New(DateSep), Old(char) }
    Ok(match Either::deserialize(d)? {
        Either::New(t)   => t,
        Either::Old('-') => DateSep::Hyphen,
        Either::Old('.') => DateSep::Period,
        Either::Old(',') => DateSep::Comma,
        Either::Old(' ') => DateSep::Space,
        Either::Old(':') => DateSep::Colon,
        Either::Old(_)   => DateSep::Slash,
    })
}

/// Read `time_sep` whether it was written as a `TimeSep` or as the bare char
/// it used to be.
///
/// Without this every .bwx file written before `hm` existed would stop
/// loading, because serde cannot read `':'` back as an enum.  The rename of
/// `DateDisplay`'s variants is covered by aliases; this is the one change
/// that needed real work to stay compatible.
fn time_sep_compat<'de, D>(d: D) -> Result<TimeSep, D::Error>
where D: serde::Deserializer<'de> {
    use serde::Deserialize;
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either { New(TimeSep), Old(char) }
    Ok(match Either::deserialize(d)? {
        Either::New(t) => t,
        Either::Old('.') => TimeSep::Dot,
        // The old cycler could reach a space, which no longer has a meaning
        // of its own here; a colon is what it was before anyone cycled it.
        Either::Old(_)   => TimeSep::Colon,
    })
}

impl Default for DateFmt {
    fn default() -> Self {
        DateFmt {
            display:   DateDisplay::DateTime,
            show_dow:  false,
            clock:     Clock::Hr12,
            code:      DateFmtCode::MMDDYY,
            show_ampm: true,
            date_sep:  DateSep::Slash,
            time_sep:  TimeSep::Colon,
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
