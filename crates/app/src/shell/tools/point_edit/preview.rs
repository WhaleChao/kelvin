// Port of KiCad 10.0.8 pcbnew/tools/pcb_point_editor.cpp (OnSelectionChange: the held item follows the pointer in the view, and the commit is pushed when the button is released).

use kelvin_engine::core::Call;
use kelvin_engine::core::pcb_point_drag::Dragged;
use kelvin_engine::geom::V2;
use kelvin_engine::kiid::Kiid;
use kelvin_engine::pcb::layer::{B_CU, F_CU};
use kelvin_engine::pcb::point_editor::Edited;
use rune::{Color, El, Shape, canvas};
use serde_json::Value;

use super::super::draw::halo_stroke;
use super::super::{Active, draw_marks, editor, pad_tool, screen};
use super::Target;
use crate::shell::model::{LayerId, compact_length};
use crate::shell::{BOARD, FOOTPRINT, State, View};

pub(super) type Move = (Target, V2, Call);

pub(super) struct Preview {
    grabbed: Dragged,
    dragged: Dragged,
    points: Value,
    moves: Vec<Move>,
}

impl Preview {
    pub(super) fn points(&self) -> &Value {
        &self.points
    }
}

pub(super) fn grab(s: &State, id: Kiid) -> Option<Box<Preview>> {
    if s.board_lock().is_some() {
        return None;
    }
    let dragged = Dragged::grab(s.engine.as_ref()?.design(), id)?;
    let points = dragged.edit_points();
    Some(Box::new(Preview { grabbed: dragged.clone(), dragged, points, moves: Vec::new() }))
}

fn active(s: &State) -> Option<(Kiid, &Preview)> {
    match &s.tools.active {
        Some(Active::PointEdit(edit)) => Some((edit.id, edit.preview.as_deref()?)),
        _ => None,
    }
}

pub(super) fn of(s: &State, id: Kiid) -> Option<&Preview> {
    active(s).filter(|(held, _)| *held == id).map(|(_, preview)| preview)
}

pub(super) fn show(s: &mut State, moves: &[Move]) -> bool {
    let Some(Active::PointEdit(edit)) = &mut s.tools.active else { return false };
    let id = edit.id;
    let Some(preview) = edit.preview.as_deref_mut() else { return false };
    let starts = preview.moves.is_empty();
    if preview.moves.iter().map(|(_, to, _)| to).eq(moves.iter().map(|(_, to, _)| to)) {
        return true;
    }
    preview.dragged = preview.grabbed.clone();
    for &(target, to, _) in moves {
        let edited = match target {
            Target::Point(index) => Edited::Point(index),
            Target::Line(index) => Edited::Line(index),
        };
        preview.dragged.drag(edited, to);
    }
    preview.points = preview.dragged.edit_points();
    preview.moves = moves.to_vec();
    if starts && !matches!(preview.dragged, Dragged::Zone(_)) {
        hide(s, &[id]);
    }
    true
}

pub(super) fn end(s: &mut State) -> Vec<Move> {
    let Some(Active::PointEdit(edit)) = &mut s.tools.active else { return Vec::new() };
    let moves = edit.preview.take().map(|preview| preview.moves).unwrap_or_default();
    if !moves.is_empty() {
        hide(s, &[]);
    }
    moves
}

fn hide(s: &mut State, ids: &[Kiid]) {
    if s.ui.view == View::Footprint {
        if let Some(pcb) = s.footprint_editor.pcb.as_mut() {
            pcb.hide(&mut s.canvases[FOOTPRINT].scene, ids);
        }
    } else if let Some(pcb) = s.pcb.as_mut() {
        pcb.hide(&mut s.canvases[BOARD].scene, ids);
    }
}

pub(super) fn overlay(s: &State) -> Vec<El> {
    let Some((_, preview)) = active(s).filter(|(_, preview)| !preview.moves.is_empty()) else { return Vec::new() };
    let (outlines, layer, filled) = match &preview.dragged {
        Dragged::Zone(zone) => (zone.outline.iter().map(|chain| chain.points.to_vec()).collect(), None, false),
        Dragged::Polygon(shape) => (shape.base.poly.iter().flatten().map(|chain| chain.points.to_vec()).collect(), Some(shape.layer), shape.base.is_any_fill()),
        Dragged::Pad(pad) => (pad_tool::outlines(pad), Some(if pad.padstack.layer_set.contains(F_CU) { F_CU } else { B_CU }), true),
    };
    let c = &s.theme.c;
    let ink = layer.map_or(c.accent, |layer| s.layer_color(LayerId(layer.0 as u8)));
    let halo = Color { a: 0.7, ..c.ground };
    let mut shape = Shape::new();
    for outline in outlines {
        let shown: Vec<[f32; 2]> = outline.into_iter().map(|at: V2| screen(s, editor(s).mirror(s, at))).collect();
        if filled {
            shape = shape.fill(shown.clone(), ink.alpha(draw_marks::PREVIEW_FILL));
        }
        shape = halo_stroke(shape, shown, true, draw_marks::PREVIEW_OUTLINE, ink, halo);
    }
    let mut out = vec![canvas(shape).key("point-preview").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))];
    if let Dragged::Pad(pad) = &preview.dragged {
        let size = pad.size(F_CU);
        let [at_x, at_y] = screen(s, editor(s).mirror(s, pad.pos));
        let words = format!("{} × {}", compact_length(i64::from(size.x), s.doc.cursor.units), compact_length(i64::from(size.y), s.doc.cursor.units));
        out.push(draw_marks::value_pill(s, words, [at_x + 12.0, at_y + 12.0]));
    }
    out
}
