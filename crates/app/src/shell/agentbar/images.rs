use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use image::{ImageFormat, ImageReader, Limits};
use rune::{ClipboardContent, El, Pixels, SurfaceFit, Tx, el, icon, row};
use rune_kit::{Spinner, glyphs};

use super::{Bar, State, editor_chat, run, view};
use crate::theme::step;

pub(super) const COUNT: usize = 4;
const MIB: usize = 1024 * 1024;
const INPUT: usize = 16 * MIB;
const TOTAL: usize = 10 * MIB;
pub(super) const PNG_LIMIT: usize = 5 * MIB;
const FORMATS: &[ImageFormat] = &[ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::Bmp, ImageFormat::WebP];

pub(super) struct Picture {
    pub(super) png: Vec<u8>,
    pub(super) preview: Pixels,
}

pub(super) fn payload(images: &[Picture]) -> Vec<&[u8]> {
    images.iter().map(|image| image.png.as_slice()).collect()
}

pub(super) fn unpack(bytes: &[u8]) -> Result<image::DynamicImage, &'static str> {
    if bytes.len() > INPUT { return Err("Choose an image under 16 MiB."); }
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| "Cannot read this image.")?;
    if !reader.format().is_some_and(|format| FORMATS.contains(&format)) {
        return Err("Choose a PNG, JPEG, GIF, WebP or BMP image.");
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * MIB as u64);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| "This image is damaged or too large to open.")?;
    Ok(if image.width().max(image.height()) > 2048 { image.thumbnail(2048, 2048) } else { image })
}

pub(super) fn thumbnail(image: &image::DynamicImage) -> Pixels {
    let small = image.thumbnail(192, 192).into_rgba8();
    let preview = Pixels::new();
    preview.set(small.width(), small.height(), small.into_raw());
    preview
}

fn decode(bytes: &[u8]) -> Result<Picture, &'static str> {
    let image = unpack(bytes)?;
    let preview = thumbnail(&image);
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, ImageFormat::Png).map_err(|_| "Cannot convert this image to PNG.")?;
    if png.position() > PNG_LIMIT as u64 { return Err("Choose a smaller image. Each PNG must fit in 5 MiB."); }
    Ok(Picture { png: png.into_inner(), preview })
}

pub(super) fn read_bytes(path: &Path, limit: usize) -> Result<Vec<u8>, &'static str> {
    let error = "Cannot read this image file.";
    let metadata = path.symlink_metadata().map_err(|_| error)?;
    if !metadata.is_file() { return Err(error); }
    if metadata.len() > limit as u64 { return Err("Choose an image under 16 MiB."); }
    let mut bytes = Vec::new();
    std::fs::File::open(path).map_err(|_| error)?.take(limit as u64 + 1).read_to_end(&mut bytes).map_err(|_| error)?;
    if bytes.len() > limit { return Err(error); }
    Ok(bytes)
}

fn accepts(path: &Path) -> bool {
    ImageFormat::from_path(path).is_ok_and(|format| FORMATS.contains(&format))
}

pub(super) enum Pending {
    Reading(Arc<()>, Option<f64>),
    File(PathBuf),
    Clipboard(rune::ClipboardImage),
    Loading(Receiver<Result<Picture, &'static str>>),
}

pub(super) fn poll(bar: &mut Bar, wake: &Option<run::Waker>, now: f64) -> bool {
    let mut changed = false;
    for item in &mut bar.pending_images {
        if let Pending::Reading(_, due) = item && due.is_some_and(|t| now >= t) {
            *due = None;
            changed = true;
        }
    }
    let Some(first) = bar.pending_images.front_mut() else { return false };
    if matches!(first, Pending::Reading(..)) { return changed; }
    if let Pending::Loading(rx) = first {
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return changed,
            Err(TryRecvError::Disconnected) => Err("Cannot prepare this image."),
        };
        bar.pending_images.pop_front();
        match result {
            Ok(picture) if bar.images.iter().map(|image| image.png.len()).sum::<usize>() + picture.png.len() <= TOTAL => bar.images.push(picture),
            Ok(_) => bar.problem = Some("The attached images must fit in 10 MiB together.".into()),
            Err(why) => bar.problem = Some(why.into()),
        }
    }
    if let Some(next) = bar.pending_images.front_mut().filter(|item| !matches!(item, Pending::Reading(..))) {
        let (send, recv) = mpsc::channel();
        let source = std::mem::replace(next, Pending::Loading(recv));
        let wake = wake.clone();
        kelvin_engine::threads::run_on_thread_or_here("kelvin-chat-image", move || {
            let result = match source {
                Pending::File(path) => read_bytes(&path, INPUT).and_then(|bytes| decode(&bytes)),
                Pending::Clipboard(image) => decode(image.png()),
                Pending::Reading(..) | Pending::Loading(_) => unreachable!(),
            };
            if send.send(result).is_ok() && let Some(wake) = wake { wake(); }
        });
    }
    true
}

fn paste_shortcut(s: &mut State, event: &rune::PhysicalInput, tx: &mut Tx) -> bool {
    let rune::PhysicalInput::Key { key: rune::PhysicalKeyCode::KeyV, mods, pressed: true, .. } = event else { return false };
    if !mods.cmd || mods.alt || mods.shift || (if cfg!(target_os = "macos") { mods.ctrl } else { mods.logo }) { return false; }
    super::follow_project(s);
    let bar = &mut s.agent_bar;
    if bar.images.len() + bar.pending_images.len() >= COUNT { return false; }
    let token = Arc::new(());
    let due = tx.clock() + 0.05;
    bar.pending_images.push_back(Pending::Reading(token.clone(), Some(due)));
    tx.wake_at(due);
    tx.read_clipboard(move |s: &mut State, content, tx| {
        let queue = &mut s.agent_bar.pending_images;
        let Some(index) = queue.iter().position(|item| matches!(item, Pending::Reading(id, _) if Arc::ptr_eq(id, &token))) else { return };
        queue.remove(index);
        if tx.focused() != Some("agent-input") || !editor_chat(s) { return; }
        if !insert(s, content, index) && !content.text().is_empty() {
            s.agent_bar.edit.paste(content.text());
        }
    });
    true
}

fn insert(s: &mut State, content: &ClipboardContent, index: usize) -> bool {
    let paths = content.files().iter().filter(|path| accepts(path)).take(COUNT + 1);
    let mut pending: Vec<_> = paths.cloned().map(Pending::File).collect();
    if pending.is_empty() {
        let Some(image) = content.image() else { return false };
        pending.push(Pending::Clipboard(image.clone()));
    }
    let bar = &mut s.agent_bar;
    if pending.len() + bar.images.len() + bar.pending_images.len() > COUNT {
        bar.problem = Some("Attach up to four images per message.".into());
    } else {
        bar.problem = None;
        for (offset, item) in pending.into_iter().enumerate() {
            bar.pending_images.insert(index + offset, item);
        }
        poll(bar, &s.waker, s.ui.now);
    }
    true
}

fn receive(s: &mut State, content: &ClipboardContent, tx: &mut Tx) -> bool {
    super::follow_project(s);
    if !insert(s, content, s.agent_bar.pending_images.len()) { return false; }
    tx.focus("agent-input", true);
    true
}

pub(super) fn field(s: &State, field: El) -> El {
    if editor_chat(s) { field.on_physical_input(paste_shortcut).on_input_paste(receive) } else { field }
}

pub(super) fn target(s: &State, area: El) -> El {
    if !editor_chat(s) { return area; }
    area.accepts_files(accepts).on_drop_files(|s: &mut State, paths: &[PathBuf], tx| {
        receive(s, &ClipboardContent::new("").with_files(paths.iter().cloned()), tx);
    })
}

pub(super) fn previews(s: &State) -> Option<El> {
    let bar = &s.agent_bar;
    let count = bar.images.len() + bar.pending_images.iter().take_while(|item| !matches!(item, Pending::Reading(_, Some(_)))).count();
    if !editor_chat(s) || count == 0 { return None; }
    let c = &s.theme.c;
    Some(row().gap(step::S1).flex_wrap().children((0..count).map(|index| {
        let tile = el().size(38.0, 38.0);
        let (label, tile) = if let Some(image) = bar.images.get(index) {
            (format!("Remove image {}", index + 1), tile.pixels_fit(&image.preview, SurfaceFit::Fit))
        } else {
            let spinner = Spinner::new().size(22.0).color(c.ink).build(&s.theme.kit).label("Preparing image");
            (format!("Preparing image {}… Click to cancel", index + 1), tile.center().radius(step::S1).fill(c.well).child(spinner))
        };
        view::soft(c, format!("agent-image-{index}"), &label).help(label).h(42.0).gap(step::HALF).px(step::S1)
            .child(tile)
            .child(icon(&glyphs::CLOSE, 12.0).color(c.ink_muted))
            .on_press_tx(move |s: &mut State, tx| {
                let bar = &mut s.agent_bar;
                if index < bar.images.len() {
                    bar.images.remove(index);
                } else {
                    bar.pending_images.remove(index - bar.images.len());
                }
                tx.focus("agent-input", true);
            })
    })))
}
