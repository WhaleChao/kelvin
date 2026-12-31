use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::mpsc::{self, Receiver};

use kelvin_engine::project::backup::sha256_hex;
use rune::{Cursor, El, Pixels, SurfaceFit, col, el, row, spacer, text};
use rune_kit::glyphs;

use super::super::chrome::{Weight, button, icon_button};
use super::super::{icons, image_view::Viewport};
use super::images::{self, Picture};
use super::store::Turn;
use super::{Bar, State, run};
use crate::theme::{radius, space, step, text as ty};

#[derive(Default)]
pub(in crate::shell) struct Gallery {
    thumbs: HashMap<String, Option<Pixels>>,
    pending: Option<Receiver<(String, Option<Pixels>)>>,
    opened: Option<Opened>,
}

struct Opened {
    pixels: Pixels,
    viewport: Viewport,
}

fn archived(store: &Path, id: &str) -> Option<Vec<u8>> {
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let path = store.join("images").join(format!("{id}.png"));
    let bytes = images::read_bytes(&path, images::PNG_LIMIT).ok()?;
    (sha256_hex(&bytes) == id).then_some(bytes)
}

fn save(store: &Path, id: &str, bytes: &[u8]) -> std::io::Result<()> {
    let folder = store.join("images");
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(std::fs::DirBuilder::new().recursive(true), 0o700).create(&folder)?;
    #[cfg(not(unix))]
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{id}.png"));
    kelvin_engine::atomic_file::replace_entry(&path, bytes)
}

impl Gallery {
    pub(in crate::shell) fn record(&mut self, store: &Path, pictures: &[Picture]) -> (Vec<String>, Option<String>) {
        let mut problem = None;
        let ids = pictures.iter().map(|picture| {
            let id = sha256_hex(&picture.png);
            if let Err(error) = save(store, &id, &picture.png) {
                problem = Some(format!("Could not save the image for chat history. {error}"));
            }
            self.thumbs.insert(id.clone(), Some(picture.preview.clone()));
            id
        }).collect();
        (ids, problem)
    }

    pub(in crate::shell) fn poll(&mut self) -> bool {
        let Some(pending) = &self.pending else { return false };
        let mut changed = false;
        loop {
            match pending.try_recv() {
                Ok((id, pixels)) => {
                    self.thumbs.entry(id).or_insert(pixels);
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    break;
                }
            }
        }
        changed
    }
}

pub(super) fn restore(bar: &mut Bar, wake: Option<run::Waker>) {
    bar.gallery = Gallery::default();
    let Some(home) = &bar.home else { return };
    let ids = bar.history.active.turns.iter().rev().flat_map(|turn| turn.attachments.iter().take(images::COUNT));
    load(&mut bar.gallery, &home.store, ids, wake);
}

pub(in crate::shell) fn load<'a>(gallery: &mut Gallery, store: &Path, ids: impl Iterator<Item = &'a String>, wake: Option<run::Waker>) {
    let store = store.to_path_buf();
    let mut seen = HashSet::new();
    let ids: Vec<_> = ids.filter(|id| !gallery.thumbs.contains_key(*id) && seen.insert(*id)).cloned().collect();
    if ids.is_empty() { return; }
    let (send, receive) = mpsc::channel();
    gallery.pending = Some(receive);
    kelvin_engine::threads::run_on_thread_or_here("kelvin-chat-images", move || {
        for id in ids {
            let preview = archived(&store, &id).and_then(|png| images::unpack(&png).ok()).map(|image| images::thumbnail(&image));
            if send.send((id, preview)).is_err() { break; }
            if let Some(wake) = &wake { wake(); }
        }
    });
}

pub(super) fn for_retry(store: &Path, turn: &Turn) -> Option<Vec<Picture>> {
    if turn.image_count > images::COUNT || turn.image_count != turn.attachments.len() { return None; }
    turn.attachments.iter().map(|id| {
        let png = archived(store, id)?;
        let preview = images::thumbnail(&images::unpack(&png).ok()?);
        Some(Picture { png, preview })
    }).collect()
}

fn open(s: &mut State, id: &str) {
    let image = s.agent_bar.home.as_ref().and_then(|home| archived(&home.store, id)).and_then(|bytes| images::unpack(&bytes).ok());
    let Some(image) = image else {
        let problem = if s.bots.shown { &mut s.bots.problem } else { &mut s.agent_bar.problem };
        *problem = Some("The saved image is missing or damaged.".into());
        return;
    };
    let rgba = image.into_rgba8();
    let pixels = Pixels::new();
    pixels.set(rgba.width(), rgba.height(), rgba.into_raw());
    s.agent_bar.gallery.opened = Some(Opened { pixels, viewport: Viewport::new() });
}

pub(super) fn strip(s: &State, index: usize, turn: &Turn) -> Option<El> {
    thumbnails(s, &s.agent_bar.gallery, index, &turn.attachments)
}

pub(in crate::shell) fn thumbnails(s: &State, gallery: &Gallery, index: usize, ids: &[String]) -> Option<El> {
    if ids.is_empty() { return None; }
    let c = &s.theme.c;
    let thumbs = &gallery.thumbs;
    let tiles = ids.iter().take(images::COUNT).enumerate().map(|(i, id)| {
        let key = format!("chat-image-{index}-{i}");
        let tile = row().key(key).size(100.0, 74.0).items_center().justify_center()
            .fill(c.panel).border(1.0, c.edge).radius(radius::BUTTON);
        match thumbs.get(id) {
            Some(Some(pixels)) => {
                let id = id.clone();
                tile.role("button").label(format!("Open image {}", i + 1)).help("Open image")
                    .hover(c.hover).cursor(Cursor::Pointer).focusable(true)
                    .child(el().size(94.0, 68.0).pixels_fit(pixels, SurfaceFit::Fit))
                    .on_press(move |s: &mut State| open(s, &id))
            }
            other => tile.child(text(if other.is_none() { "Loading…" } else { "Unavailable" }).font(ty::LABEL).color(c.ink_muted)),
        }
    });
    Some(row().min_w(0.0).gap(step::S1H).flex_wrap().children(tiles))
}

fn close(s: &mut State) {
    s.agent_bar.gallery.opened = None;
}

pub(in crate::shell) fn visible(s: &State) -> bool {
    s.agent_bar.gallery.opened.is_some()
}

fn viewport(s: &mut State) -> Option<&mut Viewport> {
    s.agent_bar.gallery.opened.as_mut().map(|image| &mut image.viewport)
}

pub(in crate::shell) fn viewer(s: &State, [w, h]: [f32; 2]) -> Option<El> {
    let opened = s.agent_bar.gallery.opened.as_ref()?;
    let c = &s.theme.c;
    let (width, height) = opened.pixels.size();
    let max_w = (w * 0.9).max(1.0);
    let max_h = (h * 0.9 - 48.0).max(1.0);
    let fit = (max_w / width as f32).min(max_h / height as f32);
    let w = (width as f32 * fit).max(400.0).min(max_w);
    let h = (height as f32 * fit).max(120.0).min(max_h);
    let tool = |id: &str, glyph, label: &'static str, factor| icon_button(c, format!("chat-image-{id}"), glyph, space::ICON_BUTTON, false)
        .label(label).help(label).on_press(move |s: &mut State| {
            if let Some(view) = viewport(s) { view.zoom(factor); }
        });
    let bar = row().h(48.0).px(step::S3).gap(step::S1).items_center()
        .child(text(format!("{width} × {height}")).font(ty::BODY_STRONG).color(c.ink).truncate())
        .child(spacer())
        .child(tool("out", &icons::MIXED, "Zoom out", 0.75))
        .child(button(&s.theme.kit, "chat-image-scale", if opened.viewport.is_fit() { "Actual size" } else { "Fit to window" }, Weight::Secondary)
            .on_press(move |s: &mut State| {
                if let Some(view) = viewport(s) {
                    if view.is_fit() { view.actual_size(1.0 / fit); } else { view.zoom(0.0); }
                }
            }))
        .child(tool("in", &icons::PLUS, "Zoom in", 4.0 / 3.0))
        .child(icon_button(c, "chat-image-close".into(), &glyphs::CLOSE, space::ICON_BUTTON, false)
            .label("Close image").help("Close image").on_press(close));
    let area = el().size(w, h).fill(c.ground).role("img").label("Attached image");
    let panel = col().key("chat-image-viewer").w(w).fill(c.raised).radius(radius::SHEET)
        .border(0.5, c.edge).shadow(24.0, 64.0, c.shadow).clip_rounded(radius::SHEET)
        .modal(true, close).role("dialog").label("Image preview")
        .on_key(|s: &mut State, ev: &rune::KeyEvent, _| {
            matches!(&ev.key, rune::Key::Text(t) if viewport(s).is_some_and(|view| view.shortcut(t)))
        })
        .child(bar).child(opened.viewport.canvas(area, &opened.pixels, [w, h], viewport));
    Some(el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(c.scrim).center().child(panel))
}
