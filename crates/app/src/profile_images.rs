//! Profile icon/banner images: loaded (raster or SVG), cropped to a fixed aspect,
//! resized and stored in the profile's Kastrel meta folder.
use image::{DynamicImage, GenericImageView};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Icon,
    Banner,
}

impl Kind {
    /// Width / height of the saved image.
    pub fn aspect(self) -> f32 {
        match self {
            Kind::Icon => 1.,
            Kind::Banner => BANNER_W as f32 / BANNER_H as f32,
        }
    }
}

const ICON_SIZE: u32 = 256;
const BANNER_W: u32 = 1920;
const BANNER_H: u32 = 480;
/// SVGs are rasterised so that their longer side has this many pixels.
const SVG_RASTER: f32 = 2048.;

/// Load an image file; SVG/SVGZ are rasterised.
pub fn load(src: &Path) -> Result<DynamicImage, String> {
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if ext == "svg" || ext == "svgz" {
        return load_svg(src);
    }
    image::open(src).map_err(|e| format!("{}: {e}", src.display()))
}

fn load_svg(src: &Path) -> Result<DynamicImage, String> {
    let data = std::fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
    let mut opt = resvg::usvg::Options { resources_dir: src.parent().map(Path::to_path_buf), ..Default::default() };
    opt.fontdb_mut().load_system_fonts();
    let tree = resvg::usvg::Tree::from_data(&data, &opt).map_err(|e| format!("{}: {e}", src.display()))?;
    let size = tree.size();
    let scale = SVG_RASTER / size.width().max(size.height()).max(1.);
    let (w, h) = (((size.width() * scale).round() as u32).max(1), ((size.height() * scale).round() as u32).max(1));
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).ok_or("SVG is too large")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    image::RgbaImage::from_raw(w, h, rgba).map(DynamicImage::ImageRgba8).ok_or_else(|| "SVG could not be rendered".into())
}

/// Write a downscaled copy for the crop preview into the temp folder.
pub fn preview(img: &DynamicImage) -> Result<PathBuf, String> {
    let small = if img.width().max(img.height()) > 1400 { img.resize(1400, 1400, image::imageops::FilterType::Triangle) } else { img.clone() };
    let path = std::env::temp_dir().join(format!("kastrel-crop-{}.png", chrono::Utc::now().timestamp_millis()));
    small.save(&path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Largest centred rectangle of `kind`'s aspect inside the image: (x, y, w, h) in pixels.
pub fn default_rect(img: &DynamicImage, kind: Kind) -> (f32, f32, f32, f32) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let a = kind.aspect();
    let (cw, ch) = if w / h > a { (h * a, h) } else { (w, w / a) };
    ((w - cw) / 2., (h - ch) / 2., cw, ch)
}

/// Smallest centred rectangle of `kind`'s aspect that contains the whole image (x, y, w, h; may be negative).
pub fn contain_rect(img: &DynamicImage, kind: Kind) -> (f32, f32, f32, f32) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let a = kind.aspect();
    let (cw, ch) = if w / h > a { (w, w / a) } else { (h * a, h) };
    ((w - cw) / 2., (h - ch) / 2., cw, ch)
}

/// Cut `rect` out of `img`. Parts of the rectangle outside the image become transparent.
/// Returns the cut-out and whether it contains transparent padding.
fn cut(img: &DynamicImage, rect: (f32, f32, f32, f32)) -> (DynamicImage, bool) {
    let (iw, ih) = img.dimensions();
    let (x, y) = (rect.0.round() as i64, rect.1.round() as i64);
    let (w, h) = ((rect.2.round() as i64).max(1), (rect.3.round() as i64).max(1));
    if x >= 0 && y >= 0 && x + w <= iw as i64 && y + h <= ih as i64 {
        return (img.crop_imm(x as u32, y as u32, w as u32, h as u32), false);
    }
    let mut canvas = image::RgbaImage::new(w as u32, h as u32);
    image::imageops::overlay(&mut canvas, &img.to_rgba8(), -x, -y);
    (DynamicImage::ImageRgba8(canvas), true)
}

/// Crop `rect` (x, y, w, h in source pixels; may extend beyond the image) out of `img`,
/// resize it for `kind` and save it into `meta_dir`. Returns the file name.
pub fn save_cropped(img: &DynamicImage, rect: (f32, f32, f32, f32), meta_dir: &Path, kind: Kind) -> Result<String, String> {
    std::fs::create_dir_all(meta_dir).map_err(|e| e.to_string())?;
    let (cropped, padded) = cut(img, rect);
    let (w, _) = cropped.dimensions();
    let stamp = chrono::Utc::now().timestamp_millis();
    match kind {
        Kind::Icon => {
            let icon = cropped.resize_exact(ICON_SIZE, ICON_SIZE, image::imageops::FilterType::Lanczos3);
            let name = format!("icon-{stamp}.png");
            icon.save(meta_dir.join(&name)).map_err(|e| e.to_string())?;
            Ok(name)
        }
        Kind::Banner => {
            // never upscale small crops; keep the aspect exact
            let tw = w.min(BANNER_W);
            let th = ((tw as f32) / kind.aspect()).round().max(1.) as u32;
            let banner = cropped.resize_exact(tw, th, image::imageops::FilterType::Lanczos3);
            // transparency (fit padding or a transparent source) needs PNG; photos stay JPEG
            if padded || img.color().has_alpha() {
                let name = format!("banner-{stamp}.png");
                banner.save(meta_dir.join(&name)).map_err(|e| e.to_string())?;
                return Ok(name);
            }
            let name = format!("banner-{stamp}.jpg");
            let rgb = banner.to_rgb8();
            let f = std::fs::File::create(meta_dir.join(&name)).map_err(|e| e.to_string())?;
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), 88);
            enc.encode_image(&rgb).map_err(|e| e.to_string())?;
            Ok(name)
        }
    }
}

/// Small, properly downscaled copy of an icon for tiny UI spots (menus), cached in `cache_dir`.
/// The GPU scales large images without mipmaps, which makes them look jagged/cut at ~20 px.
pub fn thumbnail(src: &Path, size: u32, cache_dir: &Path) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    src.hash(&mut h);
    let dst = cache_dir.join(format!("thumb-{:016x}-{size}.png", h.finish()));
    let fresh = |d: &Path| -> bool {
        match (std::fs::metadata(d).and_then(|m| m.modified()), std::fs::metadata(src).and_then(|m| m.modified())) {
            (Ok(t), Ok(s)) => t >= s,
            _ => false,
        }
    };
    if !fresh(&dst) {
        let img = image::open(src).ok()?;
        std::fs::create_dir_all(cache_dir).ok()?;
        img.resize(size, size, image::imageops::FilterType::Lanczos3).save(&dst).ok()?;
    }
    Some(dst)
}

/// Emojis offered in the picker (gaming-ish first).
pub const EMOJIS: &[&str] = &[
    "🎮", "🕹️", "👾", "🚀", "🔥", "⭐", "💎", "⚡", "🌙", "☀️", "🌈", "❄️", "💀", "👻", "🎃", "🤖", "🧠", "👑",
    "🐺", "🦊", "🐉", "🐸", "🐱", "🐶", "🦄", "🐙", "🦈", "🍕", "🍔", "🍺", "🧪", "🛠️", "⚔️", "🛡️", "🏹", "🎯",
    "🏆", "🎲", "🧩", "🎵", "🎨", "📦", "🌲", "🏝️", "🏔️", "💣", "❤️", "💚", "💙", "💜", "🧡", "🖤",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_load_and_crop() {
        let dir = std::env::temp_dir().join(format!("kastrel-img-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let svg = dir.join("t.svg");
        std::fs::write(&svg, r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><rect width="200" height="100" fill="#3a6"/><circle cx="100" cy="50" r="40" fill="#fff"/></svg>"##).unwrap();
        let img = load(&svg).unwrap();
        assert_eq!((img.width(), img.height()), (2048, 1024));
        // opaque green in the corner, white in the middle
        let px = img.to_rgba8();
        assert_eq!(px.get_pixel(2, 2).0, [0x33, 0xaa, 0x66, 255]);
        assert_eq!(px.get_pixel(1024, 512).0, [255, 255, 255, 255]);

        let r = default_rect(&img, Kind::Banner);
        assert!((r.2 / r.3 - 4.).abs() < 0.01);
        let banner = save_cropped(&img, r, &dir, Kind::Banner).unwrap();
        let b = image::open(dir.join(&banner)).unwrap();
        assert_eq!((b.width(), b.height()), (1920, 480));

        let icon = save_cropped(&img, (100., 100., 500., 500.), &dir, Kind::Icon).unwrap();
        let i = image::open(dir.join(&icon)).unwrap();
        assert_eq!((i.width(), i.height()), (256, 256));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[path = "tests/profile_images.rs"]
mod more_tests;

#[cfg(test)]
mod fit_tests {
    use super::*;

    #[test]
    fn fit_pads_transparent_png() {
        let dir = std::env::temp_dir().join(format!("kastrel-fit-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // opaque 100×100 square → 4:1 banner: whole image fits, sides transparent
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(100, 100, image::Rgb([200, 30, 30])));
        let r = contain_rect(&img, Kind::Banner);
        assert_eq!((r.2.round(), r.3.round()), (400., 100.));
        let name = save_cropped(&img, r, &dir, Kind::Banner).unwrap();
        assert!(name.ends_with(".png"), "padded banner must keep transparency: {name}");
        let b = image::open(dir.join(&name)).unwrap().to_rgba8();
        assert_eq!(b.dimensions(), (400, 100));
        assert_eq!(b.get_pixel(5, 50).0[3], 0, "padding is transparent");
        assert_eq!(b.get_pixel(200, 50).0, [200, 30, 30, 255], "image is centred");
        // plain fill crop of an opaque image stays JPEG
        let name = save_cropped(&img, default_rect(&img, Kind::Banner), &dir, Kind::Banner).unwrap();
        assert!(name.ends_with(".jpg"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
