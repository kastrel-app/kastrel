//! Help page.
use crate::i18n::tr;
use crate::widgets::*;
use crate::workspace::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder as _;

impl Workspace {
    pub fn modded_args_string(&self) -> Option<String> {
        let g = self.game.as_ref()?;
        kastrel_core::launch::launch_args(g, &self.profile_dir(), &self.profile, kastrel_core::launch::Mode::Modded)
            .ok()
            .filter(|a| !a.is_empty())
            .map(|a| kastrel_core::launch::quote_args(&a))
    }

    pub fn render_help(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.pal;
        let args = self.modded_args_string();
        let item = |title: &str, body: Vec<String>| {
            card(&p).p_5().flex().flex_col().gap_2().child(div().text_base().font_weight(FontWeight::SEMIBOLD).child(title.to_string())).children(body.into_iter().map(|b| div().text_sm().text_color(p.muted).child(b)))
        };
        div()
            .id("help-scroll")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .p_8()
                    .max_w(px(900.))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(div().text_2xl().font_weight(FontWeight::BOLD).child(tr("Help")))
                    .child(div().text_sm().text_color(p.muted).child(tr("Common problems and their potential solutions")))
                    .child(section_label(&p, tr("General")))
                    .child(item(tr("Get started by installing mods"), vec![
                        tr("Pick a game in the sidebar, open Browse and install the mods you like. Dependencies are installed automatically.").into(),
                        tr("Then click Play modded in the top right. Kastrel hides in the tray while you play and comes back when the game closes.").into(),
                    ]))
                    .child(item(tr("Keyboard & mouse"), vec![
                        tr("Ctrl+Z and Ctrl+Y undo and redo enabling, disabling, reordering, uninstalling and profile changes.").into(),
                        tr("Ctrl+F jumps to the search, F5 refreshes, Ctrl+B collapses the sidebar. Alt+Left/Right or the side buttons of your mouse go back and forward.").into(),
                        tr("In the installed list, Ctrl+click or Shift+click selects several mods. Ctrl+A selects all, Space switches them on or off, Delete uninstalls. Drag the handle to change the load order, right-click for more.").into(),
                        tr("Drop .zip or .dll files onto the window to import local mods, or .r2z files to import profiles.").into(),
                    ]))
                    .child(item(tr("Slow game with mods / stuttering?"), vec![
                        tr("Disable half of your mods and test again, then keep halving until you find the mod causing it. Some mods also have performance options in the config editor.").into(),
                    ]))
                    .child(item(tr("Dedicated servers"), vec![tr("Copy the contents of the profile folder into the server folder. You find the profile folder in the profile menu under Open folder.").into()]))
                    .child(
                        item(tr("Launching the game from outside the mod manager"), vec![
                            tr("Started directly from Steam, the game runs without mods. To start it modded from Steam, add this to the game's launch options:").into(),
                        ])
                        .child(div().p_3().rounded(px(8.)).bg(p.surface_active).text_xs().font_family("Consolas").child(args.clone().unwrap_or_else(|| tr("These parameters will be available once a mod loader has been installed.").into())))
                        .when_some(args, |d, a| d.child(Button::new("copy-args").ghost().icon(IconName::Copy).label(tr("Copy launch arguments")).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(a.clone()))))),
                    )
                    .child(section_label(&p, tr("Game not starting")))
                    .child(item(tr("A red box appears when I try to start the game"), vec![tr("There is usually a suggestion at the bottom of the message. It may resolve the issue.").into()]))
                    .child(item(tr("I'm taken to the Steam store page"), vec![tr("You need a legal copy of the game. You can purchase it from the store page.").into()]))
                    .child(item(tr("A text window appears and closes immediately"), vec![
                        tr("Try Reset installation in the game's settings (the gear at the top right of its header).").into(),
                        tr("If it persists, fully exit Steam and start modded with Steam closed.").into(),
                    ]))
                    .child(section_label(&p, tr("Mods not appearing")))
                    .child(
                        item(tr("Potential solutions"), vec![tr("Make sure the mod loader (e.g. BepInExPack) is installed and that you start the game with Play modded.").into()])
                            .child(Button::new("wiki").ghost().icon(IconName::ExternalLink).label(tr("Open the r2modman wiki")).on_click(|_, _, cx| cx.open_url("https://github.com/ebkr/r2modmanPlus/wiki/Why-aren't-my-mods-working%3F"))),
                    )
                    .child(section_label(&p, tr("Compatibility")))
                    .child(item("r2modman / Thunderstore Mod Manager", vec![
                        tr("Profiles, mods.yml, profile codes and .r2z files are fully compatible. Under Settings, Data & folders you can import your r2modman profiles or use r2modman's data folder directly.").into(),
                        tr("The \"Install with Mod Manager\" buttons on thunderstore.io open Kastrel once it is set as the handler (Settings, Behaviour).").into(),
                    ]))
                    .child(div().h_4().on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, _| {}))),
            )
    }
}
