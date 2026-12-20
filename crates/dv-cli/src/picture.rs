//! Reading the image files the user gives: anything macOS can read.

use image::{DynamicImage, ImageDecoder, ImageFormat, Rgba, RgbaImage, imageops};
use std::path::Path;

/// Side of an avatar, in pixels: a little over what the largest one is drawn at.
const AVATAR: u32 = 96;

/// An image file, upright. One without a size of its own (SVG) is drawn `size` large, if given.
pub fn read(path: &Path, size: Option<u32>) -> Option<DynamicImage> {
    let decode = |path: &Path| -> image::ImageResult<DynamicImage> {
        let mut decoder = image::ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        Ok(image)
    };
    if let Ok(image) = decode(path) {
        return Some(image);
    }
    // What macOS reads and we don't: HEIC, above all.
    static READS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = READS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("dv-image-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let png = dir.join("image.png");
    let mut sips = std::process::Command::new("/usr/bin/sips");
    sips.args(["-s", "format", "png"]);
    if let Some(size) = size {
        sips.args(["-Z", &size.to_string()]);
    }
    let done = sips.arg(path).arg("--out").arg(&png).output();
    let image = done.ok().filter(|o| o.status.success()).and_then(|_| decode(&png).ok());
    let _ = std::fs::remove_dir_all(dir);
    image
}

/// The image at `path` as an avatar, a PNG: its middle, as a square, on white where it is
/// see-through (logos are made for that).
pub fn avatar(path: &Path) -> Option<Vec<u8>> {
    let image = read(path, Some(4 * AVATAR))?;
    let side = image.width().min(image.height());
    let mut square = image.crop_imm((image.width() - side) / 2, (image.height() - side) / 2, side, side);
    if side > AVATAR {
        square = square.resize_exact(AVATAR, AVATAR, imageops::FilterType::Lanczos3);
    }
    let mut out = RgbaImage::from_pixel(square.width(), square.height(), Rgba([255; 4]));
    imageops::overlay(&mut out, &square.to_rgba8(), 0, 0);
    let mut png = std::io::Cursor::new(Vec::new());
    out.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatars_are_small_squares_without_holes() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let load = |p: &Path| image::load_from_memory(&avatar(p).unwrap()).unwrap().to_rgba8();
        // Red in the middle square, blue left and right of it.
        RgbaImage::from_fn(400, 200, |x, _| Rgba(if (100..300).contains(&x) { [255, 0, 0, 255] } else { [0, 0, 255, 255] })).save(at("wide.png")).unwrap();
        let wide = load(&at("wide.png"));
        assert_eq!(wide.dimensions(), (96, 96));
        assert!(wide.pixels().all(|p| p.0 == [255, 0, 0, 255]));
        // See-through becomes white; small ones keep their size.
        RgbaImage::from_pixel(16, 16, Rgba([0, 0, 0, 0])).save(at("clear.png")).unwrap();
        let clear = load(&at("clear.png"));
        assert_eq!((clear.dimensions(), clear.get_pixel(3, 3).0), ((16, 16), [255; 4]));
        // An SVG is drawn large enough.
        std::fs::write(at("logo.svg"), r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24" fill="#00ff00"/></svg>"##).unwrap();
        assert_eq!(load(&at("logo.svg")).dimensions(), (96, 96));
        std::fs::write(at("notes.txt"), "no image").unwrap();
        assert!(avatar(&at("notes.txt")).is_none() && avatar(&at("missing.png")).is_none());
    }
}
