//! The game page around the lists: the hero folding away on scroll, moving the mod files to
//! another folder, a profile's own banner, narrow and wide windows. A child of `pages::game`.
use crate::state::Page;
use crate::tests::harness::*;
use gpui::TestAppContext;
use gpui_kit::{point, px, size};

#[gpui::test]
fn the_hero_folds_away_when_the_list_is_scrolled(cx: &mut TestAppContext) {
    let f = fixture();
    // enough mods for the list to scroll
    let many: String = (0..60).map(|i| mod_entry("Many", &format!("Mod{i}"), (1, 0, 0), true)).collect();
    std::fs::write(f.profile_dir("Default").join("mods.yml"), many).unwrap();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.navigate(Page::Installed, cx)));
    settle(&mut vcx);
    vcx.update(|_, cx| ws.read(cx).hero_scroll.set_offset(point(px(0.), px(-400.))));
    for _ in 0..20 {
        settle(&mut vcx);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    vcx.update(|_, cx| assert!(ws.read(cx).hero_collapsed, "scrolled down: folded"));
    vcx.update(|_, cx| ws.read(cx).hero_scroll.set_offset(point(px(0.), px(0.))));
    for _ in 0..20 {
        settle(&mut vcx);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    vcx.update(|_, cx| assert!(!ws.read(cx).hero_collapsed, "back at the top: open again"));
}

#[gpui::test]
fn mod_files_move_to_another_folder_and_back(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    let target = f.dir.path().join("Elsewhere").join(FOLDER);
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.pick_storage_folder(cx)));
    settle(&mut vcx);
    vcx.simulate_path_prompt_response({
        let t = target.parent().unwrap().to_path_buf();
        move |_| Some(vec![t])
    });
    assert!(pump(&mut vcx, &ws, |w| w.moving.is_none() && w.settings.game_storage.contains_key(FOLDER)));
    assert!(target.join("profiles").join("Default").join("mods.yml").exists(), "the profiles moved along");
    vcx.update(|_, cx| assert_eq!(ws.read(cx).mods.len(), 3, "and are read from there"));
    // the same folder again: nothing to do
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.move_storage(target.clone(), cx)));
    vcx.update(|_, cx| assert!(ws.read(cx).moving.is_none()));
    // back to the default
    let default = f.data().join(FOLDER);
    vcx.update(|_, cx| ws.update(cx, |w, cx| w.move_storage(default.clone(), cx)));
    vcx.update(|_, cx| assert!(ws.read(cx).moving.is_some(), "shown while it runs"));
    settle(&mut vcx);
    assert!(pump(&mut vcx, &ws, |w| w.moving.is_none() && !w.settings.game_storage.contains_key(FOLDER)));
    assert!(default.join("profiles").join("Default").join("mods.yml").exists());
    // with no game nothing moves
    vcx.update(|_, cx| ws.update(cx, |w, cx| {
        w.game = None;
        w.move_storage(target.clone(), cx);
        w.refresh_storage();
    }));
}

#[gpui::test]
fn a_profile_with_a_banner_of_its_own(cx: &mut TestAppContext) {
    let f = fixture();
    let meta = f.profile_dir("Default").join("_state").join("kastrel-local");
    std::fs::create_dir_all(&meta).unwrap();
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(8, 4, image::Rgba([200, 50, 50, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    std::fs::write(meta.join("banner.png"), png).unwrap();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| {
        w.meta.banner = Some("banner.png".into());
        w.navigate(Page::Installed, cx);
    }));
    settle(&mut vcx);
}

#[gpui::test]
fn the_hero_in_narrow_and_wide_windows(cx: &mut TestAppContext) {
    let f = fixture();
    let (ws, mut vcx) = open(&f, cx);
    vcx.update(|_, cx| ws.update(cx, |w, cx| {
        w.playtimes.insert("Default".into(), 3 * 3600 + 20 * 60);
        w.navigate(Page::Installed, cx);
    }));
    for (w, h) in [(960., 600.), (1200., 800.), (1700., 1000.), (2400., 1300.)] {
        vcx.simulate_resize(size(px(w), px(h)));
        settle(&mut vcx);
        settle(&mut vcx);
    }
}
