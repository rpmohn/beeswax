//! A view as monospaced text.
//!
//! The screen and the file lay the same document out the same way and differ in
//! width: the terminal is as wide as it is, the file is as wide as the Width
//! setting says.  So this reads [`crate::doc::ViewDoc`], exactly as the renderer
//! does, and the two share the column arithmetic and the word wrapping rather
//! than each having their own.
//!
//! The file is a plain text file and nothing else: one run of lines, no page
//! breaks, no margins, no printer codes.  Whatever reads it afterwards -- an
//! editor, a pager, a printer, a mail client -- decides where a page ends.  If
//! paper ever needs addressing, that is a page layout and it belongs in its own
//! box; a line width is all this needs to be useful.

use std::path::{Path, PathBuf};

use crate::app::{App, CursorPos, format_date_value};
use crate::doc::{DocItem, ViewDoc};
use crate::text::{pad_or_trunc, word_wrap_lines};

/// Spaces a note is indented from the left, under the item it belongs to.
const NOTE_INDENT: usize = 5;

/// What a printed row begins with: the same shape as the screen's prefixes, so
/// the indents line up, but ASCII.
///
/// The screen draws a bullet, a quaver and a double exclamation mark, and can,
/// because beeswax chose the terminal's encoding and the font came with the
/// glyphs.  A printed file is read by something else -- a printer, an editor,
/// a mail client -- and a byte outside ASCII is then at the mercy of a codepage
/// nobody here chose.  Agenda printed its bullet because DOS and the printer
/// both knew CP437; nothing agrees now, and the characters came back as
/// inverted question marks.
///
///   `-` an item, `*` one with a note, `x` one that is done.
const P_ITEM: &str = "    - ";
const P_NOTE: &str = "    * ";
const P_DONE: &str = "    x ";
/// A section head is indented one, and the character says whether the category
/// behind it carries a note (`*`) or a note file (`+`).
const P_SECTION:   &str = " ";
const P_SEC_NOTE:  &str = "*";
const P_SEC_FILE:  &str = "+";

/// The screen's note indicator as the page spells it.
fn ascii_note_ind(ind: &str) -> &'static str {
    match ind {
        "\u{266C}" => P_SEC_FILE,
        "\u{266A}" => P_SEC_NOTE,
        _           => P_SECTION,
    }
}

/// Which part of the file to print -- Agenda's Print setting.
///
/// Its other two choices are missing on purpose: "Marked items in view" needs
/// item marking, which beeswax has no concept of, and "Assignment profile"
/// prints something that is not a view at all and so is not this module's job.
#[derive(Clone, Copy, PartialEq)]
pub enum PrintWhat {
    View,
    Section,
    CurrentItem,
}

impl PrintWhat {
    pub fn label(self) -> &'static str {
        match self {
            PrintWhat::View        => "View",
            PrintWhat::Section     => "Section",
            PrintWhat::CurrentItem => "Current item",
        }
    }
    /// Next choice, for Space to cycle the field.
    pub fn next(self) -> Self {
        match self {
            PrintWhat::View        => PrintWhat::Section,
            PrintWhat::Section     => PrintWhat::CurrentItem,
            PrintWhat::CurrentItem => PrintWhat::View,
        }
    }
}

/// Where the output goes -- Agenda's "Print to" setting, as far as it goes.
///
/// A printer destination is phase 6's; both of these write a file, and what
/// the user does with it afterwards is their own business.
#[derive(Clone, Copy, PartialEq)]
pub enum PrintDest {
    TextFile,
    HtmlFile,
}

impl PrintDest {
    pub fn label(self) -> &'static str {
        match self {
            PrintDest::TextFile => "Text file",
            PrintDest::HtmlFile => "HTML file",
        }
    }
    pub fn next(self) -> Self {
        match self {
            PrintDest::TextFile => PrintDest::HtmlFile,
            PrintDest::HtmlFile => PrintDest::TextFile,
        }
    }
    /// What a file of this kind is called when the File setting is empty.
    fn extension(self) -> &'static str {
        match self {
            PrintDest::TextFile => "prt",
            PrintDest::HtmlFile => "html",
        }
    }
}

/// Whether notes come too -- Agenda's Include setting.
#[derive(Clone, Copy, PartialEq)]
pub enum PrintInclude {
    Items,
    ItemsAndNotes,
    NotesOnly,
}

impl PrintInclude {
    pub fn label(self) -> &'static str {
        match self {
            PrintInclude::Items         => "Items",
            PrintInclude::ItemsAndNotes => "Items & notes",
            PrintInclude::NotesOnly     => "Notes only",
        }
    }
    pub fn next(self) -> Self {
        match self {
            PrintInclude::Items         => PrintInclude::ItemsAndNotes,
            PrintInclude::ItemsAndNotes => PrintInclude::NotesOnly,
            PrintInclude::NotesOnly     => PrintInclude::Items,
        }
    }
    fn wants_items(self) -> bool {
        self != PrintInclude::NotesOnly
    }
    fn wants_notes(self) -> bool {
        self != PrintInclude::Items
    }
}

/// How wide a line may be when nobody has said otherwise.
///
/// Letter paper at ten characters to the inch with an inch either side, which
/// is what a printer handed plain text will fit, and what Agenda's own default
/// layout worked out to.
pub const DEFAULT_WIDTH: usize = 65;

/// Hold a width inside what a line of text can usefully be: narrow enough to
/// read on anything, wide enough that a column band still leaves room for the
/// item beside it.
pub fn clamp_width(v: usize) -> usize {
    v.clamp(20, 500)
}

/// The Print Final box, as far as it goes today.
pub struct PrintSettings {
    pub what:    PrintWhat,
    pub include: PrintInclude,
    pub dest:    PrintDest,
    /// The longest a line may be, columns included. Text output only: an HTML
    /// page is as wide as the window showing it.
    pub width:   usize,
    /// Where to write. Empty means "beside the .bwx file, named after it".
    pub file:    String,
}

impl Default for PrintSettings {
    fn default() -> Self {
        PrintSettings {
            what:    PrintWhat::View,
            include: PrintInclude::Items,
            dest:    PrintDest::TextFile,
            width:   DEFAULT_WIDTH,
            file:    String::new(),
        }
    }
}

/// The file a blank File setting means: the .bwx path with the destination's
/// extension, which is how Agenda named a text print of FILENAME.
pub fn default_file(bwx: Option<&Path>, dest: PrintDest) -> PathBuf {
    match bwx {
        Some(p) => p.with_extension(dest.extension()),
        None    => PathBuf::from(format!("beeswax.{}", dest.extension())),
    }
}

/// Resolve the File setting against the .bwx file's own directory, as Agenda
/// did: a bare name is written beside the file it came from, not in whatever
/// directory beeswax happens to have been started in.
pub fn resolve_file(set: &PrintSettings, bwx: Option<&Path>) -> PathBuf {
    let name = set.file.trim();
    if name.is_empty() {
        return default_file(bwx, set.dest);
    }
    let p = Path::new(name);
    if p.is_absolute() || p.components().count() > 1 {
        return p.to_path_buf();
    }
    match bwx.and_then(|b| b.parent()) {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(p),
        _ => p.to_path_buf(),
    }
}

/// The current view as the bytes of a text file.
///
/// Every line is trimmed on the right: the layout pads each row out to the
/// width so the column bands line up, and once a line is written down there is
/// nothing to the right of the last character worth carrying.
pub fn text_document(app: &App, set: &PrintSettings) -> String {
    let doc = crate::doc::view_doc(app);
    let mut out = String::new();
    for line in view_lines(app, &doc, set) {
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// The column band widths, worked out the way the renderer works them out: each
/// column takes its width plus one for the space before it, and the item column
/// gets what is left.
///
/// Per section, like the renderer: `cols` is that section's own list of column
/// indices and `lc` how many of them sit left of the item column, so a section
/// showing fewer columns gets a wider item column on paper too.
fn band_widths(app: &App, cols: &[usize], lc: usize, width: usize) -> (usize, usize) {
    let added: usize = cols.iter()
        .filter_map(|&ci| app.view.columns.get(ci))
        .map(|c| c.width + 1)
        .sum();
    let right_gap = if lc < cols.len() { 1 } else { 0 };
    let main_w = width.saturating_sub(added + right_gap);
    (main_w, right_gap)
}

/// One column band as text: each cell padded to its width, a space before each.
///
/// `cols` is the section's own list, indices into `view.columns`, and `band` a
/// range of *positions* within it rather than of column indices.  `values` is
/// indexed by position as well, being `DocItem::cells`, which the document
/// builds in the section's order.
fn cells_text(app: &App, cols: &[usize], band: std::ops::Range<usize>,
              values: &[Vec<String>], row: usize) -> String {
    let mut out = String::new();
    for k in band {
        let Some(col) = cols.get(k).and_then(|&ci| app.view.columns.get(ci)) else { continue };
        let raw = values.get(k).and_then(|v| v.get(row)).cloned().unwrap_or_default();
        let shown = match &col.date_fmt {
            Some(fmt) => format_date_value(&raw, fmt),
            None      => raw,
        };
        out.push(' ');
        out.push_str(&pad_or_trunc(&shown, col.width));
    }
    out
}

/// Column heads, for the row a section head sits on.
fn head_cells_text(app: &App, cols: &[usize], band: std::ops::Range<usize>) -> String {
    let mut out = String::new();
    for k in band {
        let Some(col) = cols.get(k).and_then(|&ci| app.view.columns.get(ci)) else { continue };
        out.push(' ');
        out.push_str(&pad_or_trunc(&col.name, col.width));
    }
    out
}

/// Which section and item the Print setting asks for; `None` means all of them.
///
/// Both output formats ask this, and they have to answer it the same way or
/// Preview would show one thing and Final print another.
fn selection(app: &App, set: &PrintSettings) -> (Option<usize>, Option<usize>) {
    match (set.what, &app.cursor) {
        (PrintWhat::View, _) => (None, None),
        (PrintWhat::Section, CursorPos::SectionHead(s)) => (Some(*s), None),
        (PrintWhat::Section, CursorPos::Item { section, .. }) => (Some(*section), None),
        (PrintWhat::CurrentItem, CursorPos::Item { section, item }) => (Some(*section), Some(*item)),
        // The cursor is on a section head, so there is no current item; its
        // section is the nearest thing to what was asked for.
        (PrintWhat::CurrentItem, CursorPos::SectionHead(s)) => (Some(*s), None),
    }
}

/// Every line of the document, top to bottom.
fn view_lines(app: &App, doc: &ViewDoc, set: &PrintSettings) -> Vec<String> {
    let (want_sec, want_item) = selection(app, set);

    let mut out: Vec<String> = Vec::new();
    for sec in doc.sections.iter() {
        if want_sec.is_some_and(|s| s != sec.idx) {
            continue;
        }
        // Resolved per section, as on screen: the bands are as wide as this
        // section's columns make them.
        let (main_w, right_gap) = band_widths(app, &sec.cols, sec.left_count, set.width);
        let lc    = sec.left_count.min(sec.cols.len());
        let n_col = sec.cols.len();
        if !out.is_empty() {
            out.push(String::new());
        }
        // The section head, with the column heads beside it, as on screen.
        if want_item.is_none() {
            let ind = ascii_note_ind(sec.note_ind);
            let mut line = head_cells_text(app, &sec.cols, 0..lc);
            line.push_str(&pad_or_trunc(&format!("{}{}", ind, sec.name), main_w));
            if right_gap > 0 {
                line.push(' ');
            }
            line.push_str(&head_cells_text(app, &sec.cols, lc..n_col));
            out.push(line);
        }
        for (i_idx, it) in sec.items.iter().enumerate() {
            if want_item.is_some_and(|i| i != i_idx) {
                continue;
            }
            if set.include.wants_items() {
                item_lines(app, &sec.cols, it, main_w, lc, n_col, right_gap, &mut out);
            }
            if set.include.wants_notes() && it.has_note() {
                note_lines(app, &sec.cols, it, main_w, lc, n_col, right_gap, &mut out);
            }
        }
    }
    out
}

/// An item's rows: its wrapped text down the item column, its column cells
/// beside it, as many rows as the taller of the two needs.
fn item_lines(
    app: &App, cols: &[usize], it: &DocItem,
    main_w: usize, lc: usize, n_col: usize, right_gap: usize,
    out: &mut Vec<String>,
) {
    let prefix = if it.done { P_DONE } else if it.has_note() { P_NOTE } else { P_ITEM };
    let pfx_w  = prefix.chars().count();
    let (text_rows, _) = word_wrap_lines(&it.text, main_w.saturating_sub(pfx_w));
    let cell_rows = it.cells.iter().map(|v| v.len().max(1)).max().unwrap_or(1);
    let n_rows    = text_rows.len().max(cell_rows);

    for row in 0..n_rows {
        let body = match text_rows.get(row) {
            Some(t) if row == 0 => format!("{}{}", prefix, t),
            Some(t)             => format!("{}{}", " ".repeat(pfx_w), t),
            None                => String::new(),
        };
        let mut line = cells_text(app, cols, 0..lc, &it.cells, row);
        line.push_str(&pad_or_trunc(&body, main_w));
        if right_gap > 0 {
            line.push(' ');
        }
        line.push_str(&cells_text(app, cols, lc..n_col, &it.cells, row));
        out.push(line);
    }
}

/// A note's rows, indented under the item, with the column bands left blank.
fn note_lines(
    app: &App, cols: &[usize], it: &DocItem,
    main_w: usize, lc: usize, n_col: usize, right_gap: usize,
    out: &mut Vec<String>,
) {
    let ni     = NOTE_INDENT;
    let indent = " ".repeat(ni);
    let width  = main_w.saturating_sub(ni);
    let blank: Vec<Vec<String>> = (0..n_col).map(|_| Vec::new()).collect();
    for para in it.note.lines() {
        let (rows, _) = word_wrap_lines(para, width);
        for r in rows {
            let mut line = cells_text(app, cols, 0..lc, &blank, 0);
            line.push_str(&pad_or_trunc(&format!("{}{}", indent, r), main_w));
            if right_gap > 0 {
                line.push(' ');
            }
            line.push_str(&cells_text(app, cols, lc..n_col, &blank, 0));
            out.push(line);
        }
    }
}

// ── HTML ─────────────────────────────────────────────────────────────────────

/// The markers an HTML page uses: the screen's, not the ASCII the text file
/// settles for.  An HTML file says what encoding it is in and is read by
/// something that believes it, so the bullet and the quavers survive the trip.
const H_ITEM: &str = "\u{2022}";
const H_NOTE: &str = "\u{266A}";
const H_DONE: &str = "\u{203C}";

/// Text as HTML can hold it.  Items, notes and category names are whatever the
/// user typed, so every one of them goes through here.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&'  => out.push_str("&amp;"),
            '<'  => out.push_str("&lt;"),
            '>'  => out.push_str("&gt;"),
            '"'  => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _    => out.push(ch),
        }
    }
    out
}

/// One stylesheet, inline, with no script and nothing fetched from anywhere.
///
/// The page has to be readable on a phone, which rules a table out: a view's
/// columns become a short labelled list under each item instead, so a narrow
/// screen never has to be scrolled sideways.  It also has to work from a file://
/// URL and from a web server that knows nothing about beeswax, which is why
/// there is no asset to go missing.
const STYLE: &str = r#"<style>
:root { color-scheme: light dark; }
* { box-sizing: border-box; }
body {
  margin: 0 auto; padding: 1.5rem 1.25rem 4rem; max-width: 46rem;
  font: 1rem/1.5 system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
  color: #1a1a1a; background: #fdfdfc;
}
h1 { font-size: 1.5rem; margin: 0 0 .25rem; }
.stamp { margin: 0 0 2rem; font-size: .8rem; opacity: .6; }
h2 {
  font-size: 1.05rem; margin: 2rem 0 .5rem; padding-bottom: .3rem;
  border-bottom: 1px solid currentColor; opacity: .95;
}
.item { margin: 0 0 .9rem; }
.text { margin: 0; display: flex; gap: .55rem; align-items: baseline; }
.mark { flex: none; opacity: .55; font-size: .9em; }
.done .body { text-decoration: line-through; opacity: .6; }
.cells {
  margin: .25rem 0 0 1.5rem; display: grid; gap: 0 .6rem;
  grid-template-columns: max-content 1fr; font-size: .85rem;
}
.cells dt { opacity: .55; }
.cells dd { margin: 0; }
.note { margin: .3rem 0 0 1.5rem; font-size: .9rem; }
.note summary { cursor: pointer; opacity: .6; }
.note p { margin: .4rem 0 0; white-space: pre-wrap; }
.empty { opacity: .5; font-style: italic; }
@media (prefers-color-scheme: dark) {
  body { color: #e8e6e3; background: #1b1b1a; }
}
@media print {
  body { max-width: none; color: #000; background: #fff; }
  .note[open] summary { display: none; }
}
</style>
"#;

/// The view as one self-contained HTML page.
///
/// Unpaginated on purpose: a page scrolls, and cutting it into 54-line pages
/// would be inventing a paper size for something nobody is printing.
pub fn html_document(app: &App, set: &PrintSettings) -> String {
    let doc = crate::doc::view_doc(app);
    let (want_sec, want_item) = selection(app, set);
    let notes_only = set.include == PrintInclude::NotesOnly;

    let mut out = String::new();
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str(&format!("<title>{}</title>\n", esc(&app.view.name)));
    out.push_str(STYLE);
    out.push_str("</head>\n<body>\n");
    out.push_str(&format!("<h1>{}</h1>\n", esc(&app.view.name)));
    out.push_str(&format!("<p class=\"stamp\">Printed {}</p>\n",
                          esc(&crate::app::now_datetime_string())));

    let mut any = false;
    for sec in doc.sections.iter() {
        if want_sec.is_some_and(|s| s != sec.idx) {
            continue;
        }
        let items: Vec<(usize, &DocItem)> = sec.items.iter().enumerate()
            .filter(|(i, it)| !want_item.is_some_and(|w| w != *i) && !(notes_only && !it.has_note()))
            .collect();
        if notes_only && items.is_empty() {
            continue;
        }
        out.push_str("<section>\n");
        if want_item.is_none() {
            out.push_str(&format!("<h2>{}{}</h2>\n",
                                  esc(sec.note_ind),
                                  esc(&sec.name)));
        }
        for (_, it) in items {
            any = true;
            out.push_str(&item_html(app, &sec.cols, it, set));
        }
        out.push_str("</section>\n");
    }
    if !any {
        out.push_str("<p class=\"empty\">Nothing to print.</p>\n");
    }
    out.push_str("</body>\n</html>\n");
    out
}

/// One item: its marker and text, its column values, and its note.
fn item_html(app: &App, cols: &[usize], it: &DocItem, set: &PrintSettings) -> String {
    let notes_only = set.include == PrintInclude::NotesOnly;
    let mark = if it.done { H_DONE } else if it.has_note() { H_NOTE } else { H_ITEM };
    let mut out = String::new();
    out.push_str(&format!("<article class=\"item{}\">\n", if it.done { " done" } else { "" }));
    // Notes only still shows what the note is about: a note on its own, with
    // nothing saying which item it belongs to, is not worth reading.
    out.push_str(&format!(
        "<p class=\"text\"><span class=\"mark\">{}</span><span class=\"body\">{}</span></p>\n",
        mark, esc(&it.text)));

    // The section's own columns, zipped against cells the document built in
    // that same order.
    let cells: Vec<String> = cols.iter()
        .filter_map(|&ci| app.view.columns.get(ci))
        .zip(it.cells.iter())
        .filter_map(|(col, vals)| {
            let shown: Vec<String> = vals.iter()
                .filter(|v| !v.trim().is_empty())
                .map(|v| match &col.date_fmt {
                    Some(fmt) => format_date_value(v, fmt),
                    None      => v.clone(),
                })
                .collect();
            if shown.is_empty() {
                return None;
            }
            Some(format!("<dt>{}</dt>{}",
                         esc(&col.name),
                         shown.iter().map(|v| format!("<dd>{}</dd>", esc(v)))
                              .collect::<String>()))
        })
        .collect();
    if !cells.is_empty() {
        out.push_str(&format!("<dl class=\"cells\">{}</dl>\n", cells.join("")));
    }

    if set.include.wants_notes() && it.has_note() {
        // <details> is the whole of the collapsing: no script, and it opens on
        // a phone the same way it opens anywhere else.  Notes only opens them,
        // because then the notes are what was asked for.
        out.push_str(&format!("<details class=\"note\"{}>\n<summary>Note</summary>\n",
                              if notes_only { " open" } else { "" }));
        for para in it.note.split('\n') {
            out.push_str(&format!("<p>{}</p>\n", esc(para)));
        }
        out.push_str("</details>\n");
    }
    out.push_str("</article>\n");
    out
}
