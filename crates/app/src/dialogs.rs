//! Modal dialogs.
use crate::i18n::tr;
use crate::state::*;
use crate::widgets::*;
use crate::workspace::Workspace;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Sizable, WindowExt};
use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::component::Disableable as _;
use kastrel_core::deps;
use kastrel_core::manifest::InstalledMod;
use kastrel_core::{profile, Error};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

fn pal(cx: &App, ws: &Entity<Workspace>) -> crate::theme::Palette {
    ws.read(cx).pal
}

fn footer(children: Vec<AnyElement>) -> Div {
    div().flex().justify_end().gap_2().pt_2().children(children)
}

fn close_btn(id: &'static str, label: &'static str) -> Button {
    Button::new(id).ghost().label(label).on_click(|_, window, cx| window.close_dialog(cx))
}

pub fn error(e: Error, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |d, _, _| {
        let e = e.clone();
        d.w(px(520.))
            .title(div().flex().items_center().gap_2().child(icon(IconName::CircleAlert).size_5().text_color(hsla(0.0, 0.9, 0.7, 1.0))).child(e.title.clone()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .text_sm()
                    .child(e.message.clone())
                    .when_some(e.solution.clone(), |d, s| d.child(div().flex().flex_col().gap_1().child(div().font_weight(FontWeight::SEMIBOLD).child(tr("Suggestion"))).child(s))),
            )
            .footer(footer(vec![
                Button::new("err-copy").ghost().icon(IconName::Copy).label(tr("Copy")).on_click({
                    let t = format!("{}\n{}\n{}", e.title, e.message, e.solution.clone().unwrap_or_default());
                    move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(t.clone()))
                }).into_any_element(),
                Button::new("err-ok").primary().label("OK").on_click(|_, window, cx| window.close_dialog(cx)).into_any_element(),
            ]))
    });
}

pub fn confirm(window: &mut Window, cx: &mut App, title: String, body: String, ok: &'static str, danger: bool, on_ok: impl Fn(&mut Window, &mut App) + 'static) {
    let on_ok = Rc::new(on_ok);
    window.open_dialog(cx, move |d, _, _| {
        let on_ok = on_ok.clone();
        d.w(px(460.)).title(title.clone()).child(div().text_sm().child(body.clone())).footer(footer(vec![
            close_btn("c-cancel", tr("Cancel")).into_any_element(),
            Button::new("c-ok")
                .when(danger, |b| b.danger())
                .when(!danger, |b| b.primary())
                .label(ok)
                .on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    on_ok(window, cx);
                })
                .into_any_element(),
        ]))
    });
}

pub fn exported_code(code: String, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |d, _, _| {
        let c = code.clone();
        d.w(px(460.))
            .title(tr("Profile exported"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .text_sm()
                    .child(tr("Your code has been copied to your clipboard. Your friends can import it in Kastrel or r2modman."))
                    .child(div().p_3().rounded(px(8.)).bg(hsla(0., 0., 0.5, 0.15)).font_family("Consolas").text_base().child(code.clone())),
            )
            .footer(footer(vec![
                Button::new("code-copy").ghost().icon(IconName::Copy).label(tr("Copy again")).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(c.clone()))).into_any_element(),
                Button::new("code-done").primary().label(tr("Done")).on_click(|_, window, cx| window.close_dialog(cx)).into_any_element(),
            ]))
    });
}

pub fn import_code(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Enter the profile code")));
    let submit = {
        let ws = ws.clone();
        let input = input.clone();
        Rc::new(move |window: &mut Window, cx: &mut App| {
            let code = input.read(cx).value().trim().to_string();
            if kastrel_core::export::is_valid_code(&code) {
                window.close_dialog(cx);
                ws.update(cx, |this, cx| this.import_code(code, cx));
            }
        })
    };
    // Enter reaches the dialog as its confirm action (see `on_ok` below)
    window.subscribe(&input, cx, |_, _: &InputEvent, window, _| window.refresh()).detach();
    let first = std::cell::Cell::new(true);
    window.open_dialog(cx, move |d, window, cx| {
        if first.replace(false) {
            input.update(cx, |s, cx| s.focus(window, cx));
        }
        let valid = kastrel_core::export::is_valid_code(input.read(cx).value().trim());
        let empty = input.read(cx).value().trim().is_empty();
        let (submit, on_enter) = (submit.clone(), submit.clone());
        d.w(px(460.))
            // Enter: import a valid code; a wrong one keeps the dialog open
            .on_ok(move |_, window, cx| {
                on_enter(window, cx);
                false
            })
            .title(tr("Import profile from code"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(Input::new(&input))
                    .when(!empty && !valid, |d| d.child(div().text_xs().text_color(hsla(0.0, 0.8, 0.65, 1.0)).child(tr("Invalid code, check for typos")))),
            )
            .footer(footer(vec![
                close_btn("ic-cancel", tr("Cancel")).into_any_element(),
                Button::new("ic-ok").primary().label(tr("Continue")).disabled(!valid).on_click(move |_, window, cx| submit(window, cx)).into_any_element(),
            ]))
    });
}

pub fn import_review(ws: Entity<Workspace>, zip: PathBuf, fmt: kastrel_core::export::ExportFormat, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| import_review_now(ws, zip, fmt, window, cx));
}

fn import_review_now(ws: Entity<Workspace>, zip: PathBuf, fmt: kastrel_core::export::ExportFormat, window: &mut Window, cx: &mut App) {
    let Some(list) = ws.read(cx).packages() else {
        error(Error::new(tr("Mod list not loaded"), tr("Wait until the online mod list has been loaded, then try again.")), window, cx);
        return;
    };
    let _ = list;
    // suggest a free name if the profile name already exists
    let suggested = {
        let existing = ws.read(cx).profiles.clone();
        let base = profile::sanitize(&fmt.profile_name);
        let base = if base.is_empty() { "Imported".to_string() } else { base };
        let mut cand = base.clone();
        let mut i = 2;
        while existing.iter().any(|e| e.eq_ignore_ascii_case(&cand)) {
            cand = format!("{base} {i}");
            i += 1;
        }
        cand
    };
    let name = cx.new(|cx| InputState::new(window, cx).default_value(suggested));
    window.subscribe(&name, cx, |_, _: &InputEvent, window, _| window.refresh()).detach();
    let ack = Rc::new(RefCell::new(false));
    let update_existing = Rc::new(RefCell::new(false));
    let target_existing = Rc::new(RefCell::new(ws.read(cx).profile.clone()));
    // Kastrel extras (emoji, icon, banner) inside the file?
    let extras = kastrel_core::export::read_meta(&zip);
    let preview_dir = ws.read(cx).paths.app_dir.join("import-preview");
    let _ = std::fs::remove_dir_all(&preview_dir);
    let banner_preview = extras.as_ref().and_then(|m| m.banner.clone()).and_then(|b| kastrel_core::export::extract_meta_file(&zip, &b, &preview_dir.join(&b)));
    window.open_dialog(cx, move |d, _, cx| {
        let p = pal(cx, &ws);
        let plan = ws.read(cx).packages().map(|l| kastrel_core::export::plan_import(fmt.clone(), &l));
        let known: Vec<String> = plan.as_ref().map(|p| p.known.iter().map(|c| c.dependency_string()).collect()).unwrap_or_default();
        let unknown: Vec<String> = plan.as_ref().map(|p| p.unknown.clone()).unwrap_or_default();
        let syncing = ws.read(cx).sync.get(&ws.read(cx).sid()).map(|s| s.running).unwrap_or(false);
        let existing = ws.read(cx).profiles.clone();
        let nm = name.read(cx).value().to_string();
        let check = profile::check_name(&nm, &existing);
        let upd = *update_existing.borrow();
        let acked = *ack.borrow();
        let can = !known.is_empty() && (unknown.is_empty() || acked) && (upd || matches!(check, profile::NameCheck::Valid(_)));
        let (ws2, zip2, fmt2) = (ws.clone(), zip.clone(), fmt.clone());
        let (te, ue) = (target_existing.clone(), update_existing.clone());
        let ue_menu = update_existing.clone();
        let name2 = name.clone();
        let submit = Rc::new(move |window: &mut Window, cx: &mut App| {
            if !can {
                return;
            }
            let target = if *ue.borrow() {
                te.borrow().clone()
            } else {
                match profile::check_name(&name2.read(cx).value(), &ws2.read(cx).profiles) {
                    profile::NameCheck::Valid(n) => n,
                    _ => return,
                }
            };
            let update = *ue.borrow();
            window.close_dialog(cx);
            let (z, f) = (zip2.clone(), fmt2.clone());
            ws2.update(cx, |this, cx| this.run_import(z, f, target, update, cx));
        });
        let on_enter = submit.clone();
        let (te, ue) = (target_existing.clone(), ue_menu);
        d.w(px(620.))
            // Enter imports when everything is in order; otherwise the dialog stays as it is
            .on_ok(move |_, window, cx| {
                on_enter(window, cx);
                false
            })
            .title(format!("{} \"{}\"", tr("Import profile"), fmt.profile_name))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .text_sm()
                    .when_some(banner_preview.clone(), |d, b| d.child(div().w_full().h(px(110.)).rounded(px(12.)).overflow_hidden().child(img(b).size_full().rounded(px(12.)).object_fit(ObjectFit::Cover))))
                    .child(div().flex().items_center().gap_2().map(|d| match &extras {
                        Some(m) => d.child(tag(tr("Kastrel profile"), p.accent)).when_some(m.emoji.clone(), |d, e| d.child(div().text_lg().child(e))).child(div().text_xs().text_color(p.muted).child(tr("Emoji, icon and banner will be imported too."))),
                        None => d.child(tag("Thunderstore / r2modman", p.info)),
                    }))
                    .when(!unknown.is_empty(), |d| {
                        let ack = ack.clone();
                        d.child(
                            banner(&p, p.warning, IconName::TriangleAlert).child(div().flex_1().min_w_0().child(format!(
                                "These packages were not found on Thunderstore and will not be installed: {}",
                                unknown.join(", ")
                            ))),
                        )
                        .when(known.is_empty(), |d| d.child(div().text_color(p.muted).child(tr("Ensure the profile is intended for the currently selected game."))))
                        .child({
                            let ws = ws.clone();
                            Button::new("imp-refresh").small().ghost().icon(IconName::RefreshCw).loading(syncing).label(tr("Refresh the online mod list and check again")).on_click(move |_, _, cx| {
                                ws.update(cx, |this, cx| {
                                    if let Some(g) = this.game.clone() {
                                        this.start_sync(&g, true);
                                    }
                                    cx.notify()
                                })
                            })
                        })
                        .child(Checkbox::new("ack").label(tr("I understand that some of the mods won't be imported")).checked(acked).on_click(move |c, window, _| {
                            *ack.borrow_mut() = *c;
                            window.refresh()
                        }))
                    })
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("These {} will be installed:", plural(known.len(), "package"))))
                    .child(div().id("imp-list").max_h(px(200.)).overflow_y_scroll().p_2().rounded(px(8.)).bg(p.surface).flex().flex_col().children(known.iter().map(|k| div().text_xs().text_color(p.muted).child(k.clone()))))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(Button::new("imp-new").small().when(!upd, |b| b.primary()).when(upd, |b| b.ghost()).label(tr("Import as new profile")).on_click({
                                let ue = ue.clone();
                                move |_, window, _| {
                                    *ue.borrow_mut() = false;
                                    window.refresh()
                                }
                            }))
                            .child(Button::new("imp-upd").small().when(upd, |b| b.primary()).when(!upd, |b| b.ghost()).label(tr("Update existing profile")).on_click({
                                let ue = ue.clone();
                                move |_, window, _| {
                                    *ue.borrow_mut() = true;
                                    window.refresh()
                                }
                            })),
                    )
                    .when(!upd, |d| {
                        d.child(Input::new(&name)).child(div().text_xs().text_color(p.muted).child(match &check {
                            profile::NameCheck::Empty => tr("You must enter a profile name").to_string(),
                            profile::NameCheck::Valid(n) => format!("\"{n}\" {}", tr("is a valid profile name")),
                            profile::NameCheck::Invalid(n) => format!("\"{n}\" {}", tr("is either already in use or contains invalid characters")),
                        }))
                    })
                    .when(upd, |d| {
                        let cur = te.borrow().clone();
                        let te = te.clone();
                        d.child(banner(&p, p.warning, IconName::TriangleAlert).child(tr("All contents of the selected profile will be overwritten."))).child(
                            Button::new("imp-target").outline().label(cur.clone()).icon(IconName::ChevronDown).dropdown_menu(move |menu, _, _| {
                                let mut menu = menu;
                                for e in &existing {
                                    let te = te.clone();
                                    let e2 = e.clone();
                                    menu = menu.item(PopupMenuItem::new(e.clone()).checked(*e == cur).on_click(move |_, window, _| {
                                        *te.borrow_mut() = e2.clone();
                                        window.refresh()
                                    }));
                                }
                                menu
                            }),
                        )
                    }),
            )
            .footer(footer(vec![
                close_btn("imp-cancel", tr("Cancel")).into_any_element(),
                Button::new("imp-go")
                    .primary()
                    .label(if upd { format!("Update profile: {}", te.borrow()) } else { tr("Import").to_string() })
                    .disabled(!can)
                    .on_click(move |_, window, cx| submit(window, cx))
                    .into_any_element(),
            ]))
    });
}

pub fn local_import(ws: Entity<Workspace>, path: PathBuf, window: &mut Window, cx: &mut App) {
    let info = kastrel_core::local_import::inspect(&path);
    let mk = |v: String, window: &mut Window, cx: &mut App| {
        let e = cx.new(|cx| InputState::new(window, cx).default_value(v));
        window.subscribe(&e, cx, |_, _: &InputEvent, window, _| window.refresh()).detach();
        e
    };
    let name = mk(info.name.clone(), window, cx);
    let author = mk(info.author.clone(), window, cx);
    let desc = mk(info.description.clone(), window, cx);
    let major = mk(info.major.to_string(), window, cx);
    let minor = mk(info.minor.to_string(), window, cx);
    let patch = mk(info.patch.to_string(), window, cx);
    let first = std::cell::Cell::new(true);
    window.open_dialog(cx, move |d, window, cx| {
        if first.replace(false) {
            name.update(cx, |s, cx| s.focus(window, cx));
        }
        let p = pal(cx, &ws);
        let nums: Vec<Option<u64>> = [&major, &minor, &patch].iter().map(|e| e.read(cx).value().trim().parse::<u64>().ok()).collect();
        let mut i2 = info.clone();
        i2.name = name.read(cx).value().to_string();
        i2.author = author.read(cx).value().to_string();
        i2.description = desc.read(cx).value().to_string();
        let err = kastrel_core::local_import::validate(&i2).map(String::from).or_else(|| nums.iter().any(|n| n.is_none()).then(|| "Major, minor, and patch must be whole numbers (0 or greater).".to_string()));
        if let [Some(a), Some(b), Some(c)] = nums[..] {
            i2.major = a;
            i2.minor = b;
            i2.patch = c;
        }
        let (ws2, path2) = (ws.clone(), path.clone());
        let ok = err.is_none();
        let submit = Rc::new(move |window: &mut Window, cx: &mut App| {
            if !ok {
                return;
            }
            window.close_dialog(cx);
            let (info, path) = (i2.clone(), path2.clone());
            ws2.update(cx, |this, cx| {
                this.op(None, move |ctx| kastrel_core::local_import::import(ctx, &path, &info));
                this.toast(format!("Imported {}", i2.name));
                cx.notify()
            });
        });
        let on_enter = submit.clone();
        let label = |t: &str| div().text_xs().text_color(p.muted).child(t.to_string());
        d.w(px(520.))
            // Enter imports when the fields are right; otherwise the dialog stays with what was typed
            .on_ok(move |_, window, cx| {
                on_enter(window, cx);
                false
            })
            .title(tr("Import local mod"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_xs().text_color(p.dim).child(path.display().to_string()))
                    .child(label(tr("Mod name")))
                    .child(Input::new(&name))
                    .child(label(tr("Author")))
                    .child(Input::new(&author))
                    .child(label(tr("Description (optional)")))
                    .child(Input::new(&desc))
                    .child(label(tr("Version (major . minor . patch)")))
                    .child(div().flex().gap_2().child(div().w(px(80.)).child(Input::new(&major))).child(div().w(px(80.)).child(Input::new(&minor))).child(div().w(px(80.)).child(Input::new(&patch))))
                    .when_some(err.clone(), |d, e| d.child(banner(&p, p.warning, IconName::TriangleAlert).child(e))),
            )
            .footer(footer(vec![
                close_btn("li-cancel", tr("Cancel")).into_any_element(),
                Button::new("li-ok")
                    .primary()
                    .label(tr("Import local mod"))
                    .disabled(err.is_some())
                    .on_click(move |_, window, cx| submit(window, cx))
                    .into_any_element(),
            ]))
    });
}

pub fn version_select(ws: Entity<Workspace>, full_name: String, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| version_select_now(ws, full_name, window, cx));
}

fn version_select_now(ws: Entity<Workspace>, full_name: String, window: &mut Window, cx: &mut App) {
    let Some(pkg) = ws.read(cx).packages().and_then(|l| l.get(&full_name).cloned()) else {
        error(Error::new(format!("{full_name} could not be found"), tr("You may be offline, or the mod was removed from Thunderstore.")), window, cx);
        return;
    };
    let (installed, recommended) = {
        let w = ws.read(cx);
        let inst = w.mods.iter().find(|m| m.name == full_name).map(|m| m.version.to_string());
        let rec = w.game.as_ref().and_then(|g| w.eco.recommended_version(g, &full_name)).filter(|r| pkg.version(r).is_some());
        (inst, rec)
    };
    let selected = Rc::new(RefCell::new(recommended.clone().unwrap_or_else(|| pkg.latest().version_number.clone())));
    window.open_dialog(cx, move |d, _, cx| {
        let p = pal(cx, &ws);
        let sel = selected.borrow().clone();
        let latest = pkg.latest().version_number.clone();
        let (txt, color) = if Some(&sel) == recommended.as_ref() {
            (format!("{sel} is the recommended version"), p.accent)
        } else if sel == latest {
            (format!("{sel} is the latest version"), p.accent)
        } else {
            (format!("{sel} is an outdated version"), p.danger)
        };
        let versions: Vec<String> = pkg.versions.iter().map(|v| v.version_number.clone()).collect();
        let s2 = selected.clone();
        let (ws2, n2, s3) = (ws.clone(), full_name.clone(), selected.clone());
        let size = pkg.version(&sel).map(|v| v.file_size).unwrap_or(0);
        d.w(px(500.))
            .title(format!("Select a version of {} to download", pkg.name))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .text_sm()
                    .child(div().text_color(p.muted).child(tr("It's recommended to select the latest version of all mods. Using outdated versions may cause problems.")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when_some(installed.clone(), |d, i| d.child(tag(format!("Installed v{i}"), p.muted)).child(icon(IconName::ArrowRight).size_4().text_color(p.dim)))
                            .child(Button::new("ver-pick").outline().label(format!("v{sel}")).icon(IconName::ChevronDown).dropdown_menu(move |menu, _, _| {
                                let mut menu = menu.max_h(px(320.)).scrollable(true);
                                for v in &versions {
                                    let s = s2.clone();
                                    let v2 = v.clone();
                                    menu = menu.item(PopupMenuItem::new(format!("v{v}")).checked(*v == sel).on_click(move |_, window, _| {
                                        *s.borrow_mut() = v2.clone();
                                        window.refresh()
                                    }));
                                }
                                menu
                            }))
                            .child(tag(txt, color))
                            .child(div().text_xs().text_color(p.dim).child(kastrel_core::fsutil::human_size(size))),
                    ),
            )
            .footer(footer(vec![
                close_btn("ver-cancel", tr("Cancel")).into_any_element(),
                Button::new("ver-go")
                    .primary()
                    .icon(IconName::Download)
                    .label(tr("Download with dependencies"))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let v = s3.borrow().clone();
                        ws2.update(cx, |this, cx| this.install_package(&n2, Some(v), cx));
                    })
                    .into_any_element(),
            ]))
    });
}

pub fn associated(ws: Entity<Workspace>, name: String, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |d, _, cx| {
        let p = pal(cx, &ws);
        let w = ws.read(cx);
        let Some(m) = w.mods.iter().find(|m| m.name == name) else { return d.title(tr("Mod not found")) };
        let deps_l: Vec<String> = deps::dependencies(m, &w.mods).iter().map(|x| x.display_name.clone()).collect();
        let dependants: Vec<String> = deps::dependants(m, &w.mods).iter().map(|x| x.display_name.clone()).collect();
        let list = |title: &str, items: Vec<String>| {
            div().flex().flex_col().gap_1().child(div().font_weight(FontWeight::SEMIBOLD).child(title.to_string())).children(if items.is_empty() {
                vec![div().text_xs().text_color(p.dim).child(tr("None"))]
            } else {
                items.into_iter().map(|i| div().text_xs().text_color(p.muted).child(format!("• {i}"))).collect()
            })
        };
        d.w(px(480.))
            .title(format!("Mods associated with {}", m.display_name))
            .child(div().flex().flex_col().gap_4().text_sm().child(list(tr("Dependencies"), deps_l)).child(list(tr("Dependants"), dependants)))
            .footer(footer(vec![Button::new("as-done").primary().label(tr("Done")).on_click(|_, window, cx| window.close_dialog(cx)).into_any_element()]))
    });
}

pub fn update_all(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |d, _, cx| {
        let p = pal(cx, &ws);
        let w = ws.read(cx);
        let list = w.packages();
        let items: Vec<(String, String)> = list
            .as_ref()
            .map(|l| w.mods.iter().filter_map(|m| deps::is_outdated(m, l).map(|pk| (m.display_name.clone(), pk.latest().version_number.clone()))).collect())
            .unwrap_or_default();
        if items.is_empty() {
            return d
                .w(px(440.))
                .title(tr("No mods to update"))
                .child(div().text_sm().child(tr("Either all installed mods are up to date, or there are no installed mods.")))
                .footer(footer(vec![Button::new("ua-close").primary().label(tr("Close")).on_click(|_, window, cx| window.close_dialog(cx)).into_any_element()]));
        }
        let ws2 = ws.clone();
        d.w(px(520.))
            .title(tr("Update all installed mods"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_sm()
                    .child(div().text_color(p.muted).child(tr("All installed mods will be updated to their latest versions. Any missing dependencies will be installed.")))
                    .child(div().id("ua-list").max_h(px(300.)).overflow_y_scroll().flex().flex_col().gap_1().children(items.into_iter().map(|(n, v)| {
                        div().flex().justify_between().px_3().py_1().rounded(px(6.)).bg(p.surface).child(n).child(div().text_color(p.accent).child(format!("→ v{v}")))
                    }))),
            )
            .footer(footer(vec![
                close_btn("ua-cancel", tr("Cancel")).into_any_element(),
                Button::new("ua-go").primary().icon(IconName::CloudDownload).label(tr("Update all")).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    ws2.update(cx, |this, cx| this.update_all(cx));
                }).into_any_element(),
            ]))
    });
}

pub fn with_dependants(ws: Entity<Workspace>, m: InstalledMod, dependants: Vec<InstalledMod>, uninstall: bool, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |d, _, cx| {
        let p = pal(cx, &ws);
        let verb = if uninstall { tr("Uninstall") } else { tr("Disable") };
        let all: Vec<String> = std::iter::once(m.name.clone()).chain(dependants.iter().map(|x| x.name.clone())).collect();
        let (ws1, ws2) = (ws.clone(), ws.clone());
        let only = vec![m.name.clone()];
        let all2 = all.clone();
        d.w(px(520.))
            .title(format!("{}ing {}", if uninstall { tr("Uninstall") } else { "Disabl" }, m.display_name))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .text_sm()
                    .child(banner(&p, p.warning, IconName::TriangleAlert).child(div().flex_1().min_w_0().child(format!(
                        "Other mods depend on this mod. Select {verb} all to {} dependent mods, otherwise they may cause errors.",
                        verb.to_lowercase()
                    ))))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(if uninstall { tr("Mods to be uninstalled") } else { tr("Mods to be disabled") }))
                    .children(std::iter::once(m.display_name.clone()).chain(dependants.iter().map(|x| x.display_name.clone())).map(|n| div().text_xs().text_color(p.muted).child(format!("• {n}")))),
            )
            .footer(footer(vec![
                close_btn("wd-cancel", tr("Cancel")).into_any_element(),
                Button::new("wd-only").ghost().label(format!("{verb} {} only", m.display_name)).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    let only = only.clone();
                    ws1.update(cx, |this, cx| {
                        if uninstall { this.uninstall(only) } else { this.set_enabled(only, false, true) }
                        cx.notify()
                    });
                }).into_any_element(),
                Button::new("wd-all").when(uninstall, |b| b.danger()).when(!uninstall, |b| b.primary()).label(format!("{verb} all (recommended)")).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    let all = all2.clone();
                    ws2.update(cx, |this, cx| {
                        if uninstall { this.uninstall(all) } else { this.set_enabled(all, false, true) }
                        cx.notify()
                    });
                }).into_any_element(),
            ]))
    });
}

pub fn review_unlinked(ws: Entity<Workspace>, name: String, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |d, _, cx| {
        let p = pal(cx, &ws);
        let disp = ws.read(cx).mods.iter().find(|m| m.name == name).map(|m| m.display_name.clone()).unwrap_or(name.clone());
        let (w1, w2, n1, n2) = (ws.clone(), ws.clone(), name.clone(), name.clone());
        d.w(px(520.))
            .title(format!("Review {disp}"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_sm()
                    .child(banner(&p, p.warning, IconName::TriangleAlert).child(tr("It is generally recommended to remove mods that have been removed from Thunderstore.")))
                    .child(tr("This mod was originally downloaded from Thunderstore, but can no longer be found on the site."))
                    .child(div().text_color(p.muted).child("Mods may be removed at the author's request, for rule violations, or while undergoing verification by moderators. Other people will be unable to import this mod from exported profiles.")),
            )
            .footer(footer(vec![
                Button::new("ru-safe").ghost().label(tr("Mark version as safe")).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    let n = n1.clone();
                    w1.update(cx, |this, _| this.op(None, move |ctx| kastrel_core::install::set_trusted(ctx, &n)));
                }).into_any_element(),
                Button::new("ru-rm").danger().label(tr("Remove mod")).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    let n = n2.clone();
                    w2.update(cx, |this, cx| this.request_uninstall(vec![n], window, cx));
                }).into_any_element(),
            ]))
    });
}

/// Create (old = None) or rename a profile.
pub fn profile_name(ws: Entity<Workspace>, old: Option<String>, window: &mut Window, cx: &mut App) {
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Profile name")).default_value(old.clone().unwrap_or_default()));
    let emoji: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let archipelago = Rc::new(std::cell::Cell::new(false));
    let submit: Rc<dyn Fn(&mut Window, &mut App)> = {
        let (ws, input, old, emoji) = (ws.clone(), input.clone(), old.clone(), emoji.clone());
        let archipelago = archipelago.clone();
        Rc::new(move |window: &mut Window, cx: &mut App| {
            let chosen_emoji = emoji.borrow().clone();
            let existing: Vec<String> = ws.read(cx).profiles.iter().filter(|p| Some(*p) != old.as_ref()).cloned().collect();
            if let profile::NameCheck::Valid(n) = profile::check_name(&input.read(cx).value(), &existing) {
                window.close_dialog(cx);
                let old = old.clone();
                ws.update(cx, |this, cx| {
                    let dir = this.paths.profiles_dir(&this.folder());
                    match &old {
                        None => match profile::create(&dir, &n) {
                            Ok(pdir) => {
                                if chosen_emoji.is_some() {
                                    let _ = profile::save_meta(&pdir, &profile::ProfileMeta { emoji: chosen_emoji.clone(), ..Default::default() });
                                }
                                this.record(UndoAction::ProfileCreate { game: this.sid(), name: n.clone() });
                                this.refresh_profiles();
                                this.select_profile(&n, cx);
                                if archipelago.get() {
                                    let ap = kastrel_core::archipelago::ApProfile { enabled: true, ..Default::default() };
                                    this.save_ap(ap, cx);
                                    crate::archipelago::dialog(cx.entity(), window, cx);
                                }
                            }
                            Err(e) => this.error(e),
                        },
                        Some(o) => match profile::rename(&dir, o, &n) {
                            Ok(()) => {
                                this.record(UndoAction::ProfileRename { game: this.sid(), old: o.clone(), new: n.clone() });
                                this.refresh_profiles();
                                if this.profile == *o {
                                    this.select_profile(&n, cx);
                                }
                            }
                            Err(e) => this.error(e),
                        },
                    }
                    cx.notify()
                });
            }
        })
    };
    // Enter reaches the dialog as its confirm action (see `on_ok` below)
    window.subscribe(&input, cx, |_, _: &InputEvent, window, _| window.refresh()).detach();
    let first = std::cell::Cell::new(true);
    window.open_dialog(cx, move |d, window, cx| {
        if first.replace(false) {
            input.update(cx, |s, cx| s.focus(window, cx));
        }
        let p = pal(cx, &ws);
        let existing: Vec<String> = ws.read(cx).profiles.iter().filter(|p| Some(*p) != old.as_ref()).cloned().collect();
        let check = profile::check_name(&input.read(cx).value(), &existing);
        let valid = matches!(check, profile::NameCheck::Valid(_));
        let (submit, on_enter) = (submit.clone(), submit.clone());
        d.w(px(460.))
            // Enter: create or rename with a valid name; otherwise the dialog stays open
            .on_ok(move |_, window, cx| {
                on_enter(window, cx);
                false
            })
            .title(if old.is_some() { tr("Rename profile") } else { tr("Create a profile") })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_sm()
                    .child(div().text_color(p.muted).child(tr("This profile will store its own mods independently from other profiles.")))
                    .child(Input::new(&input))
                    .child(div().text_xs().text_color(if valid { p.accent } else { p.muted }).child(match &check {
                        profile::NameCheck::Empty => tr("You must enter a profile name").to_string(),
                        profile::NameCheck::Valid(n) => format!("\"{n}\" {}", tr("is a valid profile name")),
                        profile::NameCheck::Invalid(n) => format!("\"{n}\" {}", tr("is either already in use or contains invalid characters")),
                    }))
                    .when(old.is_none(), |d| {
                        let e = emoji.clone();
                        let a = archipelago.clone();
                        d.child(div().pt_1().child(Checkbox::new("pn-ap").label(tr("Archipelago profile (multiworld randomizer)")).checked(archipelago.get()).on_click(move |c, window, _| {
                            a.set(*c);
                            window.refresh()
                        })))
                        .child(div().pt_2().text_xs().text_color(p.muted).child(tr("Emoji (optional)")))
                            .child(emoji_grid(&p, emoji.borrow().clone(), Rc::new(move |v, window, _| {
                                *e.borrow_mut() = v;
                                window.refresh()
                            })))
                    }),
            )
            .footer(footer(vec![
                close_btn("pn-cancel", tr("Cancel")).into_any_element(),
                Button::new("pn-ok").primary().label(if old.is_some() { tr("Rename") } else { tr("Create") }).disabled(!valid).on_click(move |_, window, cx| submit(window, cx)).into_any_element(),
            ]))
    });
}

/// The launch arguments of the current game, or of the current profile (`level`).
pub fn launch_args(ws: Entity<Workspace>, level: kastrel_core::settings::Level, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| launch_args_now(ws, level, window, cx));
}

fn launch_args_now(ws: Entity<Workspace>, level: kastrel_core::settings::Level, window: &mut Window, cx: &mut App) {
    let cur = ws.read(cx).value_at(level, kastrel_core::settings::Key::LaunchParameters).0.as_text().to_string();
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Enter arguments")).default_value(cur));
    let first = std::cell::Cell::new(true);
    window.open_dialog(cx, move |d, window, cx| {
        if first.replace(false) {
            input.update(cx, |s, cx| s.focus(window, cx));
        }
        let p = pal(cx, &ws);
        let w = ws.read(cx);
        let (modded, vanilla) = match &w.game {
            Some(g) => (
                kastrel_core::launch::launch_args(g, &w.profile_dir(), &w.profile, kastrel_core::launch::Mode::Modded).map(|a| kastrel_core::launch::quote_args(&a)).unwrap_or_else(|_| tr("These arguments will be available after installing a mod loader.").into()),
                kastrel_core::launch::launch_args(g, &w.profile_dir(), &w.profile, kastrel_core::launch::Mode::Vanilla).map(|a| kastrel_core::launch::quote_args(&a)).unwrap_or_default(),
            ),
            None => (String::new(), String::new()),
        };
        let (ws2, input2) = (ws.clone(), input.clone());
        let submit = Rc::new(move |window: &mut Window, cx: &mut App| {
            let v = input2.read(cx).value().to_string();
            window.close_dialog(cx);
            ws2.update(cx, |this, cx| this.set_value(level, kastrel_core::settings::Key::LaunchParameters, kastrel_core::settings::Value::Text(v), cx));
        });
        let on_enter = submit.clone();
        d.w(px(600.))
            // Enter saves what was typed, as the button does (and does not just close)
            .on_ok(move |_, window, cx| {
                on_enter(window, cx);
                false
            })
            .title(if level == kastrel_core::settings::Level::Profile { tr("Launch arguments of this profile") } else { tr("Set custom launch arguments") })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_sm()
                    .child(div().text_color(p.muted).child(tr("Some arguments are provided by default:")))
                    .child(div().text_xs().child(format!("Modded: {modded}")))
                    .child(div().text_xs().child(format!("Vanilla: {vanilla}")))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("These are passed to the launcher (e.g. Steam). Be careful when entering custom launch arguments.")))
                    .child(Input::new(&input)),
            )
            .footer(footer(vec![
                close_btn("la-cancel", tr("Cancel")).into_any_element(),
                Button::new("la-ok").primary().label(tr("Update launch arguments")).on_click(move |_, window, cx| submit(window, cx)).into_any_element(),
            ]))
    });
}

pub fn filters(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |d, _, cx| {
        let p = pal(cx, &ws);
        let w = ws.read(cx);
        let cats = w.packages().map(|l| l.categories.clone()).unwrap_or_default();
        let f = w.browse.filter.clone();
        let rows: Vec<AnyElement> = cats
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let state = if f.any_of.contains(&c) { 1 } else if f.all_of.contains(&c) { 2 } else if f.none_of.contains(&c) { 3 } else { 0 };
                let seg = |label: &'static str, v: usize, color: Hsla| {
                    let ws = ws.clone();
                    let c = c.clone();
                    pressable(SharedString::from(format!("f-{i}-{v}")))
                        .px_2()
                        .py_0p5()
                        .rounded(px(6.))
                        .text_xs()
                        .cursor_pointer()
                        .when(state == v, |d| d.bg(color.opacity(0.2)).text_color(color))
                        .when(state != v, |d| d.text_color(p.dim).hover(|s| s.bg(p.surface_hover)))
                        .child(label)
                        .on_click(move |_, window, cx| {
                            ws.update(cx, |this, cx| {
                                let f = &mut this.browse.filter;
                                f.any_of.retain(|x| *x != c);
                                f.all_of.retain(|x| *x != c);
                                f.none_of.retain(|x| *x != c);
                                match v {
                                    1 => f.any_of.push(c.clone()),
                                    2 => f.all_of.push(c.clone()),
                                    3 => f.none_of.push(c.clone()),
                                    _ => {}
                                }
                                cx.notify()
                            });
                            window.refresh()
                        })
                };
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .py_0p5()
                    .child(div().flex_1().text_sm().child(c.clone()))
                    .child(seg(tr("Ignore"), 0, p.muted))
                    .child(seg(tr("Or"), 1, p.accent))
                    .child(seg(tr("And"), 2, p.info))
                    .child(seg(tr("Exclude"), 3, p.danger))
                    .into_any_element()
            })
            .collect();
        let (w1, w2, w3) = (ws.clone(), ws.clone(), ws.clone());
        d.w(px(560.))
            .title(tr("Filter mod categories"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_xs().text_color(p.muted).child(tr("Or: a mod needs at least one of these categories. And: it needs all of them. Exclude: it must have none of them.")))
                    .child(div().id("cat-list").max_h(px(360.)).overflow_y_scroll().flex().flex_col().children(rows))
                    .child(Checkbox::new("nsfw").label(tr("Allow NSFW (potentially explicit) mods")).checked(f.allow_nsfw).on_click(move |c, window, cx| {
                        let c = *c;
                        w1.update(cx, |this, cx| {
                            this.browse.filter.allow_nsfw = c;
                            cx.notify()
                        });
                        window.refresh()
                    }))
                    .child(Checkbox::new("depr").label(tr("Show deprecated mods")).checked(f.show_deprecated).on_click(move |c, window, cx| {
                        let c = *c;
                        w2.update(cx, |this, cx| {
                            this.browse.filter.show_deprecated = c;
                            cx.notify()
                        });
                        window.refresh()
                    })),
            )
            .footer(footer(vec![
                Button::new("f-reset").ghost().label(tr("Reset")).on_click(move |_, window, cx| {
                    w3.update(cx, |this, cx| {
                        let f = &mut this.browse.filter;
                        f.any_of.clear();
                        f.all_of.clear();
                        f.none_of.clear();
                        f.allow_nsfw = false;
                        f.show_deprecated = false;
                        cx.notify()
                    });
                    window.refresh()
                }).into_any_element(),
                Button::new("f-apply").primary().label(tr("Apply filters")).on_click(|_, window, cx| window.close_dialog(cx)).into_any_element(),
            ]))
    });
}

pub fn dependency_strings(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| dependency_strings_now(ws, window, cx));
}

fn dependency_strings_now(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    let text = kastrel_core::export::dependency_strings(&ws.read(cx).mods);
    window.open_dialog(cx, move |d, _, cx| {
        let p = pal(cx, &ws);
        let t = text.clone();
        d.w(px(560.))
            .title(tr("Dependency string list"))
            .child(div().id("dep-scroll").max_h(px(400.)).overflow_y_scroll().p_3().rounded(px(8.)).bg(p.surface).font_family("Consolas").text_xs().children(text.lines().map(|l| div().child(l.to_string()))))
            .footer(footer(vec![
                Button::new("ds-copy").ghost().icon(IconName::Copy).label(tr("Copy")).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(t.clone()))).into_any_element(),
                Button::new("ds-close").primary().label(tr("Close")).on_click(|_, window, cx| window.close_dialog(cx)).into_any_element(),
            ]))
    });
}

pub fn reset_installation(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| reset_installation_now(ws, window, cx));
}

fn reset_installation_now(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    let (name, dir, appid, game) = {
        let w = ws.read(cx);
        let Some(g) = w.game.clone() else { return };
        (g.display_name.clone(), w.game_dir(), g.distribution(&w.platform).map(|d| d.id()).unwrap_or_default(), g)
    };
    let Some(dir) = dir else {
        error(Error::new(tr("Game folder not found"), tr("Set the game folder first.")), window, cx);
        return;
    };
    confirm(
        window,
        cx,
        format!("Clear the {name} installation directory"),
        format!("This will delete all files in {} and will prompt Steam to verify the integrity of {name}. Check the Steam window for validation progress.", dir.display()),
        tr("I understand"),
        true,
        move |_, cx| {
            let r = kastrel_core::misc::reset_installation(&game, &dir, &appid);
            ws.update(cx, |this, cx| {
                match r {
                    Ok(()) => this.toast(tr("Game folder cleared, Steam is verifying the files")),
                    Err(e) => this.error(e),
                }
                cx.notify()
            });
        },
    );
}

/// First start: offer to take over r2modman's profiles.
pub fn r2modman_offer(ws: Entity<Workspace>, count: usize, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |d, _, cx| {
        let p = pal(cx, &ws);
        let done = |ws: &Entity<Workspace>, cx: &mut App| {
            ws.update(cx, |this, _| {
                this.settings.r2modman_import_offered = true;
                this.save_settings();
            })
        };
        let (w1, w2, w3) = (ws.clone(), ws.clone(), ws.clone());
        d.w(px(560.))
            .title(tr("Bring over your r2modman profiles?"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_sm()
                    .child(format!("{} {}", plural(count, "profile"), tr("found in r2modman. Profiles, mod lists and configs are fully compatible.")))
                    .child(div().text_color(p.muted).child(tr("Copy: Kastrel gets its own copy and r2modman stays untouched. Share: both apps use r2modman's folder, so changes show up in both.")))
                    .child(div().text_xs().text_color(p.dim).child(tr("You can change this later in Settings under Data & folders."))),
            )
            .footer(footer(vec![
                Button::new("r2-no").ghost().label(tr("Not now")).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    done(&w1, cx);
                }).into_any_element(),
                Button::new("r2-share").ghost().label(tr("Share r2modman's folder")).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    done(&w2, cx);
                    w2.update(cx, |this, cx| this.set_data_folder(kastrel_core::paths::Paths::r2modman_dir(), cx));
                }).into_any_element(),
                Button::new("r2-copy").primary().icon(IconName::Import).label(tr("Copy profiles")).on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    done(&w3, cx);
                    w3.update(cx, |this, cx| this.import_r2modman(cx));
                }).into_any_element(),
            ]))
    });
}

/// Grid of emojis; clicking the selected one again clears it.
pub fn emoji_grid(p: &crate::theme::Palette, selected: Option<String>, on_pick: Rc<dyn Fn(Option<String>, &mut Window, &mut App)>) -> Div {
    let p = *p;
    div().flex().flex_wrap().gap_1().children(crate::profile_images::EMOJIS.iter().enumerate().map(move |(i, e)| {
        let sel = selected.as_deref() == Some(*e);
        let pick = on_pick.clone();
        let val = e.to_string();
        pressable(("emoji", i))
            .size(px(34.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_size(px(19.))
            .border_1()
            .bg(if sel { p.accent_soft } else { p.surface })
            .border_color(if sel { p.accent } else { hsla(0., 0., 0., 0.) })
            .hover(|s| s.bg(p.surface_hover))
            .child(e.to_string())
            .on_click(move |_, window, cx| pick(if sel { None } else { Some(val.clone()) }, window, cx))
    }))
}

/// "Share" button: code (Thunderstore, includes Kastrel extras), file, or plain mod list.
pub fn share(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |d, _, cx| {
        let p = pal(cx, &ws);
        let w = ws.read(cx);
        // Archipelago profiles can hand their connection to the receiver
        let ap_section: Option<AnyElement> = (w.ap.enabled && w.ap.is_complete()).then(|| {
            use kastrel_core::archipelago::Role;
            let o = w.ap_share;
            let (w1, w2, w3, w4) = (ws.clone(), ws.clone(), ws.clone(), ws.clone());
            let role_btn = |id: &'static str, label: &'static str, selected: bool| {
                pressable(id)
                    .selected(selected)
                    .flex_1()
                    .px_3()
                    .py_1p5()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if selected { p.accent } else { p.border })
                    .bg(if selected { p.accent_soft } else { p.surface })
                    .hover(|s| s.bg(p.surface_hover))
                    .cursor_pointer()
                    .text_xs()
                    .text_center()
                    .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(label)
            };
            card(&p)
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .text_sm()
                .child(div().flex().items_center().gap_2().child(icon(IconName::Globe).size_4().text_color(p.accent)).child(div().font_weight(FontWeight::SEMIBOLD).child("Archipelago")))
                .child(Checkbox::new("share-ap").label(tr("Send the Archipelago connection along (server and slot)")).checked(o.include).on_click(move |c, window, cx| {
                    w1.update(cx, |this, _| this.ap_share.include = *c);
                    window.refresh()
                }))
                .when(o.include, |d| {
                    d.child(Checkbox::new("share-ap-pw").label(tr("Include the password")).checked(o.password).on_click(move |c, window, cx| {
                        w2.update(cx, |this, _| this.ap_share.password = *c);
                        window.refresh()
                    }))
                    .child(div().pt_1().text_xs().text_color(p.muted).child(tr("The receiver will")))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(role_btn("share-ap-join", tr("join my lobby"), o.role == Role::Join).on_click(move |_, window, cx| {
                                w3.update(cx, |this, _| this.ap_share.role = Role::Join);
                                window.refresh()
                            }))
                            .child(role_btn("share-ap-host", tr("host the lobby"), o.role == Role::Host).on_click(move |_, window, cx| {
                                w4.update(cx, |this, _| this.ap_share.role = Role::Host);
                                window.refresh()
                            })),
                    )
                    .child(div().text_xs().text_color(p.dim).child(tr("Anyone who has the code or the file can read what you send along.")))
                })
                .into_any_element()
        });
        let empty = w.mods.is_empty();
        let has_extras = w.meta.emoji.is_some() || w.meta.icon.is_some() || w.meta.banner.is_some();
        let profile = w.profile.clone();
        let n = w.mods.len();
        let option = |id: &'static str, ic: IconName, title: &'static str, desc: String| {
            pressable(id)
                .flex()
                .items_center()
                .gap_4()
                .p_4()
                .rounded(px(12.))
                .bg(p.surface)
                .border_1()
                .border_color(p.border)
                .cursor_pointer()
                .hover(|s| s.bg(p.surface_hover).border_color(p.accent.opacity(0.5)))
                .child(div().size(px(40.)).rounded(px(10.)).bg(p.accent_soft).flex().items_center().justify_center().child(icon(ic).size_5().text_color(p.accent)))
                .child(div().flex_1().min_w_0().flex().flex_col().gap_0p5().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(tr(title))).child(div().text_xs().text_color(p.muted).child(desc)))
        };
        let (a, b, c) = (ws.clone(), ws.clone(), ws.clone());
        d.w(px(560.))
            .title(format!("{} \"{profile}\"", tr("Share profile")))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when(empty, |d| d.child(banner(&p, p.warning, IconName::TriangleAlert).child(tr("The profile must contain at least one mod to export it as a code."))))
                    .children(ap_section)
                    .child(
                        option(
                            "share-code",
                            IconName::Share2,
                            "Create share code",
                            format!(
                                "{} {}",
                                tr("A short code your friends can paste into Kastrel or r2modman."),
                                if has_extras { tr("Emoji, icon and banner are included (Kastrel only).") } else { "" }
                            ),
                        )
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            a.update(cx, |this, cx| this.export_code(cx));
                        }),
                    )
                    .child(option("share-file", IconName::Upload, "Save as file (.r2z)", tr("A file you can send or keep as a backup. Compatible with r2modman.").to_string()).on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        b.update(cx, |this, cx| this.export_file(cx));
                    }))
                    .child(option("share-list", IconName::ScrollText, "Copy mod list", format!("{} ({})", tr("Plain text list of all mods with versions."), plural(n, "mod"))).on_click(move |_, window, cx| {
                        let text = kastrel_core::export::dependency_strings(&c.read(cx).mods);
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        window.close_dialog(cx);
                        window.push_notification(gpui_kit::component::notification::Notification::success(tr("Mod list copied to clipboard")), cx);
                    })),
            )
            .footer(footer(vec![close_btn("share-close", tr("Close")).into_any_element()]))
    });
}

/// Customise the current profile: name, emoji, icon and banner.
pub fn profile_customize(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| profile_customize_now(ws, window, cx));
}

fn profile_customize_now(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    let (name, meta, dir) = {
        let w = ws.read(cx);
        (w.profile.clone(), w.meta.clone(), w.profile_dir())
    };
    let is_default = name == profile::DEFAULT;
    let input = cx.new(|cx| InputState::new(window, cx).default_value(name.clone()));
    window.subscribe(&input, cx, |_, _: &InputEvent, window, _| window.refresh()).detach();
    let state = Rc::new(RefCell::new(meta));
    let busy = Rc::new(std::cell::Cell::new(false));
    let crop: Rc<RefCell<Option<Rc<RefCell<crate::crop::CropState>>>>> = Rc::new(RefCell::new(None));
    // choose a file → load it (SVG is rasterised) in the background → show the crop frame
    let pick_image = {
        let (crop, busy) = (crop.clone(), busy.clone());
        Rc::new(move |banner: bool, cx: &mut App| {
            let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(tr("Choose image").into()) });
            let (crop, busy) = (crop.clone(), busy.clone());
            cx.spawn(async move |cx| {
                let Ok(Ok(Some(paths))) = rx.await else { return };
                let Some(src) = paths.into_iter().next() else { return };
                busy.set(true);
                let _ = cx.update(|cx| cx.refresh_windows());
                let kind = if banner { crate::profile_images::Kind::Banner } else { crate::profile_images::Kind::Icon };
                let is_svg = src.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz"));
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let img = crate::profile_images::load(&src)?;
                        let preview = crate::profile_images::preview(&img)?;
                        Ok::<_, String>(crate::crop::CropState::new(img, preview, kind, is_svg))
                    })
                    .await;
                busy.set(false);
                let _ = cx.update(|cx| {
                    match res {
                        Ok(st) => *crop.borrow_mut() = Some(Rc::new(RefCell::new(st))),
                        Err(e) => log::warn!("image import failed: {e}"),
                    }
                    cx.refresh_windows();
                });
            })
            .detach();
        })
    };
    // save the cropped image into the profile's meta folder
    let apply_crop = {
        let (crop, state, dir, busy) = (crop.clone(), state.clone(), dir.clone(), busy.clone());
        Rc::new(move |cx: &mut App| {
            let Some(cs) = crop.borrow_mut().take() else { return };
            let (img, rect, kind) = {
                let c = cs.borrow();
                c.cleanup();
                (c.img.clone(), c.rect, c.kind)
            };
            let (state, busy) = (state.clone(), busy.clone());
            let meta_dir = profile::meta_dir(&dir);
            busy.set(true);
            cx.refresh_windows();
            cx.spawn(async move |cx| {
                let res = cx.background_executor().spawn(async move { crate::profile_images::save_cropped(&img, rect, &meta_dir, kind) }).await;
                busy.set(false);
                let _ = cx.update(|cx| {
                    match res {
                        Ok(file) => {
                            let mut s = state.borrow_mut();
                            if kind == crate::profile_images::Kind::Banner { s.banner = Some(file) } else { s.icon = Some(file) }
                        }
                        Err(e) => log::warn!("image import failed: {e}"),
                    }
                    cx.refresh_windows();
                });
            })
            .detach();
        })
    };
    window.open_dialog(cx, move |d, window, cx| {
        let p = pal(cx, &ws);
        let existing: Vec<String> = ws.read(cx).profiles.iter().filter(|x| **x != name).cloned().collect();
        let check = profile::check_name(&input.read(cx).value(), &existing);
        let name_ok = is_default || matches!(check, profile::NameCheck::Valid(_)) || input.read(cx).value() == name.as_str();
        let m = state.borrow().clone();
        let icon_p = profile::icon_path(&dir, &m);
        let banner_p = profile::banner_path(&dir, &m);
        let s_emoji = state.clone();
        let (pi1, pi2) = (pick_image.clone(), pick_image.clone());
        let (s1, s2) = (state.clone(), state.clone());
        let (ws2, state2, input2, name2, dir2) = (ws.clone(), state.clone(), input.clone(), name.clone(), dir.clone());
        let label = |t: &'static str| div().pt_2().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.muted).child(tr(t));
        // cropping step: replaces the form until applied or cancelled
        if let Some(cs) = crop.borrow().clone() {
            let is_banner = cs.borrow().kind == crate::profile_images::Kind::Banner;
            let (z1, z2, z3, z4) = (cs.clone(), cs.clone(), cs.clone(), cs.clone());
            let (crop_cancel, apply) = (crop.clone(), apply_crop.clone());
            return d
                .w(px(640.))
                .title(if is_banner { tr("Crop banner") } else { tr("Crop icon") })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(crate::crop::view(cs, 592., 380., p.accent, window, cx))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(Button::new("crop-out").small().ghost().icon(IconName::Minus).on_click(move |_, window, _| {
                                    z1.borrow_mut().zoom(1.15);
                                    window.refresh()
                                }))
                                .child(Button::new("crop-in").small().ghost().icon(IconName::Plus).on_click(move |_, window, _| {
                                    z2.borrow_mut().zoom(1. / 1.15);
                                    window.refresh()
                                }))
                                .child(div().w(px(1.)).h(px(18.)).mx_1().bg(p.border))
                                .child(Button::new("crop-fit").small().ghost().icon(IconName::Minimize).label(tr("Fit")).tooltip(tr("Show the whole image; the rest stays transparent")).on_click(move |_, window, _| {
                                    z3.borrow_mut().fit();
                                    window.refresh()
                                }))
                                .child(Button::new("crop-fill").small().ghost().icon(IconName::Maximize).label(tr("Fill")).tooltip(tr("Fill the frame completely; edges are cut off")).on_click(move |_, window, _| {
                                    z4.borrow_mut().fill();
                                    window.refresh()
                                }))
                                .child(div().flex_1().text_xs().text_color(p.dim).child(tr("Drag to move the frame, scroll to zoom."))),
                        ),
                )
                .footer(footer(vec![
                    Button::new("crop-cancel")
                        .label(tr("Back"))
                        .on_click(move |_, window, _| {
                            if let Some(c) = crop_cancel.borrow_mut().take() {
                                c.borrow().cleanup();
                            }
                            window.refresh()
                        })
                        .into_any_element(),
                    Button::new("crop-ok").primary().icon(IconName::Check).label(tr("Apply")).on_click(move |_, _, cx| apply(cx)).into_any_element(),
                ]));
        }
        let ok = name_ok && !busy.get();
        let submit = Rc::new(move |window: &mut Window, cx: &mut App| {
            if !ok {
                return;
            }
            let meta = state2.borrow().clone();
            let new_name = input2.read(cx).value().trim().to_string();
            window.close_dialog(cx);
            let (name, dir) = (name2.clone(), dir2.clone());
            ws2.update(cx, |this, cx| {
                if let Err(e) = profile::save_meta(&dir, &meta) {
                    this.error(e);
                }
                this.refresh_profiles();
                this.meta = meta;
                if !is_default && new_name != name {
                    let pdir = this.paths.profiles_dir(&this.folder());
                    if let profile::NameCheck::Valid(n) = profile::check_name(&new_name, &this.profiles.iter().filter(|x| **x != name).cloned().collect::<Vec<_>>()) {
                        match profile::rename(&pdir, &name, &n) {
                            Ok(()) => {
                                this.record(UndoAction::ProfileRename { game: this.sid(), old: name.clone(), new: n.clone() });
                                this.refresh_profiles();
                                this.select_profile(&n, cx);
                            }
                            Err(e) => this.error(e),
                        }
                    }
                }
                cx.notify()
            });
        });
        let on_enter = submit.clone();
        d.w(px(640.))
            // Enter saves when the name is fine; otherwise the dialog stays with what was entered
            .on_ok(move |_, window, cx| {
                on_enter(window, cx);
                false
            })
            .title(tr("Customise profile"))
            .child(
                div()
                    .id("customise-body")
                    .max_h(px(560.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_sm()
                    .when(!is_default, |d| d.child(label("Name")).child(Input::new(&input)))
                    .child(label("Emoji"))
                    .child(emoji_grid(&p, m.emoji.clone(), Rc::new(move |v, window, _| {
                        s_emoji.borrow_mut().emoji = v;
                        window.refresh()
                    })))
                    .child(label("Icon"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(div().size(px(56.)).rounded(px(12.)).overflow_hidden().bg(p.surface_active).flex().items_center().justify_center().map(|d| match (&icon_p, &m.emoji) {
                                (Some(i), _) => d.child(img(i.clone()).size_full().rounded(px(12.))),
                                (None, Some(e)) => d.text_size(px(28.)).child(e.clone()),
                                _ => d.child(icon(IconName::Image).size_5().text_color(p.dim)),
                            }))
                            .child(Button::new("icon-pick").small().ghost().icon(IconName::ImagePlus).label(tr("Choose image…")).loading(busy.get()).on_click(move |_, _, cx| pi1(false, cx)))
                            .when(icon_p.is_some(), |d| {
                                d.child(Button::new("icon-rm").small().ghost().icon(IconName::Trash).label(tr("Remove")).on_click(move |_, window, _| {
                                    s1.borrow_mut().icon = None;
                                    window.refresh()
                                }))
                            })
                            .child(div().text_xs().text_color(p.dim).child(tr("PNG, JPG, WebP or SVG. You can crop it afterwards."))),
                    )
                    .child(label("Banner"))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().w_full().h(px(140.)).rounded(px(12.)).overflow_hidden().bg(p.surface_active).flex().items_center().justify_center().map(|d| match &banner_p {
                                Some(b) => d.child(img(b.clone()).size_full().rounded(px(12.)).object_fit(ObjectFit::Cover)),
                                None => d.child(div().text_xs().text_color(p.dim).child(tr("No banner. The game artwork is shown instead."))),
                            }))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(Button::new("banner-pick").small().ghost().icon(IconName::ImagePlus).label(tr("Choose image…")).loading(busy.get()).on_click(move |_, _, cx| pi2(true, cx)))
                                    .when(banner_p.is_some(), |d| {
                                        d.child(Button::new("banner-rm").small().ghost().icon(IconName::Trash).label(tr("Remove")).on_click(move |_, window, _| {
                                            s2.borrow_mut().banner = None;
                                            window.refresh()
                                        }))
                                    })
                                    .child(div().text_xs().text_color(p.dim).child(tr("Cropped to 4:1 (1920×480). SVG works too."))),
                            ),
                    ),
            )
            .footer(footer(vec![
                close_btn("cu-cancel", tr("Cancel")).into_any_element(),
                Button::new("cu-ok").primary().label(tr("Save")).disabled(!name_ok || busy.get()).on_click(move |_, window, cx| submit(window, cx)).into_any_element(),
            ]))
    });
}

/// New release: notes and the choice to install, wait or skip this version.
pub fn update(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| update_now(ws, window, cx));
}

fn update_now(ws: Entity<Workspace>, window: &mut Window, cx: &mut App) {
    let UpdateState::Available(release) = ws.read(cx).update.clone() else { return };
    window.open_dialog(cx, move |d, _, cx| {
        let p = pal(cx, &ws);
        let notes = if release.notes.trim().is_empty() { tr("No release notes.").to_string() } else { release.notes.clone() };
        let page = release.page.clone();
        let (skip_ws, install_ws) = (ws.clone(), ws.clone());
        d.w(px(620.))
            .title(format!("{} {}", tr("Update available:"), release.tag))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .text_sm()
                    .child(div().text_color(p.muted).child(format!("{} v{} · {} {}", tr("Installed:"), kastrel_core::APP_VERSION, tr("New:"), release.tag)))
                    .child(
                        div()
                            .id("update-notes")
                            .max_h(px(340.))
                            .overflow_y_scroll()
                            .p_3()
                            .rounded(px(8.))
                            .bg(p.surface)
                            .child(gpui_kit::component::text::TextView::markdown("update-notes-md", notes).selectable(true)),
                    )
                    .child(Button::new("update-page").ghost().small().icon(IconName::ExternalLink).label(tr("Release page on GitHub")).on_click(move |_, _, cx| cx.open_url(&page))),
            )
            .footer(footer(vec![
                Button::new("update-skip")
                    .ghost()
                    .label(tr("Skip this version"))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        skip_ws.update(cx, |this, cx| {
                            this.skip_update();
                            cx.notify()
                        });
                    })
                    .into_any_element(),
                close_btn("update-later", tr("Later")).into_any_element(),
                Button::new("update-install")
                    .primary()
                    .icon(IconName::CloudDownload)
                    .label(tr("Install update"))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        install_ws.update(cx, |this, cx| {
                            this.install_update();
                            cx.notify()
                        });
                    })
                    .into_any_element(),
            ]))
    });
}

#[cfg(test)]
#[path = "tests/dialogs.rs"]
mod tests;
