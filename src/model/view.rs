use super::section::{Section, SortNewItems, SortOn, SortOrder, SortNa, SortSeq, FilterEntry, DateFilter};
use super::column::Column;

#[derive(Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum SectionSortMethod {
    #[default]
    None,
    CategoryOrder,
    Alphabetic,
    Numeric,
}

impl SectionSortMethod {
    pub fn label(self) -> &'static str {
        match self {
            Self::None          => "None",
            Self::CategoryOrder => "Category order",
            Self::Alphabetic    => "Alphabetic",
            Self::Numeric       => "Numeric",
        }
    }
    pub const ALL: [SectionSortMethod; 4] = [
        SectionSortMethod::None,
        SectionSortMethod::CategoryOrder,
        SectionSortMethod::Alphabetic,
        SectionSortMethod::Numeric,
    ];
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct View {
    pub id:         usize,
    pub name:       String,
    pub sections:   Vec<Section>,
    /// **Legacy, read on load and then emptied.**  Columns belong to sections
    /// now (`Section::columns`).  A file written before that holds the view's
    /// one list here; `migrate_view_columns` copies it into every section and
    /// clears this, so a view in memory past load always has it empty and the
    /// field exists only to keep old files readable.
    #[serde(default)] pub columns:    Vec<Column>,
    /// **Legacy**, the partner of `columns` above: how many of that one list
    /// were drawn left of the main column.  Migrated to `Section::left_count`.
    #[serde(default)] pub left_count: usize,
    // Display flags (all default false = "No")
    #[serde(default)] pub hide_empty_sections:  bool,
    #[serde(default)] pub hide_done_items:       bool,
    #[serde(default)] pub hide_dependent_items:  bool,
    #[serde(default)] pub hide_inherited_items:  bool,
    #[serde(default)] pub hide_column_heads:     bool,
    #[serde(default)] pub section_separators:    bool,
    #[serde(default)] pub number_items:          bool,
    // Section ordering
    #[serde(default)] pub section_sort_method: SectionSortMethod,
    #[serde(default)] pub section_sort_order:  SortOrder,
    // Saved cursor position (restored on view switch)
    #[serde(default)] pub cursor_section: usize,
    #[serde(default)] pub cursor_item:    Option<usize>,  // None = SectionHead, Some(i) = Item row
    #[serde(default)] pub cursor_col:     usize,
    // Dynamic section rules: categories whose descendants (or selves) auto-populate sections
    #[serde(default)] pub sec_subs: Vec<usize>,  // cat ID → all child cats become sections (not self)
    #[serde(default)] pub sec_all:  Vec<usize>,  // cat ID → self + all child cats become sections
    // View-level item sort defaults (used for sections that have no explicit sort of their own)
    #[serde(default)] pub sort_new:              SortNewItems,
    #[serde(default)] pub sort_primary_on:       SortOn,
    #[serde(default)] pub sort_primary_order:    SortOrder,
    #[serde(default)] pub sort_primary_na:       SortNa,
    #[serde(default)] pub sort_primary_cat_id:   Option<usize>,
    #[serde(default)] pub sort_primary_seq:      SortSeq,
    #[serde(default)] pub sort_secondary_on:     SortOn,
    #[serde(default)] pub sort_secondary_order:  SortOrder,
    #[serde(default)] pub sort_secondary_na:     SortNa,
    #[serde(default)] pub sort_secondary_cat_id: Option<usize>,
    #[serde(default)] pub sort_secondary_seq:    SortSeq,
    // View-level filter (applies to all sections, after per-section filter)
    #[serde(default)] pub filter:       Vec<FilterEntry>,
    #[serde(default)] pub date_filter:  Option<DateFilter>,
}
