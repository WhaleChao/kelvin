// Port of KiCad 10.0.8 pcbnew/tools/pcb_point_editor.cpp (OnSelectionChange, updateItem and updateEditedPoint: the item that a held handle changes before the commit) for a zone, a polygon and a pad of a library footprint.

use serde_json::Value;

use crate::geom::V2;
use crate::kiid::Kiid;
use crate::pcb::item::Drawing;
use crate::pcb::layer::F_CU;
use crate::pcb::pad::Pad;
use crate::pcb::point_editor::{Edited, EditPoints, build_for_poly_outline, make_pad_points, update_outline_from_points, update_pad};
use crate::pcb::shape::{Shape, ShapeType};
use crate::pcb::zone::Zone;

use super::design::Design;
use super::pcb_corner::{edited_item, library_pad, pad_points_value, points_value};
use super::pcb_item::BoardItem;

#[derive(Debug, Clone)]
pub enum Dragged {
    Zone(Zone),
    Polygon(Shape),
    Pad(Pad),
}

impl Dragged {
    pub fn grab(design: &Design, id: Kiid) -> Option<Dragged> {
        if let Some((doc, pad)) = library_pad(design, id) {
            return (!design.footprint(doc).locked).then_some(Dragged::Pad(pad));
        }
        match edited_item(design, id).ok()? {
            BoardItem::Zone(mut zone) => {
                zone.un_fill();
                Some(Dragged::Zone(zone))
            }
            BoardItem::Drawing(Drawing::Shape(shape)) if shape.base.shape == ShapeType::Poly => Some(Dragged::Polygon(shape)),
            _ => None,
        }
    }

    fn points(&self) -> EditPoints {
        match self {
            Dragged::Zone(zone) => build_for_poly_outline(zone.outline.iter()),
            Dragged::Polygon(shape) => build_for_poly_outline(shape.base.poly.iter().flatten()),
            Dragged::Pad(pad) => make_pad_points(pad, F_CU, false),
        }
    }

    pub fn drag(&mut self, edited: Edited, to: V2) {
        let mut points = self.points();
        if !points.has(edited) {
            return;
        }
        points.set_position(edited, to);
        match self {
            Dragged::Zone(zone) => update_outline_from_points(zone.outline.iter_mut(), &points),
            Dragged::Polygon(shape) => update_outline_from_points(shape.base.poly.iter_mut().flatten(), &points),
            Dragged::Pad(pad) => update_pad(pad, F_CU, edited, &points),
        }
    }

    pub fn edit_points(&self) -> Value {
        let points = self.points();
        match self {
            Dragged::Zone(_) | Dragged::Polygon(_) => points_value(&points, true, &vec![Value::Null; points.points.len()]),
            Dragged::Pad(_) => pad_points_value(&points),
        }
    }
}
