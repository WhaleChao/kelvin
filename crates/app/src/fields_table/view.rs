// Port of KiCad 10.0.8 eeschema/dialogs/dialog_symbol_fields_table_base.cpp, the Edit tab: the fields and the toolbar and the grid of the dialog in Kelvin's look.

use crate::shell::chrome::Cut;
use std::borrow::Cow;

use rune::{Color, Cursor, Drag, El, GrowthSpec, Key, KeyEvent, Phase, TextEdit, Tx, col, el, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Checkbox, ControlSize, Select, SelectAppearance, TextInput};

use super::export::Tab;
use super::export_view::{self, tabs};
use super::variants;
use super::panel::{SIDE_W, controls};
use super::columns::{LEAST_W, Widths, moved_to};
use super::supply::{Known, NAMES, Supplies, price_text, total_text};
use super::{CellTool, Column, FieldsTable, Place, Row, Scope, Step, cell_key, row_key, table};
use crate::cells::{self, ROW_H};
use crate::shell::model::typed_text;
use crate::shell::keymap::Action;
use crate::shell::{State, View, icons};
use crate::theme::{Colors, radius, space, text as ty};

const INLINE_VARIANTS_FROM: f32 = 1500.0;
const BAR_H: f32 = 52.0;
const SUPPLY_W: f32 = 92.0;
const TOOLS_W: f32 = 880.0;
const TOOLBAR_H: f32 = 52.0;
const HANDLE_W: f32 = 6.0;
const DRAGGED: f32 = 8.0;
const GRID_HEAD_H: f32 = 30.0;
const EXPANDER_W: f32 = 20.0;
const EDIT: &str = "fields-cell-edit";

fn grid_row(s: &State, i: usize) -> El {
    let c = &s.theme.c;
    let Some(t) = s.fields_table.as_ref() else { return el() };
    let Some(r) = t.rows.get(i) else { return el() };
    let shown = t.shown();
    let count = shown.len();
    let cells = shown.into_iter().enumerate().map(|(place, (column_at, column))| {
        let face = cell(t, i, column_at, column, count, c);
        if place > 0 || !t.grouped {
            return face;
        }
        sized(row().items_center().child(expander(r.place, i, c)).child(face.w_full().min_w(0.0).grow(1.0)), column, count, &t.widths)
    });
    let wash = if r.place == Place::Child { c.well } else { crate::shell::chrome::stripe(s, i, Color::TRANSPARENT) };
    let supplies = &s.workspace.supplies;
    cells::grid_row(wash, c).children(cells).children(supply_cells(t, r, supplies, c))
}

fn expander(place: Place, at: usize, c: &Colors) -> El {
    let base = el().size(EXPANDER_W, ROW_H).shrink();
    if matches!(place, Place::Single | Place::Child) {
        return base;
    }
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
    if t.parts.is_empty() { Vec::new() } else { (0..NAMES.len()).filter(|&at| supplies.shown[at]).collect() }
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
        Known::NotFetched => [muted("Not read"), muted(""), muted("")],
        Known::NotSold => [muted("Not listed"), muted(""), muted("")],
        Known::Sold { stock, short, unit, total } => [(stock.to_string(), if *short { c.error } else { c.ink }), money(*unit, price_text), money(*total, total_text)],
        Known::Mixed { total } => [muted("Mixed"), muted(""), total.map_or_else(|| muted(""), |total| (total_text(total), c.ink))],
    };
    let help = matches!(known, Known::Sold { short: true, .. }).then_some("The stock does not cover this line.");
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

fn width(column: &Column, widths: &Widths) -> Option<f32> {
    if let Some(chosen) = widths.get(&column.name).filter(|chosen| **chosen > 0) {
        return Some((*chosen as f32).max(LEAST_W));
    }
    match column.name.as_str() {
        "Reference" => Some(150.0),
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

fn min_total(t: &FieldsTable, supplies: &Supplies) -> f32 {
    let shown = t.shown();
    let floor = floor(shown.len());
    shown.iter().map(|(_, column)| width(column, &t.widths).unwrap_or(floor)).sum::<f32>() + 16.0 + supply_columns(t, supplies).len() as f32 * SUPPLY_W
}

fn sized(e: El, column: &Column, shown: usize, widths: &Widths) -> El {
    let floor = floor(shown);
    match width(column, widths) {
        Some(w) => e.w(w).shrink(),
        None if column.name == "Footprint" => e.grow(2.0).min_w(floor),
        None => e.grow(1.0).min_w(floor),
    }
}

fn cell_keys(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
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

pub(super) fn variant_mark(c: &Colors) -> El {
    el().size(space::STRIP_PAD, space::STRIP_PAD).shrink().radius(radius::FULL).fill(c.accent)
}

fn cell(t: &FieldsTable, row_at: usize, column_at: usize, column: &Column, columns: usize, c: &Colors) -> El {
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
        return sized(input, column, columns, &t.widths);
    }
    let active = t.active == (row_at, column_at);
    let mixed = shown == "-- mixed values --";
    let inherited = r.inherited.get(column_at) == Some(&true);
    let overridden = r.overridden.get(column_at) == Some(&true);
    let ink = if mixed || column.derived() || inherited { c.ink_muted } else { c.ink };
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
    let frame = cells::frame(cell_key(row_at, column_at), active, c).gap(space::STRIP_PAD).children(overridden.then(|| variant_mark(c))).child(body).children(tool);
    let frame = if t.in_range(row_at, column_at) {
        frame.fill(c.active)
    } else {
        frame
    };
    sized(frame, column, columns, &t.widths)
        .cursor(if column.derived() { Cursor::Default } else { Cursor::Text })
        .focus_ring(1.5, -1.5, c.accent)
        .label(if mixed { format!("{}: mixed values", column.label) } else { format!("{}: {label}", column.label) })
        .on_press_tx(move |s: &mut State, tx| {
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

fn grid_key(s: &State, i: usize) -> Cow<'_, str> {
    let Some(t) = s.fields_table.as_ref() else { return Cow::Borrowed("missing") };
    Cow::Owned(row_key(t, i))
}

fn resizer(at: usize, current: f32, label: &str, c: &Colors) -> El {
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

fn header(t: &FieldsTable, supplies: &Supplies, c: &Colors) -> El {
    let sorted = t.sorted_by();
    let columns = t.shown().len();
    let widths: Vec<(usize, f32)> = t.shown().iter().map(|(at, _)| (*at, rune::memo::layout_size(&format!("fields-head-{at}")).map_or(FLOOR, |[w, _]| w))).collect();
    let heads = t.shown().into_iter().map(|(at, column)| {
        let widths = widths.clone();
        let current = widths.iter().find(|(shown, _)| *shown == at).map_or(FLOOR, |(_, w)| *w);
        let arrow = sorted.filter(|(current, _)| *current == at).map(|(_, ascending)| {
            icon(if ascending { &icons::MOVE_UP } else { &icons::MOVE_DOWN }, 12.0).color(c.ink_muted)
        });
        let label = Cut::Tail.text(&column.label).font(ty::LABEL_STRONG).color(c.ink);
        let head = row().key(format!("fields-head-{at}")).h(GRID_HEAD_H).px(space::ROW_PAD).gap(4.0).items_center().child(label).children(arrow).child(resizer(at, current, &column.label, c));
        let head = sized(head, column, columns, &t.widths).on_drag(move |s: &mut State, d: &mut Drag, _| {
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
    row().h(GRID_HEAD_H).px(8.0).items_center().border_sides([0.0, 0.0, 0.5, 0.0], c.edge).children(heads).children(supply_columns(t, supplies).into_iter().map(|at| row().w(SUPPLY_W).shrink().px(space::ROW_PAD).justify_end().child(text(NAMES[at]).font(ty::LABEL_STRONG).color(c.ink_muted))))
}

fn grid(t: &FieldsTable, supplies: &Supplies, c: &Colors, room: f32) -> El {
    if t.rows.is_empty() {
        let filtered = !t.filter.text.trim().is_empty();
        let (title, hint) = if !filtered {
            ("No symbols", "The schematic has no symbol in this scope.")
        } else {
            ("No symbol matches the filter", "Clear the filter to see every symbol of the scope.")
        };
        let clear = filtered.then(|| {
            Button::new("Clear filter")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Regular)
                .on_press(|s: &mut State| {
                    table(s).filter = TextEdit::new("");
                    s.fields_table_filter();
                })
                .build(&t.kit)
                .key("fields-clear-filter")
        });
        return col().grow(1.0).center().gap(8.0).child(text(title).font(ty::BODY_STRONG).color(c.ink)).child(text(hint).font(ty::LABEL).color(c.ink_muted)).children(clear);
    }
    if t.shown().is_empty() {
        return col().grow(1.0).center().gap(4.0).child(text("No column is shown").font(ty::BODY_STRONG).color(c.ink)).child(text("Tick Show next to a field to see its column.").font(ty::LABEL).color(c.ink_muted));
    }
    let rows = col().key("fields-rows").growth(GrowthSpec::default()).virtual_rows(t.rows.len(), ROW_H, grid_key, grid_row);
    let content = col().grow(1.0).min_h(0.0).child(header(t, supplies, c)).child(crate::shell::chrome::scrolled(col().grow(1.0).min_h(0.0)).child(rows));
    let total = min_total(t, supplies);
    if total > room {
        return col().key("fields-scroll").scroll_x().scroll_edge_fade(24.0).w_full().grow(1.0).min_h(0.0).child(content.w(total));
    }
    content
}

fn toolbar(t: &FieldsTable, c: &Colors, layer: &mut Vec<El>, compact: bool) -> El {
    let filter_w = if compact { 196.0 } else { 260.0 };
    let k = &t.kit;
    let filter = TextInput::new(&t.filter)
        .width(Some(filter_w))
        .label("Filter")
        .placeholder("Filter by reference\u{2026}")
        .on_edit(|s: &mut State| &mut table(s).filter)
        .on_change(|s: &mut State, _| s.fields_table_filter())
        .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let enter = matches!(ev.key, Key::Down | Key::Enter);
            let t = table(s);
            if enter && !t.rows.is_empty() {
                let (row, column) = t.active;
                tx.scroll_into_view(row_key(t, row));
                tx.focus_when_shown(cell_key(row, column), true);
            }
            enter
        })
        .build(k)
        .key("fields-filter")
        .autofocus();
    let names: Vec<&str> = Scope::ALL.iter().map(|scope| scope.label()).collect();
    let scope = Select::new("fields-scope", &names)
        .appearance(SelectAppearance::Field)
        .width(if compact { 168.0 } else { 190.0 })
        .current(Some(t.scope.label()))
        .label("Scope")
        .open(t.menu)
        .on_toggle(|s: &mut State| {
            let t = table(s);
            t.menu = !t.menu;
        })
        .on_close(|s: &mut State| table(s).menu = false)
        .on_choose(|s: &mut State, chosen, _| {
            if let Some(scope) = Scope::ALL.into_iter().find(|scope| scope.label() == chosen) {
                s.fields_table_scope(scope);
            }
        })
        .build(k, layer);
    let group = Checkbox::new(t.grouping()).label("Group symbols").on_toggle(|s: &mut State| s.fields_table_group_symbols()).build(k).key("fields-group-symbols");
    let dnp = Checkbox::new(t.includes_dnp()).label("Show DNP").on_toggle(|s: &mut State| s.fields_table_include(true)).build(k).key("fields-include-dnp").help("Show the symbols marked Do not populate, in the chosen variant. The export follows this choice.");
    let expand = t.grouped.then(|| {
        let open = t.all_expanded();
        Button::new(if open { "Collapse all" } else { "Expand all" }).variant(ButtonVariant::Ghost).control_size(ControlSize::Regular).on_press(|s: &mut State| s.fields_table_expand_all()).build(k).key("fields-expand-all")
    });
    let regroup = t.loose.then(|| Button::new("Regroup").variant(ButtonVariant::Ghost).control_size(ControlSize::Regular).icon(&icons::REFRESH).help("Sort and group the rows again by their new values.").on_press(|s: &mut State| s.fields_table_regroup()).build(k).key("fields-regroup"));
    let filter = col().w(filter_w).gap(crate::theme::step::HALF).child(filter).child(text("\u{2193} to edit first row").font(ty::MICRO).color(c.ink_muted));
    row().h(TOOLBAR_H).px(16.0).gap(if compact { 8.0 } else { 16.0 }).items_center().border_sides([0.0, 0.0, 0.5, 0.0], c.rule).child(filter).child(scope).child(group).child(dnp).children(expand).children(regroup)
}

fn boards(t: &FieldsTable, supplies: &Supplies, c: &Colors) -> El {
    let input = TextInput::new(&supplies.boards)
        .width(Some(64.0))
        .label("Boards")
        .text_style(ty::LABEL)
        .height(ROW_H)
        .on_edit(|s: &mut State| &mut s.workspace.supplies.boards)
        .build(&t.kit)
        .key("fields-boards")
        .help("The number of boards that the stock and the totals are for.");
    row().gap(8.0).items_center().child(text("Boards").font(ty::LABEL).color(c.ink_muted)).child(input)
}

fn actions(s: &State, t: &FieldsTable, c: &Colors) -> El {
    let supplies = &s.workspace.supplies;
    let button = |label: String, key: &'static str, help: &'static str, press: fn(&mut State)| Button::new(label).variant(ButtonVariant::Neutral).control_size(ControlSize::Regular).help(help).on_press(press).build(&t.kit).key(key);
    let prices = (!t.parts.is_empty()).then(|| match supplies.progress() {
        Some((done, total)) => button(format!("Stop ({done} of {total})"), "fields-prices", "Stop reading prices.", State::supplies_refresh),
        None => button("Update prices".to_owned(), "fields-prices", "Read stock and prices from JLCPCB. Only the part numbers are sent.", State::supplies_refresh),
    });
    let place = if s.ui.view == View::Board { "Show on board" } else { "Show in schematic" };
    let locate = (t.tab == Tab::Edit && !t.rows.is_empty()).then(|| button(place.to_owned(), "fields-locate", "Go to the symbols of the selected rows.", State::fields_table_locate));
    row().gap(space::BUTTON_GAP).items_center().children(prices.is_some().then(|| boards(t, supplies, c))).children(prices).children(locate)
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
    let count = t.groups.len();
    let lines = if !t.filter.text.trim().is_empty() && count != t.total { format!("{count} of {}", plural(t.total, "line", "lines")) } else { plural(count, "line", "lines") };
    let facts = text(format!("{lines} \u{b7} {}", plural(t.pieces(), "part", "parts"))).font(ty::FIGURE).color(c.ink);
    let status = t.status.as_ref().map(|status| Cut::Tail.text(&status.text).font(ty::LABEL).color(if status.error { c.error } else { c.ink }).min_w(0.0).shrink());
    let cost = cost_line(t, &s.workspace.supplies).map(|words| Cut::Tail.text(words).font(ty::LABEL).color(c.ink_muted).min_w(0.0).shrink());
    let undo = t.status.as_ref().is_some_and(|status| status.undo).then(|| Button::new("Undo").variant(ButtonVariant::Neutral).control_size(ControlSize::Regular).on_press(|s: &mut State| s.fields_table_history(false)).build(&t.kit).key("fields-undo"));
    let save = Button::new("Save schematic").control_size(ControlSize::Regular).help("Write the schematic to its files.").on_press(|s: &mut State| s.fields_table_save()).build(&t.kit).key("fields-save").help_keys(s.keymap.caps(Action::Save));
    row().h(BAR_H).px(16.0).gap(16.0).items_center().border_sides([0.5, 0.0, 0.0, 0.0], c.rule).child(facts).children(cost).child(spacer()).children(status).children(undo).child(save)
}

pub fn page(s: &State, t: &FieldsTable, [x, y, width, height]: [f32; 4]) -> El {
    let c = &s.theme.c;
    let supplies = &s.workspace.supplies;
    let mut layer = Vec::new();
    let hidden = t.tab == Tab::Edit && s.ui.eeschema.field_editor_sidebar_collapsed;
    let room = if hidden { width } else { width - SIDE_W };
    let compact = room < 660.0;
    let short = height < 760.0;
    let inline = width >= INLINE_VARIANTS_FROM;
    let variants = (t.tab == Tab::Edit).then(|| variants::strip(t, c, &mut layer, compact, !inline));
    let (above, beside) = if inline { (variants, None) } else { (None, variants) };
    let (side, body) = match t.tab {
        Tab::Edit => {
            let line = toolbar(t, c, &mut layer, compact);
            let line = if room < TOOLS_W { col().key("fields-tools").w_full().scroll_x().scroll_edge_fade(24.0).child(line.w(TOOLS_W)) } else { line };
            let tools = col().child(line).children(beside);
            let tools = if room < 560.0 { col().w_full().scroll_x().scroll_edge_fade(24.0).child(tools.w(560.0)) } else { tools };
            let body = col().grow(1.0).min_w(0.0).min_h(0.0).h_full().child(tools).child(grid(t, supplies, c, room));
            (controls(t, supplies, c, short), body)
        }
        Tab::Export => (export_view::side(t, c), export_view::body(t, c).h_full()),
    };
    let side = if short { crate::shell::chrome::scrolled(col().key("fields-options-scroll").min_h(0.0)).child(side) } else { side };
    let words = if hidden { "Show the fields panel" } else { "Hide the fields panel" };
    let sidebar = (t.tab == Tab::Edit).then(|| crate::shell::chrome::icon_button(c, "fields-sidebar".into(), &icons::SIDEBAR, space::ICON_BUTTON, !hidden).role("button").label(words).help(words).on_press(|s: &mut State| s.fields_table_sidebar()));
    let bar = row().h(BAR_H).px(16.0).gap(16.0).items_center().border_sides([0.0, 0.0, 0.5, 0.0], c.rule).children(sidebar).child(tabs(t, c)).children(above).child(spacer()).child(actions(s, t, c));
    col()
        .key("bom-page")
        .role("region")
        .label(super::TITLE)
        .absolute(x, y)
        .size(width, height)
        .fill(c.panel)
        .child(bar)
        .child(row().grow(1.0).min_h(0.0).children((!hidden).then(|| side.h_full().w(SIDE_W))).child(body))
        .child(footer(s, t, c))
        .children(layer)
}
