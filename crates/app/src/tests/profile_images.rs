//! Profile images: loading what is not an image, the crop preview, padded icons, thumbnails.
use super::{contain_rect, default_rect, load, preview, save_cropped, thumbnail, Kind, EMOJIS};
use image::{DynamicImage, GenericImageView};

fn opaque(w: u32, h: u32) -> DynamicImage {
    DynamicImage::ImageRgb8(image::RgbImage::from_pixel(w, h, image::Rgb([200, 30, 30])))
}

#[test]
fn aspects() {
    assert_eq!(Kind::Icon.aspect(), 1.);
    assert_eq!(Kind::Banner.aspect(), 4.);
    assert!(EMOJIS.len() > 40);
}

#[test]
fn rects_for_tall_and_wide_images() {
    let tall = opaque(100, 300);
    assert_eq!(default_rect(&tall, Kind::Icon), (0., 100., 100., 100.));
    assert_eq!(contain_rect(&tall, Kind::Icon), (-100., 0., 300., 300.));
    let wide = opaque(300, 100);
    assert_eq!(default_rect(&wide, Kind::Icon), (100., 0., 100., 100.));
    assert_eq!(contain_rect(&wide, Kind::Icon), (0., -100., 300., 300.));
}

#[test]
fn load_reports_what_is_not_an_image() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.png");
    assert!(load(&missing).unwrap_err().contains("missing.png"));
    let text = dir.path().join("notes.png");
    std::fs::write(&text, "not a picture").unwrap();
    assert!(load(&text).is_err());
    let svg = dir.path().join("broken.SVG");
    std::fs::write(&svg, "<svg this is not").unwrap();
    assert!(load(&svg).unwrap_err().contains("broken.SVG"));
    assert!(load(&dir.path().join("gone.svgz")).unwrap_err().contains("gone.svgz"));
    // a raster that is one
    let png = dir.path().join("ok.png");
    opaque(8, 4).save(&png).unwrap();
    assert_eq!(load(&png).unwrap().dimensions(), (8, 4));
}

#[test]
fn svg_without_size_still_renders() {
    let dir = tempfile::tempdir().unwrap();
    let svg = dir.path().join("square.svgz");
    // a plain (uncompressed) file with the svgz extension is read all the same
    std::fs::write(&svg, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 20"><rect width="10" height="20" fill="#00f"/></svg>"##).unwrap();
    let img = load(&svg).unwrap();
    assert_eq!(img.dimensions(), (1024, 2048));
}

#[test]
fn preview_shrinks_large_images() {
    let big = preview(&opaque(2800, 700)).unwrap();
    let small = preview(&opaque(300, 200)).unwrap();
    assert_eq!(image::open(&big).unwrap().dimensions(), (1400, 350));
    assert_eq!(image::open(&small).unwrap().dimensions(), (300, 200));
    let _ = std::fs::remove_file(big);
    let _ = std::fs::remove_file(small);
}

#[test]
fn padded_icon_keeps_transparency() {
    let dir = tempfile::tempdir().unwrap();
    let img = opaque(100, 50);
    let r = contain_rect(&img, Kind::Icon);
    let name = save_cropped(&img, r, dir.path(), Kind::Icon).unwrap();
    let icon = image::open(dir.path().join(&name)).unwrap().to_rgba8();
    assert_eq!(icon.dimensions(), (256, 256));
    assert_eq!(icon.get_pixel(128, 5).0[3], 0, "the bar above the image is transparent");
    assert_eq!(icon.get_pixel(128, 128).0[3], 255);
}

#[test]
fn transparent_source_banner_stays_png() {
    let dir = tempfile::tempdir().unwrap();
    let img = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(400, 100, image::Rgba([1, 2, 3, 128])));
    let name = save_cropped(&img, default_rect(&img, Kind::Banner), dir.path(), Kind::Banner).unwrap();
    assert!(name.ends_with(".png"), "{name}");
}

#[test]
fn save_fails_where_no_folder_can_be() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a-file");
    std::fs::write(&file, "x").unwrap();
    let img = opaque(10, 10);
    assert!(save_cropped(&img, (0., 0., 10., 10.), &file.join("meta"), Kind::Icon).is_err());
}

#[test]
fn thumbnails_are_cached_until_the_source_changes() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("icon.png");
    opaque(256, 256).save(&src).unwrap();
    let cache = dir.path().join("thumbs");
    let t = thumbnail(&src, 40, &cache).unwrap();
    assert_eq!(image::open(&t).unwrap().dimensions(), (40, 40));
    let made = std::fs::metadata(&t).unwrap().modified().unwrap();
    // asked again: the cached file is used
    assert_eq!(thumbnail(&src, 40, &cache).unwrap(), t);
    assert_eq!(std::fs::metadata(&t).unwrap().modified().unwrap(), made);
    // the source changed after the thumbnail was made: made again
    std::thread::sleep(std::time::Duration::from_millis(20));
    opaque(64, 64).save(&src).unwrap();
    let f = std::fs::File::options().write(true).open(&src).unwrap();
    f.set_modified(made + std::time::Duration::from_secs(5)).unwrap();
    drop(f);
    assert_eq!(thumbnail(&src, 40, &cache).unwrap(), t);
    assert!(std::fs::metadata(&t).unwrap().modified().unwrap() > made);
    // no image there: nothing
    assert!(thumbnail(&dir.path().join("none.png"), 40, &cache).is_none());
    let bad = dir.path().join("bad.png");
    std::fs::write(&bad, "nope").unwrap();
    assert!(thumbnail(&bad, 40, &cache).is_none());
    // the cache folder cannot be made
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, "x").unwrap();
    assert!(thumbnail(&src, 40, &blocker.join("thumbs")).is_none());
}
