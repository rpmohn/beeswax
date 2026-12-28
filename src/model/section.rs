#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Default)]
pub enum SortOn {
    #[default]
    None,
    ItemText,
    Category,
    CategoryNote,
}

impl SortOn {
    pub fn label(self) -> &'static str {
        match self {
            SortOn::None         => "None",
            SortOn::ItemText     => "Item text",
            SortOn::Category     => "Category",
            SortOn::CategoryNote => "Category note",
        }
    }
    pub const ALL: [SortOn; 4] = [SortOn::None, SortOn::ItemText, SortOn::Category, SortOn::CategoryNote];
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Default)]
pub enum SortNewItems {
    #[serde(rename = "NoAutoSort")]
    OnDemand,
    #[serde(rename = "OnAddingItem")]
    WhenEntered,
    #[default]
    OnLeavingSection,
}

impl SortNewItems {
    pub fn label(self) -> &'static str {
        match self {
            SortNewItems::OnDemand         => "On demand",
            SortNewItems::WhenEntered      => "When item is entered",
            SortNewItems::OnLeavingSection => "On leaving a section",
        }
    }
    pub const ALL: [SortNewItems; 3] = [
        SortNewItems::OnDemand, SortNewItems::WhenEntered, SortNewItems::OnLeavingSection,
    ];
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Default)]
pub enum SortOrder {
    #[default]
    Ascending,
    Descending,
}

impl SortOrder {
    pub fn label(self) -> &'static str {
        match self {
            SortOrder::Ascending  => "Ascending",
            SortOrder::Descending => "Descending",
        }
    }
    pub const ALL: [SortOrder; 2] = [SortOrder::Ascending, SortOrder::Descending];
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Default)]
pub enum SortSeq {
    #[default]
    CategoryHierarchy,
    Alphabetic,
    Numeric,
    Date,
}

impl SortSeq {
    pub fn label(self) -> &'static str {
        match self {
            SortSeq::CategoryHierarchy => "Category hierarchy",
            SortSeq::Alphabetic        => "Alphabetic",
            SortSeq::Numeric           => "Numeric",
            SortSeq::Date              => "Date",
        }
    }
    pub const ALL: [SortSeq; 4] = [SortSeq::CategoryHierarchy, SortSeq::Alphabetic, SortSeq::Numeric, SortSeq::Date];
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, Default)]
pub enum SortNa {
    #[default]
    Bottom,
    Top,
}

impl SortNa {
    pub fn label(self) -> &'static str {
        match self {
            SortNa::Bottom => "Bottom of section",
            SortNa::Top    => "Top of section",
        }
    }
    pub const ALL: [SortNa; 2] = [SortNa::Bottom, SortNa::Top];
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum FilterOp { Include, Exclude }

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct FilterEntry {
    pub cat_id: usize,
    pub op:     FilterOp,
}

/// Unit of a signed offset bound (`+7d`, `-3w`, `+1m`, `-1y`).
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum OffsetUnit { Days, Weeks, Months, Years }

impl OffsetUnit {
    pub fn suffix(self) -> char {
        match self {
            OffsetUnit::Days   => 'd',
            OffsetUnit::Weeks  => 'w',
            OffsetUnit::Months => 'm',
            OffsetUnit::Years  => 'y',
        }
    }
}

/// One endpoint of a date filter range. Absolute dates are stored as ISO-8601;
/// relative variants are re-evaluated against the system date on each render.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum DateBound {
    Absolute(chrono::NaiveDate),
    Today,
    Yesterday,
    Tomorrow,
    Weekday(chrono::Weekday),   // "Monday"–"Sunday": resolves to that day in the current week
    /// Signed offset from today: `+7d`, `-3w`, `+1m`, `-1y`.
    Offset { n: i32, unit: OffsetUnit },
}

#[derive(Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum DateFilterRange {
    #[default] Inside,
    Outside,
}

impl DateFilterRange {
    pub fn label(self) -> &'static str {
        match self {
            DateFilterRange::Inside  => "Inside range",
            DateFilterRange::Outside => "Outside range",
        }
    }
}

/// Date-range filter attached to a view or section.
/// Mirrors Agenda's Date Filter Settings dialog.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct DateFilter {
    pub cat_id:   usize,
    /// true = show items assigned to the date category (Agenda default)
    /// false = show items *not* assigned to the date category
    pub assigned: bool,
    pub start:    Option<DateBound>,
    pub end:      Option<DateBound>,
    /// Whether to show items inside or outside [start, end]. Only meaningful
    /// when at least one of start/end is Some.
    #[serde(default)] pub range: DateFilterRange,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Section {
    pub id:     usize,
    pub name:   String,
    pub cat_id: usize,   // backing category
    /// True when the section was created automatically by a Subs/All dynamic rule.
    /// Auto sections are re-synced whenever the category tree changes.
    #[serde(default)] pub auto: bool,
    #[serde(default)] pub sort_new:          SortNewItems,
    #[serde(default)] pub primary_on:        SortOn,
    #[serde(default)] pub primary_order:     SortOrder,
    #[serde(default)] pub primary_na:        SortNa,
    #[serde(default)] pub primary_cat_id:    Option<usize>,
    #[serde(default)] pub primary_seq:       SortSeq,
    #[serde(default)] pub secondary_on:      SortOn,
    #[serde(default)] pub secondary_order:   SortOrder,
    #[serde(default)] pub secondary_na:      SortNa,
    #[serde(default)] pub secondary_cat_id:  Option<usize>,
    #[serde(default)] pub secondary_seq:     SortSeq,
    #[serde(default)] pub filter:            Vec<FilterEntry>,
    #[serde(default)] pub date_filter:      Option<DateFilter>,
    /// The columns this section shows, by `Column::id`, in the order it shows
    /// them.  Empty means "not filled in yet" rather than "no columns": a
    /// section read from an older file, or just created, has none, and
    /// `App::normalize_section_cols` gives it every column in the view.
    ///
    /// Agenda gives each section its own columns and keeps the ones that share
    /// a head "linked", so a change to one is a change to all of them.  Storing
    /// ids rather than columns is how that falls out without propagation code:
    /// two sections naming the same id are looking at one `Column`, so editing
    /// it edits both, and unlinking is a clone plus a repointed id.
    #[serde(default)] pub cols:              Vec<usize>,
    /// How many of `cols` are drawn left of the main item column.  The view's
    /// own `left_count` is the seed for this and is no longer read once a
    /// section has been filled in.
    #[serde(default)] pub left_count:        usize,
}
