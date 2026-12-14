use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::Paragraph,
};
use crate::app::{App, AppScreen, MenuState};
use crate::menu::{SubItem, SubSubItem, TopItem, CATMGR_MENU, VIEW_MENU};
use crate::theme::Theme;

/// The menu bar that runs along the top of every screen.
///
/// It is always there, open or not: the whole point of naming the menus on the
/// screen is that somebody can see what Alt will reach without pressing
/// anything first.  elinks hides its bar until Esc; beeswax keeps Esc for
/// cancelling and shows the bar instead.
///
/// One row, with `beeswax` on the right.  While a menu is open the row shows
/// that menu's entries in place of the top-level names; the panels that will
/// show them underneath arrive next.
pub fn render_bar(frame: &mut Frame, area: Rect, app: &App) {
    let items: &'static [TopItem] = menu_items(app.screen);
    let theme = &app.theme;

    let row = match app.menu {
        MenuState::Closed => top_spans(items, None, theme),
        MenuState::Top { cursor } => top_spans(items, Some(cursor), theme),
        MenuState::Sub { top, cursor } => sub_item_spans(items[top].sub, cursor, theme),
        MenuState::SubSub { top, sub, cursor } => {
            let children = items[top].sub[sub].children.unwrap_or(&[]);
            subsub_item_spans(children, cursor, theme)
        }
    };

    frame.render_widget(
        Paragraph::new(Line::from(with_name(row, area.width))).style(theme.bar),
        area,
    );
}

/// Which menu belongs to which screen.  The View Manager is a popup over the
/// View screen and so carries the View screen's menu.
pub fn menu_items(screen: AppScreen) -> &'static [TopItem] {
    match screen {
        AppScreen::View    => VIEW_MENU,
        AppScreen::CatMgr  => CATMGR_MENU,
        AppScreen::ViewMgr => VIEW_MENU,
    }
}

/// The description the bar's second row used to carry, now that the status
/// line at the bottom of the screen carries it.
pub fn current_description(app: &App) -> Option<&'static str> {
    let items = menu_items(app.screen);
    match app.menu {
        // Nothing is chosen yet at the top level, so there is nothing to
        // describe: the status line goes on saying which file and view this is.
        MenuState::Closed | MenuState::Top { .. } => None,
        MenuState::Sub { top, cursor } => Some(items[top].sub[cursor].description),
        MenuState::SubSub { top, sub, cursor } => {
            let children = items[top].sub[sub].children.unwrap_or(&[]);
            children.get(cursor).map(|c| c.description)
        }
    }
}

/// Put `beeswax` at the right-hand end of the row, where the bar has room for
/// it.  A narrow terminal keeps the menus and drops the name.
fn with_name(mut row: Vec<Span<'static>>, width: u16) -> Vec<Span<'static>> {
    let name = "beeswax ";
    let used: usize = row.iter().map(|s| s.content.chars().count()).sum();
    let w = width as usize;
    if used + name.chars().count() + 1 > w {
        return row;
    }
    row.push(Span::raw(" ".repeat(w - used - name.chars().count())));
    row.push(Span::raw(name));
    row
}

/// One entry, with its first letter marked: that letter is what Alt reaches it
/// by, and underlining it is how a menu bar has said so since menu bars began.
fn entry(label: &'static str, selected: bool, theme: &Theme) -> Vec<Span<'static>> {
    if selected {
        return vec![Span::styled(label, theme.bar_selected)];
    }
    let mut chars = label.chars();
    match chars.next() {
        Some(first) => vec![
            Span::styled(first.to_string(), theme.bar.add_modifier(Modifier::UNDERLINED)),
            Span::raw(chars.as_str().to_string()),
        ],
        None => vec![Span::raw(label)],
    }
}

/// The top-level names.  `cursor` is `None` when no menu is open, so the bar
/// reads as a list of what is available rather than as a choice being made.
fn top_spans(items: &'static [TopItem], cursor: Option<usize>, theme: &Theme) -> Vec<Span<'static>> {
    let mut spans = vec![Span::raw(" ")];
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
        }
        spans.extend(entry(item.label, cursor == Some(i), theme));
    }
    spans
}

fn sub_item_spans(sub: &'static [SubItem], cursor: usize, theme: &Theme) -> Vec<Span<'static>> {
    let mut spans = vec![Span::raw(" ")];
    for (i, item) in sub.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
        }
        spans.extend(entry(item.label, i == cursor, theme));
    }
    spans
}

fn subsub_item_spans(children: &'static [SubSubItem], cursor: usize, theme: &Theme) -> Vec<Span<'static>> {
    let mut spans = vec![Span::raw(" ")];
    for (i, item) in children.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
        }
        spans.extend(entry(item.label, i == cursor, theme));
    }
    spans
}
