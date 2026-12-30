// Port of KiCad 10.0.8 eeschema/dialogs/dialog_symbol_fields_table_base.cpp, the Edit tab: the fields and the toolbar and the grid of the dialog in Kelvin's look.

use crate::shell::chrome::{Cut, Weight, button, icon_button};
use crate::shell::frame::Frame;
use crate::shell::search_pane::chip;
use std::borrow::Cow;
use std::rc::Rc;

use rune::{Color, Cursor, Drag, El, GrowthSpec, Key, KeyEvent, Phase, TextEdit, Tx, col, el, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Menu, MenuItem, TextInput, glyphs};

use super::export::Tab;
use super::range::cell_under;
use super::export_view;
use super::variants;
use super::columns::{LEAST_W, moved_to};
use super::supply::{Known, NAMES, Supplies, price_text, total_text};
use super::{CellTool, Column, FieldsTable, Place, Row, Step, cell_key, row_key, table};
use crate::cells::{self, ROW_H};
use crate::shell::model::typed_text;
use crate::shell::keymap::Action;
use crate::shell::{State, View, icons};
use crate::theme::{Colors, radius, space, text as ty};

const FOOT_H: f32 = ROW_H;
const FIND_W: f32 = 240.0;
const TOOL_H: f32 = space::ICON_BUTTON;
pub(super) const FIND: &str = "fields-find";
const BOARDS_W: f32 = 56.0;
const SUPPLY_W: f32 = 92.0;
const FIND_LEAST_W: f32 = 150.0;
const FIND_CRAMPED_W: f32 = 100.0;
const CHAR_W: f32 = 6.8;
const BUTTON_CHAR_W: f32 = 7.4;
const BUTTON_PAD: f32 = 26.0;
const EYE_W: f32 = 20.0;

type Fit = Option<Rc<[(usize, f32)]>>;
const NARROWEST: f32 = 700.0;
const HANDLE_W: f32 = 6.0;
const DRAGGED: f32 = 8.0;
const GRID_HEAD_H: f32 = ROW_H;
pub(super) const EXPANDER_W: f32 = 20.0;
const EDIT: &str = "fields-cell-edit";

fn grid_row(s: &State, i: usize) -> El {
    let c = &s.theme.c;
    let Some(t) = s.fields_table.as_ref() else { return el() };
    let Some(r) = t.rows.get(i) else { return el() };
    let shown = t.shown();
    let count = shown.len();
    let widths: Rc<[(usize, f32)]> = head_widths(t).into();
    let fit = fit_of(s, t, room_of(s));
    let cells = shown.into_iter().enumerate().map(|(place, (column_at, column))| {
        let face = with_pointer(cell(t, i, column_at, column, count, &fit, c), t, (i, column_at), &widths);
        if place > 0 || !t.grouped {
            return face;
        }
        sized(row().items_center().child(expander(r.place, i, c)).child(face.w_full().min_w(0.0).grow(1.0)), column, column_at, count, t, &fit)
    });
    let supplies = &s.workspace.supplies;
    let active = t.active.0 == i;
    let line = row().h(ROW_H).grow(1.0).min_w(0.0).items_center().px(space::STRIP_PAD).radius(radius::ROW).fill(if active { c.accent_wash } else { crate::shell::chrome::stripe(s, i, Color::TRANSPARENT) }).hover(c.hover).press(c.hover).children(cells).children(supply_cells(t, r, supplies, c));
    row().h(ROW_H).px(space::STRIP_PAD).child(line)
}

fn expander(place: Place, at: usize, c: &Colors) -> El {
    let base = el().size(if place == Place::Child { 2.0 * EXPANDER_W } else { EXPANDER_W }, ROW_H).shrink();
    if matches!(place, Place::Single | Place::Child) {
        return base;
    }
    let base = base.radius(radius::TIP);
    let open = place == Place::Expanded;
    let words = if open { "Collapse the group" } else { "Expand the group" };
    base.key(format!("fields-expand-{at}"))
        .center()
        .hover(c.hover)
        .press(c.pressed)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(words)
        .expanded(open)
        .child(icon(if open { &icons::CHEVRON_DOWN } else { &icons::FORWARD }, 12.0).color(c.ink_muted))
        .on_press_tx(move |s: &mut State, tx| {
            tx.instant();
            s.fields_table_commit(Step::Stay, tx);
            s.fields_table_expand(at, !open);
        })
}

fn supply_columns(t: &FieldsTable, supplies: &Supplies) -> Vec<usize> {
    if t.parts.is_empty() || !supplies.knows_any(&t.parts) { Vec::new() } else { (0..NAMES.len()).filter(|&at| supplies.shown[at]).collect() }
}

fn supply_cells(t: &FieldsTable, r: &Row, supplies: &Supplies, c: &Colors) -> Vec<El> {
    let columns = supply_columns(t, supplies);
    if columns.is_empty() {
        return Vec::new();
    }
    let known = t.known(r, supplies);
    let muted = |words: &str| (words.to_owned(), c.ink_muted);
    let money = |value: Option<f64>, words: fn(f64) -> String| value.map_or_else(|| muted("No price"), |value| (words(value), c.ink));
    let cells: [(String, Color); 3] = match &known {
        Known::Nothing => [muted("\u{2014}"), muted(""), muted("")],
        Known::NotFetched => [muted("\u{2014}"), muted(""), muted("")],
        Known::NotSold => [muted("Not listed"), muted(""), muted("")],
        Known::Sold { stock, short, unit, total } => [(stock.to_string(), if *short { c.error } else { c.ink }), money(*unit, price_text), money(*total, total_text)],
        Known::Mixed { total } => [muted("Mixed"), muted(""), total.map_or_else(|| muted(""), |total| (total_text(total), c.ink))],
    };
    let help = match known {
        Known::Sold { short: true, .. } => Some("The stock does not cover this line."),
        Known::NotFetched => Some("Not read yet. Press Update prices."),
        _ => None,
    };
    let face = |at: usize| {
        let (words, color) = &cells[at];
        let words = text(words.clone()).font(ty::FIGURE).color(*color);
        let words = match help.filter(|_| at == 0) {
            Some(help) => words.help(help),
            None => words,
        };
        row().w(SUPPLY_W).shrink().px(space::ROW_PAD).justify_end().child(words)
    };
    columns.into_iter().map(face).collect()
}

fn width(column: &Column, t: &FieldsTable) -> Option<f32> {
    if let Some(chosen) = t.widths.get(&column.name).filter(|chosen| **chosen > 0) {
        return Some((*chosen as f32).max(LEAST_W));
    }
    match column.name.as_str() {
        "Reference" => Some(t.reference_w),
        "${QUANTITY}" | "${ITEM_NUMBER}" => Some(56.0),
        _ if column.attribute() => Some(96.0),
        _ => None,
    }
}

const CROWDED: usize = 8;
const FLOOR: f32 = 96.0;
const CROWDED_FLOOR: f32 = 72.0;

fn floor(shown: usize) -> f32 {
    if shown > CROWDED { CROWDED_FLOOR } else { FLOOR }
}

fn min_total(t: &FieldsTable, supplies: &Supplies, fit: &Fit) -> f32 {
    let shown = t.shown();
    if let Some(fit) = fit {
        return fit.iter().map(|(_, width)| width).sum::<f32>() + 2.0 * space::ROW_PAD + supply_columns(t, supplies).len() as f32 * SUPPLY_W;
    }
    let floor = floor(shown.len());
    shown.iter().map(|(_, column)| width(column, t).unwrap_or(floor)).sum::<f32>() + 16.0 + supply_columns(t, supplies).len() as f32 * SUPPLY_W
}

fn room_of(s: &State) -> f32 {
    Frame::of(s, s.ui.window_size).free()[2]
}

fn fit_of(s: &State, t: &FieldsTable, room: f32) -> Fit {
    let supplies = &s.workspace.supplies;
    supplies.fit.then(|| t.fitted(room - 2.0 * space::ROW_PAD - supply_columns(t, supplies).len() as f32 * SUPPLY_W).into())
}

fn sized(e: El, column: &Column, at: usize, shown: usize, t: &FieldsTable, fit: &Fit) -> El {
    if let Some((_, width)) = fit.as_ref().and_then(|fit| fit.iter().find(|(column, _)| *column == at)) {
        return e.w(*width).shrink();
    }
    let floor = floor(shown);
    match width(column, t) {
        Some(w) => e.w(w).shrink(),
        None if column.name == "Footprint" => e.grow(2.0).min_w(floor),
        None => e.grow(1.0).min_w(floor),
    }
}

fn cell_keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    table(s).cell_dragged = false;
    let top = ev.mods.cmd || ev.mods.ctrl;
    let row = table(s).active.0;
    match &ev.key {
        Key::Right if ev.mods.alt => s.fields_table_expand(row, true),
        Key::Left if ev.mods.alt => s.fields_table_expand(row, false),
        Key::Up if ev.mods.shift => s.fields_table_extend_step(-1, 0, tx),
        Key::Down if ev.mods.shift => s.fields_table_extend_step(1, 0, tx),
        Key::Left if ev.mods.shift => s.fields_table_extend_step(0, -1, tx),
        Key::Right if ev.mods.shift => s.fields_table_extend_step(0, 1, tx),
        Key::Enter if top => s.fields_table_cell_tool(),
        Key::Command('a') => s.fields_table_select_all(),
        Key::Command('c') => s.fields_table_copy(false, tx),
        Key::Command('x') => s.fields_table_copy(true, tx),
        Key::Command('v') => tx.read_clipboard(|s: &mut State, content, _| {
            if s.fields_table.is_some() {
                s.fields_table_paste(content.text());
            }
        }),
        Key::Command('s') => s.fields_table_save(),
        Key::Up => s.fields_table_step(-1, 0, tx),
        Key::Down => s.fields_table_step(1, 0, tx),
        Key::Left => s.fields_table_step(0, -1, tx),
        Key::Right => s.fields_table_step(0, 1, tx),
        Key::Home => s.fields_table_jump(false, !top, tx),
        Key::End => s.fields_table_jump(true, !top, tx),
        Key::PageUp => s.fields_table_page(false, tx),
        Key::PageDown => s.fields_table_page(true, tx),
        Key::Enter | Key::Function(2) => s.fields_table_enter(tx),
        Key::Delete | Key::Backspace => s.fields_table_clear(),
        Key::Command('z') => s.fields_table_history(ev.mods.shift),
        Key::Command('y') => s.fields_table_history(true),
        _ => match typed_text(ev) {
            Some(" ") => s.fields_table_enter(tx),
            Some(typed) => {
                let (row, column) = table(s).active;
                s.fields_table_begin(row, column, Some(typed), tx);
            }
            None => return false,
        },
    }
    true
}

fn cell_tool(tool: CellTool, c: &Colors) -> El {
    let (glyph, words) = match tool {
        CellTool::Footprint => (&icons::MORE, "Choose footprint\u{2026}"),
        CellTool::Document => (&icons::FORWARD, "Open the document"),
    };
    crate::shell::chrome::icon_button(c, "fields-cell-tool".into(), glyph, ROW_H - 6.0, false).role("button").label(words).help(words).on_press(|s: &mut State| s.fields_table_cell_tool())
}

fn out_mark(r: &Row, c: &Colors) -> Option<El> {
    let words = if r.out_of_bom() { "Not in BOM".to_owned() } else { format!("{} not in BOM", r.excluded) };
    (r.excluded > 0).then(|| text(words).font(ty::MICRO).color(c.ink_muted).shrink().help("Excluded from the BOM: left out of the export, the count and the cost."))
}

pub(super) fn variant_mark(c: &Colors) -> El {
    el().size(space::STRIP_PAD, space::STRIP_PAD).shrink().radius(radius::FULL).fill(c.accent)
}

fn cell(t: &FieldsTable, row_at: usize, column_at: usize, column: &Column, columns: usize, fit: &Fit, c: &Colors) -> El {
    let Some(r) = t.rows.get(row_at) else { return el() };
    let raw = r.cells.get(column_at).map_or("", String::as_str);
    let shown = r.resolved.get(column_at).map_or(raw, String::as_str);
    let editing = t.cell == Some((row_at, column_at));
    if editing {
        let invalid = t.invalid == Some((row_at, column_at));
        let input = cells::editor(&t.edit, EDIT, &column.label, invalid, c)
            .on_edit(|s: &mut State| &mut table(s).edit)
            .on_input_key(|s: &mut State, ev, tx| {
                match ev.key {
                    Key::Enter => s.fields_table_commit(Step::Down, tx),
                    Key::Tab => s.fields_table_commit(if ev.mods.shift { Step::Left } else { Step::Right }, tx),
                    Key::Escape => s.fields_table_cancel(tx),
                    _ => return false,
                }
                true
            });
        let input = match t.status.as_ref().filter(|status| invalid && status.error) {
            Some(status) => input.description(&status.text),
            None => input,
        };
        return sized(input, column, column_at, columns, t, fit);
    }
    let active = t.active == (row_at, column_at);
    let mixed = shown == "-- mixed values --";
    let inherited = r.inherited.get(column_at) == Some(&true);
    let overridden = r.overridden.get(column_at) == Some(&true);
    let out = r.out_of_bom();
    let ink = if mixed || column.derived() || inherited || out { c.ink_muted } else { c.ink };
    let label = if column.attribute() {
        match shown {
            "1" => "Yes",
            "0" => "No",
            other => other,
        }
    } else {
        shown
    };
    let face = if column.name == "Reference" || column.name.starts_with("${") && !column.attribute() { ty::FIGURE } else { ty::LABEL };
    let body = text(label).font(face).color(ink).truncate().help_when_truncated(label).grow(1.0).min_w(0.0);
    let body = if raw != shown {
        body.help(raw)
    } else if overridden {
        let default = r.defaults.get(column_at).map_or("", String::as_str);
        let default = match (column.attribute(), default) {
            (_, "") => "empty",
            (true, "1") => "Yes",
            (true, "0") => "No",
            (_, value) => value,
        };
        body.help(format!("The variant {} has its own value here. Default: {default}", t.variants.current))
    } else {
        body
    };
    let flips = column.attribute();
    let body = if mixed { body.help("The symbols of this row differ here. Type a value to set all of them.") } else { body };
    let tool = active.then(|| t.tool_at(row_at, column_at)).flatten().map(|tool| cell_tool(tool, c));
    let frame = cells::frame(cell_key(row_at, column_at), active, c).gap(space::STRIP_PAD).children(overridden.then(|| variant_mark(c))).child(body).children((column.name == "Reference").then(|| out_mark(r, c)).flatten()).children(tool);
    let frame = if t.in_range(row_at, column_at) {
        frame.fill(c.active)
    } else {
        frame
    };
    sized(frame, column, column_at, columns, t, fit)
        .cursor(if column.derived() { Cursor::Default } else { Cursor::Text })
        .focus_ring(1.5, -1.5, c.accent)
        .label(if mixed { format!("{}: mixed values", column.label) } else { format!("{}: {label}", column.label) })
        .on_press_tx(move |s: &mut State, tx| {
            if std::mem::take(&mut table(s).cell_dragged) {
                return;
            }
            s.fields_table_commit(Step::Stay, tx);
            if tx.mods().shift {
                s.fields_table_extend(row_at, column_at, tx);
                return;
            }
            if flips || table(s).active == (row_at, column_at) {
                s.fields_table_begin(row_at, column_at, None, tx);
            } else {
                s.fields_table_activate(row_at, column_at, tx);
            }
        })
        .on_key(cell_keys)
}

fn head_widths(t: &FieldsTable) -> Vec<(usize, f32)> {
    t.shown().iter().map(|(at, _)| (*at, rune::memo::layout_size(&format!("fields-head-{at}")).map_or(FLOOR, |[w, _]| w))).collect()
}

fn with_pointer(face: El, t: &FieldsTable, from: (usize, usize), widths: &Rc<[(usize, f32)]>) -> El {
    if t.cell == Some(from) {
        return face;
    }
    let (widths, rows) = (widths.clone(), t.rows.len());
    face.on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
        if s.fields_table.is_none() {
            return;
        }
        match d.phase {
            Phase::Down => table(s).cell_dragged = false,
            Phase::Move => {
                tx.instant();
                s.fields_table_drag(from, cell_under(&widths, from, [d.x, d.y], ROW_H, rows), tx);
            }
            Phase::Up => {}
        }
    })
    .on_secondary_press(move |s: &mut State, at, tx| s.fields_table_cell_menu(from.0, from.1, [at.x, at.y], tx))
}

fn grid_key(s: &State, i: usize) -> Cow<'_, str> {
    let Some(t) = s.fields_table.as_ref() else { return Cow::Borrowed("missing") };
    Cow::Owned(row_key(t, i))
}

fn resizer(at: usize, all: &[(usize, f32)], label: &str, c: &Colors) -> El {
    let current = all.iter().find(|(shown, _)| *shown == at).map_or(FLOOR, |(_, w)| *w);
    let (all, held): (Rc<[(usize, f32)]>, Rc<[(usize, f32)]>) = (all.into(), all.into());
    el().key(format!("fields-size-{at}"))
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .w(HANDLE_W)
        .hover(c.active)
        .press(c.pressed)
        .cursor(Cursor::ResizeColumn)
        .focusable(true)
        .role("separator")
        .label(format!("Width of {label}"))
        .on_key(move |s: &mut State, ev: &KeyEvent, _| {
            let change = match ev.key {
                Key::Left => -16.0,
                Key::Right => 16.0,
                _ => return false,
            };
            s.fields_table_hold_widths(&held);
            s.fields_table_resize(at, Some(current + change));
            s.fields_table_keep_widths();
            true
        })
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            tx.instant();
            if d.phase == Phase::Down {
                d.data = current;
                return;
            }
            if d.dx != 0.0 || d.clicks == 2 {
                s.fields_table_hold_widths(&all);
            }
            if d.clicks == 2 {
                s.fields_table_resize(at, None);
            } else if d.cancelled() {
                s.fields_table_resize(at, Some(d.data));
            } else if d.dx != 0.0 {
                s.fields_table_resize(at, Some(d.data + d.dx));
            }
            if d.phase == Phase::Up {
                s.fields_table_keep_widths();
            }
        })
}

fn expand_all(t: &FieldsTable, c: &Colors) -> El {
    let open = t.all_expanded();
    let words = if open { "Collapse all groups" } else { "Expand all groups" };
    el().key("fields-expand-all")
        .size(EXPANDER_W, ROW_H)
        .ml(-space::ROW_PAD)
        .mr(crate::theme::step::S1H)
        .shrink()
        .center()
        .radius(radius::TIP)
        .hover(c.hover)
        .press(c.pressed)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .role("button")
        .label(words)
        .help(words)
        .child(icon(if open { &icons::CHEVRON_DOWN } else { &icons::FORWARD }, 12.0).color(c.ink_muted))
        .on_press(|s: &mut State| s.fields_table_expand_all())
}

fn header(t: &FieldsTable, supplies: &Supplies, fit: &Fit, c: &Colors) -> El {
    let sorted = t.sorted_by();
    let first = t.shown().first().map_or(0, |(at, _)| *at);
    let columns = t.shown().len();
    let widths = head_widths(t);
    let heads = t.shown().into_iter().map(|(at, column)| {
        let widths = widths.clone();
        let place = sorted.filter(|(current, _)| *current == at);
        let arrow = place.map(|(_, ascending)| crate::shell::chrome::sort_mark(c, ascending));
        let label = Cut::Tail.text(&column.label).help_when_truncated(&column.label).font(ty::LABEL_STRONG).color(if place.is_some() { c.ink } else { c.ink_muted });
        let head = row().key(format!("fields-head-{at}")).h(GRID_HEAD_H).px(space::ROW_PAD).gap(crate::theme::step::HALF).items_center().radius(radius::ROW).children((at == first && t.grouped).then(|| expand_all(t, c))).child(label).children(arrow).child(resizer(at, &widths, &column.label, c));
        let head = sized(head, column, at, columns, t, fit).on_drag(move |s: &mut State, d: &mut Drag, _| {
            let dragged = d.dx.abs() > DRAGGED;
            table(s).head_dragged = dragged;
            if d.phase == Phase::Up && !d.cancelled() && dragged {
                s.fields_table_move_column(at, moved_to(&widths, at, d.dx));
            }
        });
        if column.name == "${ITEM_NUMBER}" {
            return head;
        }
        head.hover(c.hover).press(c.pressed).cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Sort by {}", column.label)).on_key(|s: &mut State, _: &KeyEvent, _| {
            table(s).head_dragged = false;
            false
        }).on_press(move |s: &mut State| {
            if !std::mem::take(&mut table(s).head_dragged) {
                s.fields_table_sort(at);
            }
        })
    });
    row().h(GRID_HEAD_H).px(space::ROW_PAD).items_center().border_sides([0.0, 0.0, 0.5, 0.0], c.rule).children(heads).children(supply_columns(t, supplies).into_iter().map(|at| row().w(SUPPLY_W).shrink().px(space::ROW_PAD).justify_end().child(text(NAMES[at]).font(ty::LABEL_STRONG).color(c.ink_muted))))
}

fn grid(t: &FieldsTable, supplies: &Supplies, fit: &Fit, c: &Colors, room: f32) -> El {
    if t.rows.is_empty() {
        let searching = !t.find.text.trim().is_empty() && !t.groups.is_empty();
        let (title, hint) = if searching {
            (format!("Nothing matches \u{201c}{}\u{201d}", t.find.text.trim()), "The search looks in the references and in every field of the symbols.")
        } else if !t.filter.text.trim().is_empty() {
            (format!("No reference matches {}", t.filter.text.trim()), "Table Options in the sidebar has the filter of the view.")
        } else {
            ("No symbols".to_owned(), "The schematic has no symbol in this scope.")
        };
        let clear = searching.then(|| {
            Button::new("Clear the search").variant(ButtonVariant::Neutral).control_size(ControlSize::Regular).on_press(|s: &mut State| s.fields_table_stop_finding()).build(&t.kit).key("fields-clear-filter")
        });
        return col().grow(1.0).center().gap(8.0).child(text(title).font(ty::BODY_STRONG).color(c.ink)).child(text(hint).font(ty::LABEL).color(c.ink_muted)).children(clear);
    }
    if t.shown().is_empty() {
        return col().grow(1.0).center().gap(4.0).child(text("No column is shown").font(ty::BODY_STRONG).color(c.ink)).child(text("Show a field with its eye in the sidebar.").font(ty::LABEL).color(c.ink_muted));
    }
    let rows = col().key("fields-rows").growth(GrowthSpec::default()).virtual_rows(t.rows.len(), ROW_H, grid_key, grid_row);
    let content = col().grow(1.0).min_h(0.0).child(header(t, supplies, fit, c)).child(crate::shell::chrome::scrolled(col().grow(1.0).min_h(0.0)).child(rows));
    let total = min_total(t, supplies, fit);
    col().key("fields-scroll").scroll_x().scroll_edge_fade(24.0).w_full().grow(1.0).min_h(0.0).child(content.w(if total > room + 1.0 { total } else { room }))
}

fn finder(t: &FieldsTable, c: &Colors, width: f32) -> El {
    let searching = !t.find.text.is_empty();
    let input = TextInput::new(&t.find)
        .plain()
        .width(None)
        .label("Search the table")
        .placeholder("Search any field")
        .text_style(ty::LABEL)
        .height(TOOL_H)
        .on_edit(|s: &mut State| &mut table(s).find)
        .on_change(|s: &mut State, _| s.fields_table_find())
        .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let t = table(s);
            match ev.key {
                Key::Escape if !t.find.text.is_empty() => s.fields_table_stop_finding(),
                Key::Down | Key::Enter if !t.rows.is_empty() => {
                    let (row, column) = t.active;
                    tx.scroll_into_view(row_key(t, row));
                    tx.focus_when_shown(cell_key(row, column), true);
                }
                _ => return false,
            }
            true
        })
        .build(&t.kit)
        .key(FIND)
        .grow(1.0)
        .min_w(0.0)
        .autofocus();
    let clear = searching.then(|| crate::shell::chrome::icon_button(c, "fields-find-clear".into(), &glyphs::CLOSE, space::ICON_BUTTON, false).role("button").label("Clear the search").help("Clear the search").on_press(|s: &mut State| s.fields_table_stop_finding()));
    row()
        .w(width)
        .h(TOOL_H)
        .shrink()
        .pl(space::ROW_PAD)
        .items_center()
        .radius(radius::BUTTON)
        .fill(c.hover)
        .focus_within_ring(crate::theme::stroke::RING, 0.0, c.focus_ring)
        .child(icon(&glyphs::SEARCH, 14.0).color(c.ink_muted))
        .child(input)
        .children(clear)
}

fn boards(s: &State, t: &FieldsTable, c: &Colors) -> El {
    let input = TextInput::new(&s.workspace.supplies.boards)
        .plain()
        .width(Some(BOARDS_W))
        .label("Boards")
        .text_style(ty::LABEL)
        .height(TOOL_H)
        .on_edit(|s: &mut State| &mut s.workspace.supplies.boards)
        .build(&t.kit)
        .key("fields-boards")
        .help("The number of boards that the stock and the totals are for.");
    row().h(TOOL_H).pl(space::ROW_PAD).items_center().radius(radius::BUTTON).fill(c.hover).focus_within_ring(crate::theme::stroke::RING, 0.0, c.focus_ring).child(text("Boards").font(ty::LABEL).color(c.ink_muted)).child(input)
}

fn price_words(s: &State) -> (String, &'static str) {
    match s.workspace.supplies.progress() {
        Some((done, total)) => (format!("Stop ({done} of {total})"), "Stop reading prices."),
        None => ("Update prices".to_owned(), "Read stock and prices from JLCPCB. Only the part numbers are sent."),
    }
}

fn shows(key: &'static str, words: &'static str, on: bool, help: &'static str, c: &Colors, press: fn(&mut State)) -> El {
    row().key(key)
        .h(TOOL_H)
        .px(space::ROW_PAD)
        .gap(crate::theme::step::S1H)
        .items_center()
        .radius(radius::BUTTON)
        .fill(if on { c.accent_wash } else { c.hover })
        .hover(c.hover)
        .press(c.pressed)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .role("switch")
        .checked(on)
        .label(format!("Show {words}"))
        .help(help)
        .child(icon(if on { &glyphs::EYE } else { &glyphs::EYE_OFF }, 14.0).color(c.ink_muted))
        .child(text(words).font(ty::LABEL).color(if on { c.ink } else { c.ink_muted }))
        .on_press(press)
}

fn chip_with(words: String, c: &Colors) -> El {
    row().key("fields-only")
        .h(TOOL_H)
        .px(space::ROW_PAD)
        .gap(space::STRIP_PAD)
        .items_center()
        .radius(radius::BUTTON)
        .fill(c.accent_wash)
        .hover(c.hover)
        .press(c.pressed)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .role("button")
        .label(format!("{words}. Remove this filter"))
        .child(Cut::Tail.text(words).font(ty::LABEL_STRONG).color(c.ink))
        .child(icon(&glyphs::CLOSE, 12.0).color(c.ink_muted))
}

fn button_w(words: &str) -> f32 {
    words.chars().count() as f32 * BUTTON_CHAR_W + BUTTON_PAD
}

fn tool_w(words: &str) -> f32 {
    words.chars().count() as f32 * CHAR_W + 2.0 * space::ROW_PAD
}

fn table_tools(s: &State, t: &FieldsTable, layer: &mut Vec<El>, width: f32) -> El {
    let c = &s.theme.c;
    let dnp = shows("fields-include-dnp", "DNP", t.includes_dnp(), "Show the symbols marked Do not populate, in the chosen variant. The export follows this choice.", c, |s| s.fields_table_include(true));
    let excluded = shows("fields-include-bom", "Not in BOM", t.includes_excluded_from_bom(), "Show the symbols that are excluded from the BOM. They are never in the export, the count or the cost.", c, |s| s.fields_table_include(false));
    let regroup = t.loose.then(|| button(&s.theme.kit, "fields-regroup", "Regroup", Weight::Secondary).h(space::BUTTON_H).help("Sort and group the rows again by their new values.").on_press(State::fields_table_regroup));
    let only = (!t.filter.text.trim().is_empty()).then(|| {
        chip_with(format!("Only {}", t.filter.text.trim()), c).help("The view keeps only these references, also in the export. Press to see every symbol; Table Options has the filter.").on_press(|s: &mut State| {
            table(s).filter = TextEdit::new("");
            s.fields_table_filter();
        })
    });
    let place = if s.ui.view == View::Board { "Show on board" } else { "Show in schematic" };
    let export = button(&s.theme.kit, "fields-tab-export", "Export\u{2026}", Weight::Secondary).h(space::BUTTON_H).help("See the file that the table gives, and write it.").on_press(|s: &mut State| s.fields_table_tab(Tab::Export));
    let (label, help) = price_words(s);
    let priced = !t.parts.is_empty();
    let fits = icon_button(c, "fields-fit".into(), &icons::COLUMNS, space::ICON_BUTTON, s.workspace.supplies.fit)
        .role("switch")
        .checked(s.workspace.supplies.fit)
        .label("Fit the columns to the window")
        .help("Fit the columns to the window and to what they hold. Sizing a column by hand turns this off.")
        .on_press(State::fields_table_toggle_fit);
    let gap = space::ROW_PAD;
    let filter = t.filter.text.trim();
    let marks = 2.0 * (EYE_W + gap);
    let mut taken = 2.0 * space::EDGE + tool_w("Variant") + tool_w(t.variants.shown_name()).min(variants::CHOICE_W - tool_w("Variant")) + gap + tool_w("DNP") + tool_w("Not in BOM") + marks + space::ICON_BUTTON + gap + button_w("Export") + gap;
    if !filter.is_empty() {
        taken += tool_w(filter) + tool_w("Only") + gap;
    }
    if t.loose {
        taken += button_w("Regroup") + gap;
    }
    if priced {
        taken += tool_w("Boards") + BOARDS_W + gap;
    }
    let spare = width - taken - FIND_LEAST_W;
    let more_w = space::ICON_BUTTON + gap;
    let prices_w = if priced { button_w(&label) + gap } else { 0.0 };
    let locate_w = if t.rows.is_empty() { 0.0 } else { button_w(place) + gap };
    let (prices_out, locate_out, left) = if spare >= prices_w + locate_w {
        (true, true, spare - prices_w - locate_w)
    } else if spare >= prices_w + more_w {
        (true, false, spare - prices_w - more_w)
    } else {
        (false, false, spare - more_w)
    };
    let cramped = left < 0.0;
    let find_w = if cramped { (FIND_LEAST_W + left + tool_w("Variant")).clamp(FIND_CRAMPED_W, FIND_LEAST_W) } else { (FIND_LEAST_W + left).min(FIND_W) };
    let line = row().grow(1.0).min_w(0.0).gap(gap).items_center().child(finder(t, c, find_w).shrink().min_w(FIND_CRAMPED_W)).child(variants::choice(s, t, !cramped, layer).h(TOOL_H)).child(dnp).child(excluded).child(fits).children(only).children(regroup).child(spacer()).children(priced.then(|| boards(s, t, c)));
    let line = line.children((priced && prices_out).then(|| button(&s.theme.kit, "fields-prices", &label, Weight::Secondary).h(space::BUTTON_H).help(help).on_press(State::supplies_refresh)));
    if locate_out {
        let locate = (!t.rows.is_empty()).then(|| button(&s.theme.kit, "fields-locate", place, Weight::Secondary).h(space::BUTTON_H).help("Go to the symbols of the selected rows.").on_press(State::fields_table_locate));
        return line.children(locate).child(export);
    }
    let item = |words: &str, off: bool, press: fn(&mut State)| {
        MenuItem::new(words).disabled(off).on_select(move |s: &mut State| {
            table(s).more = false;
            press(s);
        })
    };
    let trigger = icon_button(c, "fields-more".into(), &icons::MORE, space::ICON_BUTTON, t.more).role("button").label("More").help("More").on_press(|s: &mut State| table(s).more ^= true);
    let menu = Menu::new("fields-more-menu").item(item(place, t.rows.is_empty(), State::fields_table_locate));
    let menu = if priced && !prices_out { menu.item(item(&label, false, State::supplies_refresh)) } else { menu };
    line.child(menu.trigger(trigger).open(t.more).on_close(|s: &mut State| table(s).more = false).build(&t.kit, layer)).child(export)
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn cost_line(t: &FieldsTable, supplies: &Supplies) -> Option<String> {
    let cost = t.cost(supplies);
    if cost.priced == 0 {
        return None;
    }
    let boards = supplies.boards();
    let mut words = format!("{} for {}", total_text(cost.total), if boards == 1 { "one board".to_owned() } else { format!("{boards} boards") });
    if cost.unpriced > 0 {
        words.push_str(&format!(", {} without a price", plural(cost.unpriced, "line", "lines")));
    }
    words.push_str(&match cost.oldest_days {
        Some(0) | None => ". Prices read today".to_owned(),
        Some(days) => format!(". Prices up to {} old", plural(days as usize, "day", "days")),
    });
    Some(words)
}

fn footer(s: &State, t: &FieldsTable, c: &Colors) -> El {
    let count = t.lines();
    let every = plural(count.all, "line", "lines");
    let lines = if count.shown == count.all { every } else { format!("{} of {every}", count.shown) };
    let out = (count.out > 0 && t.tab == Tab::Edit).then(|| text(format!("{} not in the BOM", plural(count.out, "line", "lines"))).font(ty::LABEL).color(c.ink));
    let unread = (!t.parts.is_empty() && !s.workspace.supplies.knows_any(&t.parts)).then(|| text("Prices not read yet").font(ty::LABEL).color(c.ink_muted));
    let facts = text(format!("{lines} \u{b7} {}", plural(t.pieces(), "part", "parts"))).font(ty::FIGURE).color(c.ink);
    let status = t.status.as_ref().map(|status| Cut::Tail.text(&status.text).font(ty::LABEL).color(if status.error { c.error } else { c.ink }).min_w(0.0).shrink());
    let cost = cost_line(t, &s.workspace.supplies).map(|words| Cut::Tail.text(words).font(ty::LABEL).color(c.ink_muted).min_w(0.0).shrink());
    let own = t.rows.iter().any(|row| row.overridden.contains(&true));
    let legend = own.then(|| row().gap(crate::theme::step::S1H).items_center().child(variant_mark(c)).child(text("Differs from < Default >").font(ty::LABEL).color(c.ink_muted)));
    let undo = t.status.as_ref().is_some_and(|status| status.undo).then(|| chip("fields-undo".into(), "Undo", false, c).help_keys(s.keymap.caps(Action::Undo)).on_press(|s: &mut State| s.fields_table_history(false)));
    let unsaved = s.unsaved_work();
    let status = status.or_else(|| unsaved.then(|| text("Unsaved changes").font(ty::LABEL).color(c.ink_muted)));
    let save = unsaved.then(|| chip("fields-save".into(), "Save", true, c).help("Write the schematic to its files").help_keys(s.keymap.caps(Action::Save)).on_press(State::fields_table_save));
    row().h(FOOT_H).px(space::EDGE).gap(space::EDGE).items_center().border_sides([0.5, 0.0, 0.0, 0.0], c.rule).child(facts).children(out).children(cost).children(unread).children(legend).child(spacer()).children(status).children(undo).children(save)
}

pub fn page(s: &State, t: &FieldsTable, [x, y, width, height]: [f32; 4]) -> El {
    let c = &s.theme.c;
    let mut layer = Vec::new();
    let (tools, body) = match t.tab {
        Tab::Edit => (variants::naming(t, c).unwrap_or_else(|| table_tools(s, t, &mut layer, width)), grid(t, &s.workspace.supplies, &fit_of(s, t, width), c, width)),
        Tab::Export => (export_view::tools(s, t, c), export_view::body(t, c)),
    };
    let least = if t.tab == Tab::Edit { NARROWEST } else { 0.0 };
    let bar = row().h(space::CONTROL + space::ROW_PAD).px(space::EDGE).items_center().child(tools);
    let bar = if width < least { col().key("fields-tools").w_full().scroll_x().scroll_edge_fade(24.0).child(bar.w(least)) } else { bar };
    col()
        .key("bom-page")
        .role("region")
        .label(super::TITLE)
        .absolute(x, y)
        .size(width, height)
        .fill(c.panel)
        .child(bar.border_sides([0.0, 0.0, 0.5, 0.0], c.rule))
        .child(col().grow(1.0).min_h(0.0).min_w(0.0).child(body))
        .child(footer(s, t, c))
        .children(layer)
}
