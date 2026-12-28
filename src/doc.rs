//! What a view contains, in display order, with nothing about how it is drawn.
//!
//! Until this module existed, the only way to ask what rows a view has was to
//! draw them: the renderer resolved the visible sections, the visible items,
//! the note indicators, the Done flag and the column cell values inline,
//! between the `Span` and `Line` construction it was building at the same time.
//! Printing needs the same answers and none of the drawing, so the resolving
//! moved here and the renderer became a consumer of it.
//!
//! Nothing about width, wrapping, styling, the cursor or an edit buffer belongs
//! here.  Those are the consumer's: the screen wraps item text to the terminal's
//! main column, and a printed page wraps it to the paper.

use crate::app::{
    App, cat_note_indicator, col_display_values, flatten_cats, visible_item_indices,
};

/// One item, as a view shows it.
pub struct DocItem {
    pub text: String,
    /// The item's note; empty when it has none.
    pub note: String,
    /// Assigned to the Done category.
    pub done: bool,
    /// One entry per column of the section this item is in, each holding that
    /// column's assigned values, in the same order as `DocSection::cols`.
    ///
    /// Per section rather than per view because sections do not have to show
    /// the same columns; they all do today, but a consumer that walks `cells`
    /// against the section's own list keeps working when they stop.
    ///
    /// A standard column can have several assignments and so several entries; a
    /// date column always has exactly one, the raw stored string, because
    /// formatting it needs the column's `date_fmt` and belongs to the consumer.
    pub cells: Vec<Vec<String>>,
}

impl DocItem {
    pub fn has_note(&self) -> bool {
        !self.note.is_empty()
    }
}

/// One section of a view, and the items visible in it.
pub struct DocSection {
    /// Index into `view.sections`.
    ///
    /// Not the position in this list: `hide_empty_sections` can leave gaps, and
    /// the cursor counts sections by this index rather than by where they land
    /// on the screen.
    pub idx: usize,
    /// The head as shown, filter notation included.
    pub name: String,
    /// Note indicator for the backing category: empty, a quaver, or a beamed pair.
    pub note_ind: &'static str,
    /// The columns this section shows, as indices into `view.columns`, in the
    /// order it shows them.  Every `DocItem::cells` in this section is in the
    /// same order, so a consumer walks the two together rather than indexing
    /// one by the other.
    pub cols: Vec<usize>,
    /// How many of `cols` are drawn left of the main item column.  Always
    /// within `cols.len()`.
    pub left_count: usize,
    pub items: Vec<DocItem>,
}

/// A whole view, resolved.
pub struct ViewDoc {
    pub sections: Vec<DocSection>,
}

/// Resolve the current view into its document.
///
/// Sections hidden by `hide_empty_sections` and items hidden by filters or by
/// `hide_done_items` are already gone; what is left is in the order it is shown.
pub fn view_doc(app: &App) -> ViewDoc {
    let cats = &app.categories;
    let done_cat_id = flatten_cats(cats).iter().find(|c| c.name == "Done").map(|c| c.id);

    let mut sections = Vec::new();
    for idx in 0..app.view.sections.len() {
        let gis = visible_item_indices(&app.items, &app.view, idx, cats);
        if app.view.hide_empty_sections && gis.is_empty() {
            continue;
        }
        // Resolved once per section rather than once per item: the list is the
        // same for every row in it, and resolving an id to an index is a scan.
        let sec_cols   = app.section_col_idxs(idx);
        let left_count = app.section_left_count(idx);
        let section = &app.view.sections[idx];
        let items = gis
            .iter()
            .map(|&gi| {
                let item = &app.items[gi];
                DocItem {
                    text: item.text.clone(),
                    note: item.note.clone(),
                    done: done_cat_id.map_or(false, |id| item.values.contains_key(&id)),
                    // Indexing is safe: `section_col_idxs` built these with
                    // `position`, so each one names a column that is there.
                    cells: sec_cols
                        .iter()
                        .map(|&ci| {
                            let c = &app.view.columns[ci];
                            if c.date_fmt.is_some() {
                                vec![item.values.get(&c.cat_id).cloned().unwrap_or_default()]
                            } else {
                                col_display_values(&item.values, c.cat_id, c.format, cats)
                            }
                        })
                        .collect(),
                }
            })
            .collect();
        sections.push(DocSection {
            idx,
            name: format!("{}{}", section.name, app.section_filter_notation(idx)),
            note_ind: cat_note_indicator(cats, section.cat_id),
            cols: sec_cols,
            left_count,
            items,
        });
    }
    ViewDoc { sections }
}
