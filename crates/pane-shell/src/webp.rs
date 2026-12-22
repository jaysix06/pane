//! WebP pictures, decoded here: Windows only reads them with a codec from
//! the Store, so without it the shell has no thumbnail for one.

use std::fs::File;
use std::io::{BufRead, BufReader, Seek};
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use image::codecs::webp::WebPDecoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageDecoder, RgbaImage};

use crate::icons::Icon;

/// Pictures over this many pixels are left alone (400 MB decoded).
const MAX_PIXELS: u64 = 100_000_000;
/// FILE_ATTRIBUTE_OFFLINE, _RECALL_ON_OPEN and _RECALL_ON_DATA_ACCESS: a file
/// kept in the cloud, which reading would download.
const IN_THE_CLOUD: u32 = 0x1000 | 0x0004_0000 | 0x0040_0000;

/// The picture in `path` (an animation's first frame) fitted inside `size` by
/// `size` pixels, never enlarged. `None` when it isn't a WebP, whatever its
/// extension says.
pub(crate) fn thumbnail(path: &Path, size: u32) -> Option<Icon> {
    if std::fs::metadata(path).ok()?.file_attributes() & IN_THE_CLOUD != 0 {
        return None;
    }
    let mut file = BufReader::new(File::open(path).ok()?);
    let head = file.fill_buf().ok()?;
    if head.get(..4) != Some(b"RIFF") || head.get(8..12) != Some(b"WEBP") {
        return None;
    }
    decode(file, size)
}

fn decode(source: impl BufRead + Seek, size: u32) -> Option<Icon> {
    let mut decoder = WebPDecoder::new(source).ok()?;
    let (w, h) = decoder.dimensions();
    if w as u64 * h as u64 > MAX_PIXELS {
        return None;
    }
    let turned = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        picture.apply_orientation(turned);
    }
    let picture = fit(picture.into_rgba8(), size);
    Some(Icon { width: picture.width(), height: picture.height(), rgba: picture.into_raw() })
}

fn fit(mut picture: RgbaImage, size: u32) -> RgbaImage {
    let (w, h) = picture.dimensions();
    let longest = w.max(h);
    if longest <= size {
        return picture;
    }
    let side = |n: u32| ((n as u64 * size as u64 + longest as u64 / 2) / longest as u64).max(1) as u32;
    // Averaged premultiplied, so the unseen colour of clear pixels doesn't
    // tint the edges.
    for p in picture.pixels_mut() {
        let a = p[3] as u32;
        for c in &mut p.0[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    let mut small = if longest * 2 >= size * 3 {
        imageops::thumbnail(&picture, side(w), side(h))
    } else {
        imageops::resize(&picture, side(w), side(h), FilterType::Triangle)
    };
    for p in small.pixels_mut() {
        let a = p[3] as u32;
        if a > 0 {
            for c in &mut p.0[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    small
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::webp::WebPEncoder;
    use image::{ExtendedColorType, Rgba};

    fn webp(picture: &RgbaImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        WebPEncoder::new_lossless(&mut bytes)
            .encode(picture, picture.width(), picture.height(), ExtendedColorType::Rgba8)
            .unwrap();
        bytes
    }

    #[test]
    fn fits_a_picture_and_keeps_its_colours() {
        // The right half is clear, over a colour that mustn't show.
        let picture = RgbaImage::from_fn(400, 200, |x, _| {
            if x < 200 { Rgba([200, 40, 10, 255]) } else { Rgba([0, 255, 0, 0]) }
        });
        let bytes = webp(&picture);
        for size in [100, 300] {
            let icon = decode(std::io::Cursor::new(&bytes), size).expect("a picture");
            assert_eq!((icon.width, icon.height), (size, size / 2));
            assert_eq!(icon.rgba[..4], [200, 40, 10, 255]);
            assert_eq!(icon.rgba[icon.rgba.len() - 1], 0);
            let tinted = icon.rgba.chunks_exact(4).any(|p| p[3] > 0 && p[1] > 45);
            assert!(!tinted, "the clear half's green shows at the edge");
        }
        let icon = decode(std::io::Cursor::new(&bytes), 1920).expect("a picture");
        assert_eq!((icon.width, icon.height), (400, 200), "never enlarged");
    }

    #[test]
    fn goes_by_the_contents_not_the_name() {
        let dir = std::env::temp_dir();
        let id = std::process::id();
        let (real, fake) = (dir.join(format!("pane-webp-{id}.jpg")), dir.join(format!("pane-webp-{id}.webp")));
        std::fs::write(&real, webp(&RgbaImage::from_pixel(8, 4, Rgba([1, 2, 3, 255])))).unwrap();
        std::fs::write(&fake, "not a picture").unwrap();
        assert_eq!(thumbnail(&real, 64).map(|i| (i.width, i.height)), Some((8, 4)));
        assert!(thumbnail(&fake, 64).is_none());
        std::fs::remove_file(&real).unwrap();
        std::fs::remove_file(&fake).unwrap();
    }
}
