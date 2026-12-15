use ratatui::Frame;
use crate::app::{App, AppScreen};
use super::{about, catmgr, customize, menu, print, view, viewmgr};

pub fn render(frame: &mut Frame, app: &App) {
    match app.screen {
        AppScreen::View    => view::render(frame, app),
        AppScreen::CatMgr  => catmgr::render(frame, app),
        AppScreen::ViewMgr => viewmgr::render(frame, app),
    }
    // The open menu's panels, and then the dialogs: a dialog and a menu are
    // never up together, but a dialog opened from a menu must not be drawn
    // under the panel that opened it.
    let area = frame.area();
    menu::render_panels(frame, app, area);
    view::render_ask_save_dialog(frame, app, area);
    view::render_file_props_dialog(frame, app, area);
    view::render_sec_props_dialog(frame, app, area);
    catmgr::render_cat_props_modal(frame, app, area);
    viewmgr::render_view_props_overlay(frame, app, area);
    customize::render_overlay(frame, app, area);
    print::render_overlay(frame, app, area);
    // Last, so it is over everything: it is a statement with nothing
    // underneath it to go back to until a key dismisses it.
    about::render_overlay(frame, app, area);
}
