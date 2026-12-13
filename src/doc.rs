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
    /// One entry per view column, each holding that column's assigned values.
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
        let section = &app.view.sections[idx];
        let items = gis
            .iter()
            .map(|&gi| {
                let item = &app.items[gi];
                DocItem {
                    text: item.text.clone(),
                    note: item.note.clone(),
                    done: done_cat_id.map_or(false, |id| item.values.contains_key(&id)),
                    cells: app
                        .view
                        .columns
                        .iter()
                        .map(|c| {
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
            items,
        });
    }
    ViewDoc { sections }
}
