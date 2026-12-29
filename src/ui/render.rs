use ratatui::Frame;
use crate::app::{App, AppScreen};
use super::{about, catmgr, customize, menu, print, view, viewmgr};

pub fn render(frame: &mut Frame, app: &App) {
    match app.screen {
        AppScreen::View    => view::render(frame, app),
        AppScreen::CatMgr  => catmgr::render(frame, app),
        AppScreen::ViewMgr => viewmgr::render(frame, app),
    }
    let area = frame.area();
    view::render_ask_save_dialog(frame, app, area);
    view::render_file_props_dialog(frame, app, area);
    view::render_sec_props_dialog(frame, app, area);
    // Last: F3's category list is an overlay on a box that stays open,
    // so it has to be drawn over whichever box opened it.
    view::render_head_pick(frame, app, area);
    view::render_props_choices(frame, app, area);
    catmgr::render_cat_props_modal(frame, app, area);
    viewmgr::render_view_props_overlay(frame, app, area);
    customize::render_overlay(frame, app, area);
    print::render_overlay(frame, app, area);
    // The panels after the dialogs, not before them.  Alt opens the bar from
    // inside a dialog now, and a panel drawn first would come out underneath
    // the box it was opened over -- which is to say invisible, the boxes being
    // opaque.
    //
    // The old order was the other way about and guarded something that cannot
    // happen: a dialog opened from a menu being drawn under the panel that
    // opened it.  `apply_menu_action` sets `MenuState::Closed` as its last act,
    // so by the time that dialog is drawn the panel is already gone.
    menu::render_panels(frame, app, area);
    // Last, so it is over everything: it is a statement with nothing
    // underneath it to go back to until a key dismisses it.
    about::render_overlay(frame, app, area);
}
