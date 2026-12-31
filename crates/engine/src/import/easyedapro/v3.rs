// Port of KiCad 83bc97c5452a84f29d4cd13f8a84cbf570fe5c95 common/io/easyedapro/easyedapro_v3_parser.cpp,
// pcbnew/pcb_io/easyedapro/pcb_io_easyedapro_v3_parser.cpp and eeschema/sch_io/easyedapro/sch_easyedapro_v3_parser.cpp.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use crate::io_error::IoError;
use super::import_utils::zip_entries;
use super::json::{key, string};

pub(super) fn is_library(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("elibz2"))
}

#[derive(Default)]
pub(super) struct Document {
    pub title: String,
    pub lines: Vec<Value>,
}

struct Row {
    ty: String,
    id: String,
    ticket: i64,
    inner: Value,
}

pub(super) fn library(path: &Path, kind: &str) -> Result<Vec<Document>, IoError> {
    let mut docs = BTreeMap::<String, Vec<Row>>::new();
    for entry in zip_entries(path)? {
        if !entry.name.to_ascii_lowercase().ends_with(".elibu") {
            continue;
        }
        let text = std::str::from_utf8(&entry.data).map_err(|e| IoError::new(e.to_string()))?;
        let mut current = None;
        let mut indices = BTreeMap::<String, usize>::new();
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let Some((outer, inner)) = line.strip_suffix('|').unwrap_or(line).split_once("||") else { continue };
            let parse = |s: &str| serde_json::from_str::<Value>(s).map_err(|e| IoError::new(format!("{}:{}: {e}", entry.name, i + 1)));
            let header = parse(outer)?;
            let row = if inner.is_empty() { Value::Null } else { parse(inner)? };
            let ty = string(key(&header, "type")?)?;
            if ty == "DOCHEAD" {
                indices.clear();
                current = if row["docType"] == kind {
                    Some(docs.entry(string(key(&row, "uuid")?)?).or_default())
                } else {
                    None
                };
                continue;
            }
            let Some(rows) = current.as_deref_mut() else { continue };
            let id = header["id"].as_str().unwrap_or_default().to_owned();
            let ticket = header["ticket"].as_i64().unwrap_or_default();
            let index = if id.is_empty() { rows.len() } else { *indices.entry(id.clone()).or_insert(rows.len()) };
            let next = Row { ty, id, ticket, inner: row };
            if index == rows.len() {
                rows.push(next);
            } else if ticket >= rows[index].ticket {
                rows[index] = next;
            }
        }
    }
    let mut result = Vec::new();
    for (uuid, rows) in docs {
        let mut doc = Document::default();
        let mut parts = Vec::new();
        let mut units = BTreeMap::<String, Vec<Value>>::new();
        for Row { ty, id, inner: row, .. } in rows {
            if row.is_null() {
                continue;
            }
            if ty == "META" {
                doc.title = string(key(&row, "title")?)?;
                if kind == "SYMBOL" && row["docType"].is_number() {
                    doc.lines.push(json!(["HEAD", {"symbolType":row["docType"]}]));
                }
            } else if kind == "FOOTPRINT" {
                if let Some(line) = footprint_row(&ty, &id, &row)? {
                    doc.lines.push(line);
                }
            } else if ty == "PART" {
                parts.push((id, row["title"].as_str().unwrap_or_default().to_owned()));
            } else if let Some(line) = symbol_row(&ty, &id, &row) {
                let part = row["partId"].as_str().unwrap_or_default();
                units.entry(part.to_owned()).or_default().push(line);
            }
        }
        if doc.title.is_empty() {
            doc.title = uuid;
        }
        doc.lines.extend(units.remove("").unwrap_or_default());
        for (part, title) in &parts {
            doc.lines.push(json!(["PART", part]));
            doc.lines.extend(units.remove(part).unwrap_or_default());
            doc.lines.extend(units.remove(title).unwrap_or_default());
        }
        if !units.is_empty() {
            return Err(IoError::new(format!("Unknown part in symbol {}", doc.title)));
        }
        result.push(doc);
    }
    if result.is_empty() {
        return Err(IoError::new(format!("No {kind} document in '{}'", path.display())));
    }
    result.sort_by(|a, b| a.title.cmp(&b.title));
    Ok(result)
}

fn footprint_row(ty: &str, id: &str, r: &Value) -> Result<Option<Value>, IoError> {
    let layer = &r["layerId"];
    Ok(Some(match ty {
        "POLY" => json!([ty, id, null, "", layer, r["width"], r["path"]]),
        "FILL" => json!([ty, id, null, "", layer, r["width"], r["fillStyle"], r["path"]]),
        "ATTR" if r["key"] == "Designator" => json!([ty, id, null, "", layer, r["x"], r["y"], r["key"], r["value"],
            r["keyVisible"], r["valueVisible"], r["fontFamily"], r["fontSize"], r["strokeWidth"], null, null, null, r["angle"], null]),
        "PAD" => {
            let pad = key(r, "defaultPad")?;
            let width = &pad["width"];
            let height = &pad["height"];
            let shape = match pad["padType"].as_str().unwrap_or("RECT") {
                "RECT" => json!(["RECT", width, height, pad["radius"].as_f64().unwrap_or_default().clamp(0.0, 100.0) / 2.0]),
                "ELLIPSE" if width == height => json!(["ELLIPSE", width, height]),
                "OVAL" | "ELLIPSE" => json!(["OVAL", width, height]),
                "POLY" | "POLYGON" => json!(["POLY", pad["path"]]),
                other => return Err(IoError::new(format!("Unsupported pad shape {other}"))),
            };
            let hole = &r["hole"];
            let drill = if hole.is_object() {
                let kind = if hole["holeType"] == "RECT" || hole["holeType"] == "SLOT" { "SLOT" } else { "ROUND" };
                json!([kind, hole["width"], hole["height"]])
            } else {
                Value::Null
            };
            json!([ty, id, null, "", layer, r["num"], r["centerX"], r["centerY"], r["padAngle"], drill, shape, null, null, null, r["relativeAngle"]])
        }
        _ => return Ok(None),
    }))
}

fn symbol_row(ty: &str, id: &str, r: &Value) -> Option<Value> {
    Some(match ty {
        "PIN" => json!([ty, id, null, null, r["x"], r["y"], r["length"], r["rotation"], null, null]),
        "ATTR" => json!([ty, id, r["parentId"].as_str().unwrap_or_default(), r["key"], r["value"], r["keyVisible"], r["valueVisible"], r["x"], r["y"], r["rotation"], ""]),
        "RECT" => json!([ty, id, r["dotX1"], r["dotY1"], r["dotX2"], r["dotY2"], null, null, null, ""]),
        "CIRCLE" => json!([ty, id, r["centerX"], r["centerY"], r["radius"], ""]),
        "ARC" => json!([ty, id, r["startX"], r["startY"], r["referX"], r["referY"], r["endX"], r["endY"], ""]),
        "BEZIER" => json!([ty, id, r["controls"], ""]),
        "POLY" => json!([ty, id, r["points"], null, ""]),
        "TEXT" => json!([ty, id, r["x"], r["y"], r["rotation"], r["value"], ""]),
        _ => return None,
    })
}
