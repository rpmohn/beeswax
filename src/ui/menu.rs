use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph},
};
use crate::app::{App, AppScreen, MenuState};
use crate::menu::{MenuAction, SubItem, SubSubItem, TopItem, MENU_BAR,
                  pick_text, pick_width, split_pick};
use crate::theme::Theme;

/// The menu bar that runs along the top of every screen.
///
/// It is always there, open or not: the whole point of naming the menus on the
/// screen is that somebody can see what Alt will reach without pressing
/// anything first.  elinks hides its bar until Esc; beeswax keeps Esc for
/// cancelling and shows the bar instead.
///
/// The names stay put while a menu is open -- the entries appear in a panel
/// hanging underneath, not in place of the bar -- and the open menu's own name
/// is highlighted, so the panel is never orphaned from what opened it.
pub fn render_bar(frame: &mut Frame, area: Rect, app: &App) {
    let items = menu_items(app.screen);
    let open = match app.menu {
        MenuState::Closed => None,
        MenuState::Sub { top, .. } | MenuState::SubSub { top, .. } => Some(top),
    };
    // The bar is the menu names and nothing else.  `beeswax` used to sit at
    // its right-hand end, where it read as a seventh menu one space too far
    // away to be one; it is on the status line above now, next to the version
    // it belongs with.
    frame.render_widget(
        Paragraph::new(Line::from(top_spans(items, open, &app.theme)))
            .style(app.theme.bar),
        area,
    );
}

/// The bar, which is the same on every screen.  What changes between them is
/// which entries are live, not which menus exist: see `App::sub_enabled`.
pub fn menu_items(_screen: AppScreen) -> &'static [TopItem] {
    MENU_BAR
}

/// The description the bar's second row used to carry, now that the status
/// line at the bottom of the screen carries it.
pub fn current_description(app: &App) -> Option<&'static str> {
    let items = menu_items(app.screen);
    match app.menu {
        MenuState::Closed => None,
        MenuState::Sub { top, cursor } => items[top].sub.get(cursor).map(|s| s.description),
        MenuState::SubSub { top, sub, cursor } => {
            let children = items[top].sub[sub].children.unwrap_or(&[]);
            children.get(cursor).map(|c| c.description)
        }
    }
}

/// Where each top-level name starts, counted from the left edge.
///
/// The bar and the panels both ask this, so a panel cannot drift away from the
/// name it hangs under: one space to begin with, then each name and the two
/// spaces that follow it.
fn top_label_x(items: &'static [TopItem]) -> Vec<u16> {
    let mut xs = Vec::with_capacity(items.len());
    let mut x: u16 = 1;
    for item in items {
        xs.push(x);
        x = x.saturating_add(pick_width(item.label) as u16 + 2);
    }
    xs
}

/// One line of a panel: what it says, what it says on the right, and whether
/// it can be chosen at all.
struct Entry {
    label:   &'static str,
    /// The right-hand column: the key that does this without the menu, or a
    /// triangle where choosing it opens another panel.  An entry never needs
    /// both, because a panel is not something a key can do.
    right:   &'static str,
    enabled: bool,
}

fn sub_entries(sub: &'static [SubItem]) -> Vec<Entry> {
    sub.iter().map(|s| Entry {
        label:   s.label,
        right:   if s.children.is_some() { "\u{25B8}" } else { s.key },
        enabled: s.children.is_some() || s.action != MenuAction::Noop,
    }).collect()
}

fn subsub_entries(children: &'static [SubSubItem]) -> Vec<Entry> {
    children.iter().map(|c| Entry {
        label:   c.label,
        right:   c.key,
        enabled: c.action != MenuAction::Noop,
    }).collect()
}

/// Which row the menu bar is drawn on: the header is the status line and then
/// the bar, so the bar is row 1 and a panel hangs from row 2.
const BAR_ROW: u16 = 1;

/// The open menu's panel, and the nested one when an entry with children is
/// open.  Drawn over the body, which is why it clears what is under it.
pub fn render_panels(frame: &mut Frame, app: &App, area: Rect) {
    let items = menu_items(app.screen);
    let (top, sub) = match app.menu {
        MenuState::Closed => return,
        MenuState::Sub { top, cursor } => (top, cursor),
        MenuState::SubSub { top, sub, .. } => (top, sub),
    };
    let entries = sub_entries(items[top].sub);
    let anchor  = top_label_x(items).get(top).copied().unwrap_or(0);
    // The row under the bar -- which is the header's *second* row, the status
    // line having moved above it.  A panel anchored at `y + 1`, as this was
    // while the bar was the top row, now comes out over the bar's own names.
    // `view::render` and `catmgr::render` set that order.
    let rect    = panel_rect(area, anchor, area.y + BAR_ROW + 1, &entries);
    draw_panel(frame, app, rect, &entries, sub);

    if let MenuState::SubSub { cursor, .. } = app.menu {
        let children = items[top].sub[sub].children.unwrap_or(&[]);
        let kids     = subsub_entries(children);
        // Beside its parent and level with the entry it belongs to.  Clear of
        // the parent's border rather than over it: a panel that erased part of
        // the frame it came out of looks like a mistake.
        let x = rect.x + rect.width;
        let y = rect.y + 1 + sub as u16;
        let kid_rect = panel_rect(area, x, y, &kids);
        draw_panel(frame, app, kid_rect, &kids, cursor);
    }
}

/// A panel big enough for its entries, held inside the screen.
fn panel_rect(area: Rect, x: u16, y: u16, entries: &[Entry]) -> Rect {
    let (label_w, right_w) = panel_widths(entries);
    // A space at either end, two between the two columns, and the borders.
    let width  = (label_w + right_w) as u16 + 6;
    let width  = width.min(area.width);
    let height = (entries.len() as u16).saturating_add(2).min(area.height);
    // A panel under one of the names at the right-hand end, or beside an entry
    // near the foot of a short screen, would hang off the edge; it slides back
    // on rather than losing the entries that fell off.
    let x = x.min(area.width.saturating_sub(width));
    let y = y.min(area.height.saturating_sub(height));
    Rect { x, y, width, height }
}

/// How wide the two columns are: the longest name, and the longest thing in
/// the right-hand column.
fn panel_widths(entries: &[Entry]) -> (usize, usize) {
    let label = entries.iter().map(|e| pick_width(e.label)).max().unwrap_or(0);
    let right = entries.iter().map(|e| e.right.chars().count()).max().unwrap_or(0);
    (label, right)
}

fn draw_panel(frame: &mut Frame, app: &App, rect: Rect, entries: &[Entry], cursor: usize) {
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .style(app.theme.dialog_border);
    frame.render_widget(block.clone(), rect);
    let inner = block.inner(rect);

    let (label_w, right_w) = panel_widths(entries);
    // Whatever the widths worked out to, the line has to fill the panel: a
    // narrow terminal clamps the width and the text has to come back in with it.
    let label_w = label_w.min((inner.width as usize).saturating_sub(right_w + 3));
    let lines: Vec<Line> = entries.iter().enumerate().map(|(i, e)| {
        let tail = format!("  {:>w$} ", e.right, w = right_w);
        // A menu whose entries are every one of them dimmed -- Item and
        // Category, today -- shows no highlight at all, rather than lighting up
        // a line that pressing ENTER would do nothing to.
        if i == cursor && e.enabled {
            return Line::from(Span::styled(
                format!(" {:<w$}{}", pick_text(e.label), tail, w = label_w),
                app.theme.item_selected_field,
            ));
        }
        if !e.enabled {
            // Dimmed, and the cursor does not stop here: the name is a map of
            // what Agenda had, not a promise beeswax can keep yet.
            return Line::from(Span::styled(
                format!(" {:<w$}{}", pick_text(e.label), tail, w = label_w),
                app.theme.dim,
            ));
        }
        // Three pieces, because the underlined letter is not always the first:
        // `Exit beeswax` is picked by its x.
        let (head, pick, rest) = split_pick(e.label);
        let used = head.chars().count() + pick.chars().count();
        Line::from(vec![
            Span::raw(" "),
            Span::styled(head.to_string(), app.theme.dialog_label),
            Span::styled(pick.to_string(),
                         app.theme.dialog_label.add_modifier(Modifier::UNDERLINED)),
            Span::styled(
                format!("{:<w$}", rest, w = label_w.saturating_sub(used)),
                app.theme.dialog_label,
            ),
            // Dim, because it is a reminder rather than part of the name.
            Span::styled(tail, app.theme.dim),
        ])
    }).collect();
    frame.render_widget(Paragraph::new(lines).style(app.theme.dialog), inner);
}


/// One name on the bar, with its picking letter marked: that letter is what Alt
/// reaches it by, and underlining it is how a menu bar has said so since menu
/// bars began.  No name on either bar marks anything but its first letter, but
/// it goes through the same split as the panels so that one never could drift
/// from the other.
fn entry_span(label: &'static str, selected: bool, theme: &Theme) -> Vec<Span<'static>> {
    if selected {
        return vec![Span::styled(pick_text(label), theme.bar_selected)];
    }
    let (head, pick, rest) = split_pick(label);
    if pick.is_empty() {
        return vec![Span::raw(pick_text(label))];
    }
    vec![
        Span::raw(head.to_string()),
        Span::styled(pick.to_string(), theme.bar.add_modifier(Modifier::UNDERLINED)),
        Span::raw(rest.to_string()),
    ]
}

/// The top-level names.  `open` is the menu whose panel is showing, if any.
fn top_spans(items: &'static [TopItem], open: Option<usize>, theme: &Theme) -> Vec<Span<'static>> {
    let mut spans = vec![Span::raw(" ")];
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
        }
        spans.extend(entry_span(item.label, open == Some(i), theme));
    }
    spans
}
