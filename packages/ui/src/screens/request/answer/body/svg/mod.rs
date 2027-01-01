mod parts;
mod work;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::thread;

use image::{ImageFormat, ImageReader};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::roxmltree::{Document, ParsingOptions};
use resvg::usvg::{FontResolver, ImageHrefResolver, ImageKind, Options, Tree, fontdb};

const LARGEST_FILE: usize = 16 * 1024 * 1024;
const MOST_XML_NODES: u32 = 400_000;
const MOST_PIXELS_IN_A_PICTURE: u64 = 64_000_000;
const LONGEST_SIDE: f32 = 4096.;
const MOST_PIXELS_DRAWN: f32 = 8_000_000.;
const SHARP: f32 = 2.;
const MOST_MISSING_LETTERS: usize = 64;
const STACK: usize = 256 * 1024 * 1024;

static FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = fontdb::Database::new();
    fonts.load_system_fonts();
    Arc::new(fonts)
});

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub(super) struct Drawn {
    pub png: Vec<u8>,
    pub width: f32,
    pub height: f32,
}

pub(super) fn drawn(svg: Vec<u8>) -> Option<Drawn> {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    thread::Builder::new()
        .name("draw-svg".to_owned())
        .stack_size(STACK)
        .spawn(move || draw(&svg))
        .ok()?
        .join()
        .ok()?
}

pub(super) fn is_small_enough_to_decode(picture: &[u8]) -> bool {
    pixels(picture).is_none_or(|pixels| pixels <= MOST_PIXELS_IN_A_PICTURE)
}

fn pixels(picture: &[u8]) -> Option<u64> {
    let reader = ImageReader::new(Cursor::new(picture));
    let (width, height) = reader.with_guessed_format().ok()?.into_dimensions().ok()?;
    Some(u64::from(width) * u64::from(height))
}

fn draw(svg: &[u8]) -> Option<Drawn> {
    let tree = parsed(svg)?;
    let size = tree.size();
    let longest = size.width().max(size.height());
    let fits = (LONGEST_SIDE / longest)
        .min((MOST_PIXELS_DRAWN / size.width() / size.height()).sqrt())
        .min(SHARP);
    let scale = [fits, fits / 2., fits / 4.]
        .into_iter()
        .find(|scale| work::is_affordable(&tree, *scale))?;
    let side = |length: f32| (length * scale).ceil().max(1.) as u32;
    let mut canvas = Pixmap::new(side(size.width()), side(size.height()))?;
    let transform = Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut canvas.as_mut());
    let shown = (LONGEST_SIDE / longest).min(1.);
    Some(Drawn {
        png: canvas.encode_png().ok()?,
        width: size.width() * shown,
        height: size.height() * shown,
    })
}

fn parsed(svg: &[u8]) -> Option<Tree> {
    if svg.len() > LARGEST_FILE {
        return None;
    }
    let reading = ParsingOptions {
        allow_dtd: true,
        nodes_limit: MOST_XML_NODES,
        ..ParsingOptions::default()
    };
    let text = std::str::from_utf8(svg).ok()?;
    if parts::grows_by_its_entities(text) {
        return None;
    }
    let document = Document::parse_with_options(text, reading).ok()?;
    if !parts::are_few(&document) {
        return None;
    }
    let has_text = document
        .descendants()
        .any(|node| node.tag_name().name() == "text");
    let mut options = Options {
        image_href_resolver: only_pictures_inside(),
        ..Options::default()
    };
    if has_text {
        options.fontdb = FONTS.clone();
        options.font_resolver = looks_for_few_missing_letters();
    }
    Tree::from_xmltree(&document, &options).ok()
}

fn only_pictures_inside() -> ImageHrefResolver<'static> {
    let left = AtomicU64::new(MOST_PIXELS_IN_A_PICTURE);
    ImageHrefResolver {
        resolve_string: Box::new(|_, _| None),
        resolve_data: Box::new(move |_, picture, _| {
            let kind: fn(Arc<Vec<u8>>) -> ImageKind = match image::guess_format(&picture).ok()? {
                ImageFormat::Png => ImageKind::PNG,
                ImageFormat::Jpeg => ImageKind::JPEG,
                ImageFormat::Gif => ImageKind::GIF,
                ImageFormat::WebP => ImageKind::WEBP,
                _ => return None,
            };
            let cost = pixels(&picture)?.max(picture.len() as u64);
            left.try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                left.checked_sub(cost)
            })
            .ok()?;
            Some(kind(picture))
        }),
    }
}

fn looks_for_few_missing_letters() -> FontResolver<'static> {
    let missing = Mutex::new(HashSet::new());
    let find = FontResolver::default_fallback_selector();
    FontResolver {
        select_font: FontResolver::default_font_selector(),
        select_fallback: Box::new(move |letter, tried, fonts| {
            let mut missing = missing.lock().unwrap_or_else(PoisonError::into_inner);
            if missing.contains(&letter) || missing.len() >= MOST_MISSING_LETTERS {
                return None;
            }
            let found = find(letter, tried, fonts);
            if found.is_none() {
                missing.insert(letter);
            }
            found
        }),
    }
}
