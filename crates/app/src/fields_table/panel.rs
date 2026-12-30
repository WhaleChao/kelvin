// Port of KiCad 10.0.8 eeschema/dialogs/dialog_symbol_fields_table_base.cpp: the view controls grid (Show, Group by, label), the Add, Rename and Remove Field buttons, the view presets, and the BOM and cross-probe items of the menu, as the sidebar of the bill of materials.

use rune::{Color, Cursor, El, Key, TextEdit, col, el, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, TextInput, glyphs};

use super::export::Tab;
use super::presets::Preset;
use super::supply::NAMES;
use super::{Column, FieldsTable, Scope, export_view, table};
use crate::cells::ROW_H;
use crate::shell::chrome::{Cut, group_label, icon_button, scrolled, swap, weighted};
use crate::shell::dock::files;
use crate::shell::keymap::Action;
use crate::shell::layers_panel::{check_row, disclosure, tab_button};
use crate::shell::{State, icons};
use crate::theme::{Colors, motion, radius, space, text as ty};

const MARK_W: f32 = 24.0;
const FOOT_SHARE: f32 = 0.6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Foot {
    pub presets: bool,
    pub supplier: bool,
    pub options: bool,
}

pub fn header(s: &State) -> El {
    let c = &s.theme.c;
    let covered = files::chosen(s);
    let export = s.fields_table.as_ref().is_some_and(|t| t.tab == Tab::Export);
    let name = if export { "Format" } else { "Fields" };
    let title = if files::offered(s) { tab_button(s, name, !covered, |s| files::choose(s, false)) } else { text(name).font(ty::LABEL_STRONG).color(c.ink).pl(space::ROW_PAD) };
    let count = s.fields_table.as_ref().filter(|_| !export).map(|t| text(t.columns.len().to_string()).font(ty::FIGURE).color(c.ink));
    let hide = if covered {
        files::hide(s)
    } else {
        icon_button(c, "fields-hide".into(), &icons::PANEL_HIDE, space::ROW_H, false).label("Hide the sidebar").help("Hide the sidebar").help_keys(s.keymap.caps(Action::ToggleLeftDock)).on_press(|s: &mut State| s.run(Action::ToggleLeftDock))
    };
    row().h(space::CONTROL).px(space::STRIP_PAD).gap(crate::theme::step::HALF).items_center().children(files::tab(s)).child(title).children(count).child(spacer()).child(hide)
}

fn eye(c: &Colors, key: String, name: &str, on: bool, press: impl Fn(&mut State) + 'static) -> El {
    let words = format!("{} {name}", if on { "Hide" } else { "Show" });
    el().key(key)
        .size(MARK_W, MARK_W)
        .center()
        .radius(radius::TIP)
        .cursor(Cursor::Pointer)
        .hover(c.hover)
        .press(c.pressed)
        .focusable(true)
        .role("switch")
        .checked(on)
        .label(words.clone())
        .help(words)
        .on_press(press)
        .child(swap(&glyphs::EYE, &glyphs::EYE_OFF, !on, 16.0, if on { c.ink_muted } else { c.ink_muted.alpha(0.7) }))
}

fn group_mark(c: &Colors, at: usize, column: &Column) -> El {
    if column.derived() && column.name != "Reference" {
        return el().size(MARK_W, MARK_W);
    }
    let on = column.group_by;
    let words = if on { format!("Stop grouping by {}", column.label) } else { format!("Group rows by {}", column.label) };
    el().key(format!("fields-group-{at}"))
        .size(MARK_W, MARK_W)
        .center()
        .radius(radius::TIP)
        .cursor(Cursor::Pointer)
        .hover(c.hover)
        .press(c.pressed)
        .focusable(true)
        .role("switch")
        .checked(on)
        .label(words.clone())
        .help(words)
        .on_press(move |s: &mut State| s.fields_table_toggle(at, true))
        .child(icon(&icons::LAYERS, 16.0).color(if on { c.ink } else { c.ink_muted.alpha(0.35) }))
}

fn line(c: &Colors, key: String, on: bool) -> El {
    row().key(key)
        .h(space::ROW_H)
        .pl(space::ROW_PAD)
        .pr(crate::theme::step::HALF)
        .items_center()
        .radius(radius::ROW)
        .fill(if on { c.accent_wash } else { Color::TRANSPARENT })
        .hover(c.hover)
        .press(c.pressed)
        .motion(motion::FAST)
}

fn field_row(t: &FieldsTable, at: usize, column: &Column, c: &Colors) -> El {
    let selected = t.selected == Some(at);
    let ink = if column.show { c.ink } else { c.ink_muted };
    let own = if column.label == column.name { String::new() } else { format!(" Field: {}.", column.name) };
    let help = if selected { "Close the field.".to_owned() } else { format!("Rename, relabel, reorder or remove this field.{own}") };
    let face = line(c, format!("fields-field-{at}"), selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .role("button")
        .expanded(selected)
        .label(format!("Edit field {}", column.label))
        .on_press(move |s: &mut State| s.fields_table_select_field(at))
        .child(weighted(&column.label, ty::LABEL, ty::LABEL_STRONG, selected, ink).grow(1.0).min_w(0.0).help(help))
        .child(group_mark(c, at, column))
        .child(eye(c, format!("fields-show-{at}"), &column.label, column.show, move |s: &mut State| s.fields_table_toggle(at, false)));
    col().child(face).children(selected.then(|| detail(t, at, column, c).pt(space::STRIP_PAD)))
}

fn labelled(c: &Colors, name: &str, input: El) -> El {
    row().gap(8.0).items_center().child(text(name).font(ty::LABEL).color(c.ink_muted).w(40.0).shrink()).child(input.grow(1.0).min_w(0.0))
}

fn detail(t: &FieldsTable, at: usize, column: &Column, c: &Colors) -> El {
    let k = &t.kit;
    let user = column.user_field();
    let invalid = t.field_error.is_some();
    let name = TextInput::new(&t.name_edit)
        .width(None)
        .label("Field name")
        .text_style(ty::LABEL)
        .height(ROW_H)
        .disabled(!user)
        .invalid(invalid)
        .on_edit(|s: &mut State| &mut table(s).name_edit)
        .on_submit(|s: &mut State, _| s.fields_table_commit_name())
        .on_key(|s: &mut State, ev: &rune::KeyEvent, _| {
            let t = table(s);
            let revert = ev.key == Key::Escape && (t.field_error.is_some() || t.selected.and_then(|at| t.columns.get(at)).is_some_and(|c| c.name != t.name_edit.text));
            if revert {
                let name = t.selected.and_then(|at| t.columns.get(at)).map(|c| c.name.clone()).unwrap_or_default();
                t.name_edit = rune::TextEdit::new(name);
                t.field_error = None;
            }
            revert
        })
        .build(k)
        .key("fields-name");
    let name = if user {
        name
    } else {
        let reason = if column.mandatory() { "A mandatory field keeps its name." } else { "A generated column has a fixed name." };
        name.help(reason)
    };
    let label = TextInput::new(&t.label_edit)
        .width(None)
        .label("Column label")
        .text_style(ty::LABEL)
        .height(ROW_H)
        .on_edit(|s: &mut State| &mut table(s).label_edit)
        .on_submit(|s: &mut State, _| s.fields_table_commit_label())
        .build(k)
        .key("fields-label");
    let error = t.field_error.as_ref().map(|message| text(message).font(ty::LABEL).color(c.error).wrap().w_full());
    let last = t.columns.len().saturating_sub(1);
    let up = IconButton::new(&icons::MOVE_UP)
        .variant(IconButtonVariant::Ghost)
        .label("Move up")
        .help("Up in this list, left in the table")
        .disabled(at == 0)
        .on_press(|s: &mut State| s.fields_table_move_field(false))
        .build(k)
        .key("fields-up");
    let down = IconButton::new(&icons::MOVE_DOWN)
        .variant(IconButtonVariant::Ghost)
        .label("Move down")
        .help("Down in this list, right in the table")
        .disabled(at >= last)
        .on_press(|s: &mut State| s.fields_table_move_field(true))
        .build(k)
        .key("fields-down");
    let remove = Button::new("Remove")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .icon(&icons::REMOVE)
        .disabled(!user)
        .help(if user { "Every symbol loses this field. Undo brings it back." } else { "Mandatory and generated columns cannot be removed. Hide one with its eye." })
        .on_press(|s: &mut State| s.fields_table_remove_field())
        .build(k)
        .key("fields-remove");
    col().px(space::ROW_PAD).pb(space::ROW_PAD).gap(crate::theme::step::S1H).child(labelled(c, "Name", name)).children(error).child(labelled(c, "Label", label)).child(row().gap(2.0).child(up).child(down).child(spacer()).child(remove))
}

fn add_field(t: &FieldsTable, c: &Colors) -> El {
    let Some(edit) = &t.new_field else {
        return line(c, "fields-new-open".into(), false)
            .gap(space::ROW_PAD)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .role("button")
            .label("Add a field")
            .help("Every symbol gets the field, and the column shows in the table.")
            .on_press_tx(|s: &mut State, tx| {
                table(s).new_field = Some(TextEdit::new(""));
                tx.focus_when_shown("fields-new", true);
            })
            .child(text("Add field\u{2026}").font(ty::LABEL).color(c.ink_muted).grow(1.0))
            .child(el().size(MARK_W, MARK_W).center().child(icon(&icons::ADD, 16.0).color(c.ink_muted)));
    };
    let input = TextInput::new(edit)
        .width(None)
        .label("New field name")
        .placeholder("Name, then Enter")
        .text_style(ty::LABEL)
        .height(ROW_H)
        .invalid(t.new_error.is_some())
        .on_edit(|s: &mut State| table(s).new_field.get_or_insert_with(|| TextEdit::new("")))
        .on_change(|s: &mut State, _| table(s).new_error = None)
        .on_submit(|s: &mut State, tx| s.fields_table_add_field(tx))
        .on_key(|s: &mut State, ev: &rune::KeyEvent, _| {
            let close = ev.key == Key::Escape;
            if close {
                let t = table(s);
                (t.new_field, t.new_error) = (None, None);
            }
            close
        })
        .build(&t.kit)
        .key("fields-new");
    let error = t.new_error.as_ref().map(|message| text(message).font(ty::LABEL).color(c.error).wrap().w_full());
    col().px(space::STRIP_PAD).py(space::STRIP_PAD).gap(space::STRIP_PAD).child(input).children(error)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bom,
    Format,
}

impl Kind {
    fn apply(self, s: &mut State, name: &str) {
        match self {
            Kind::Bom => s.fields_table_apply_preset(name),
            Kind::Format => s.fields_table_apply_format(name),
        }
    }

    fn begin(self, s: &mut State) {
        match self {
            Kind::Bom => s.fields_table_begin_preset(),
            Kind::Format => s.fields_table_format_begin(),
        }
    }

    fn cancel(self, s: &mut State) {
        match self {
            Kind::Bom => s.fields_table_cancel_preset(),
            Kind::Format => s.fields_table_format_cancel(),
        }
    }

    fn save(self, s: &mut State) {
        match self {
            Kind::Bom => s.fields_table_save_preset(),
            Kind::Format => s.fields_table_format_save(),
        }
    }

    fn delete(self, s: &mut State, name: &str) {
        match self {
            Kind::Bom => s.fields_table_delete_preset(name),
            Kind::Format => s.fields_table_format_delete(name),
        }
    }

    fn naming(self, s: &mut State) -> &mut rune::TextEdit {
        let t = table(s);
        match self {
            Kind::Bom => t.naming.as_mut(),
            Kind::Format => t.export.naming.as_mut(),
        }
        .expect("a preset is being named")
    }

    fn key(self) -> &'static str {
        match self {
            Kind::Bom => "fields-preset",
            Kind::Format => "fields-format",
        }
    }
}

pub struct PresetList<'a> {
    pub kind: Kind,
    pub presets: &'a [Preset],
    pub current: Option<usize>,
    pub naming: Option<&'a rune::TextEdit>,
    pub error: Option<&'a String>,
}

fn choice_row(c: &Colors, key: String, name: &str, on: bool) -> El {
    row().key(key)
        .h(space::ROW_H)
        .px(space::ROW_PAD)
        .gap(space::ROW_PAD)
        .items_center()
        .radius(radius::ROW)
        .cursor(Cursor::Pointer)
        .hover(c.hover)
        .press(c.pressed)
        .focusable(true)
        .role("radio")
        .checked(on)
        .label(name.to_owned())
        .child(el().w(16.0).children(on.then(|| icon(&glyphs::CHECK, 14.0).color(c.ink))))
        .child(Cut::Middle.text(name.to_owned()).font(ty::LABEL).color(c.ink).grow(1.0).min_w(0.0))
}

fn preset_row(kind: Kind, at: usize, preset: &Preset, on: bool, c: &Colors) -> El {
    let (name, removed) = (preset.name.clone(), preset.name.clone());
    choice_row(c, format!("{}-{at}", kind.key()), &preset.name, on)
        .on_press(move |s: &mut State| kind.apply(s, &name))
        .children((!preset.read_only).then(|| icon_button(c, format!("{}-delete-{at}", kind.key()), &glyphs::CLOSE, MARK_W, false).label(format!("Delete preset {removed}")).help(format!("Delete preset {removed}")).on_press(move |s: &mut State| kind.delete(s, &removed))))
}

pub fn presets(t: &FieldsTable, list: &PresetList, c: &Colors) -> El {
    let kind = list.kind;
    let rows = list.presets.iter().enumerate().map(|(at, preset)| preset_row(kind, at, preset, list.current == Some(at), c));
    let save = match list.naming {
        None => line(c, format!("{}-save", kind.key()), false)
            .gap(space::ROW_PAD)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .role("button")
            .label("Save as preset")
            .help("Keep the present settings in the project under a name.")
            .on_press(move |s: &mut State| kind.begin(s))
            .child(el().w(16.0).child(icon(&icons::ADD, 14.0).color(c.ink_muted)))
            .child(text("Save as preset\u{2026}").font(ty::LABEL).color(c.ink_muted)),
        Some(edit) => TextInput::new(edit)
            .width(None)
            .label("Preset name")
            .placeholder("Name, then Enter")
            .text_style(ty::LABEL)
            .height(ROW_H)
            .invalid(list.error.is_some())
            .on_edit(move |s: &mut State| kind.naming(s))
            .on_change(move |s: &mut State, _| match kind {
                Kind::Bom => table(s).preset_error = None,
                Kind::Format => table(s).export.preset_error = None,
            })
            .on_submit(move |s: &mut State, _| kind.save(s))
            .on_key(move |s: &mut State, ev: &rune::KeyEvent, _| {
                let cancel = ev.key == Key::Escape;
                if cancel {
                    kind.cancel(s);
                }
                cancel
            })
            .build(&t.kit)
            .key(format!("{}-name", kind.key()))
            .autofocus(),
    };
    let error = list.error.map(|message| text(message).font(ty::LABEL).color(c.error).wrap().w_full().px(space::ROW_PAD));
    let custom = list.current.is_none().then(|| {
        row().h(space::ROW_H).px(space::ROW_PAD).gap(space::ROW_PAD).items_center().help("The present settings are not one of the presets. Save them to keep them under a name.")
            .child(el().w(16.0).child(icon(&glyphs::CHECK, 14.0).color(c.ink)))
            .child(text("Custom").font(ty::LABEL).color(c.ink))
    });
    col().children(custom).children(rows).child(save).children(error)
}

fn supplier(s: &State, t: &FieldsTable) -> El {
    let c = &s.theme.c;
    if t.parts.is_empty() {
        return col().child(text("Fill an LCSC or Manufacturer Part Number field to see stock and prices.").font(ty::LABEL).color(c.ink_muted).wrap().px(space::ROW_PAD).pb(space::ROW_PAD));
    }
    let shown = s.workspace.supplies.shown;
    let unread = (!s.workspace.supplies.knows_any(&t.parts)).then(|| text("The columns show after Update prices.").font(ty::LABEL).color(c.ink_muted).wrap().px(space::ROW_PAD).pb(space::STRIP_PAD));
    col().children(unread).children(NAMES.iter().enumerate().map(move |(at, name)| {
        line(c, format!("fields-supply-row-{at}"), false)
            .child(Cut::Tail.text(*name).font(ty::LABEL).color(if shown[at] { c.ink } else { c.ink_muted }).grow(1.0).min_w(0.0))
            .child(eye(c, format!("fields-supply-{at}"), name, shown[at], move |s: &mut State| s.supplies_keep(|kept| kept.shown[at] ^= true)))
    }))
}

fn references(t: &FieldsTable, c: &Colors) -> El {
    let input = TextInput::new(&t.filter)
        .width(None)
        .label("Only these references")
        .placeholder("All, or R1*")
        .text_style(ty::LABEL)
        .height(ROW_H - 2.0)
        .on_edit(|s: &mut State| &mut table(s).filter)
        .on_submit(|s: &mut State, _| s.fields_table_filter())
        .build(&t.kit)
        .key("fields-references")
        .help("Keeps only these references in the view, its presets and the export. Press Enter to apply.");
    row().px(space::ROW_PAD).py(space::STRIP_PAD).gap(space::ROW_PAD).items_center().child(text("References").font(ty::LABEL).color(c.ink_muted)).child(input.grow(1.0).min_w(0.0))
}

fn foot(s: &State, t: &FieldsTable) -> El {
    let c = &s.theme.c;
    let open = s.workspace.supplies.foot;
    let list = PresetList { kind: Kind::Bom, presets: &t.presets, current: t.current_preset(), naming: t.naming.as_ref(), error: t.preset_error.as_ref() };
    let options = || {
        let scope = |key: &'static str, scope: Scope| choice_row(c, key.into(), scope.label(), t.scope == scope).on_press(move |s: &mut State| s.fields_table_scope(scope));
        col()
            .child(references(t, c))
            .child(check_row(s, "fields-group-symbols", "Group symbols", t.grouping(), Vec::new(), State::fields_table_group_symbols))
            .child(group_label(c, "Sheets"))
            .child(scope("fields-scope-all", Scope::All))
            .child(scope("fields-scope-sheet", Scope::Sheet))
            .child(scope("fields-scope-down", Scope::SheetDown))
            .child(group_label(c, "The active row on the canvas"))
            .child(check_row(s, "fields-probe-highlight", "Highlight its first symbol", t.probe == 0, Vec::new(), |s| s.fields_table_cross_probe(0)))
            .child(check_row(s, "fields-probe-select", "Select all its symbols", t.probe == 1, Vec::new(), |s| s.fields_table_cross_probe(1)))
    };
    col()
        .key("fields-foot")
        .px(space::STRIP_PAD)
        .py(space::STRIP_PAD)
        .border_sides([0.5, 0.0, 0.0, 0.0], c.rule)
        .child(disclosure(s, "fields-presets", "Table Presets", Some(t.presets.len()), open.presets, |s| s.supplies_keep(|kept| kept.foot.presets ^= true)))
        .children(open.presets.then(|| presets(t, &list, c)))
        .child(disclosure(s, "fields-supplier", "Supplier Columns", None, open.supplier, |s| s.supplies_keep(|kept| kept.foot.supplier ^= true)))
        .children(open.supplier.then(|| supplier(s, t)))
        .child(disclosure(s, "fields-options", "Table Options", None, open.options, |s| s.supplies_keep(|kept| kept.foot.options ^= true)))
        .children(open.options.then(options))
}

pub fn sidebar(s: &State, room: f32) -> El {
    let c = &s.theme.c;
    let Some(t) = s.fields_table.as_ref() else { return col() };
    let pane = col().key("sidebar-fields").h(room).min_h(0.0).min_w(0.0).child(header(s));
    if t.tab == Tab::Export {
        return pane.child(scrolled(col().key("fields-format").grow(1.0).min_h(0.0)).child(export_view::side(t, c)));
    }
    let rows = t.columns.iter().enumerate().map(|(at, column)| field_row(t, at, column, c));
    let list = scrolled(col().key("fields-list").grow(1.0).min_h(0.0).px(space::STRIP_PAD).pb(space::STRIP_PAD)).children(rows).child(add_field(t, c));
    pane.child(list).child(scrolled(col().key("fields-foot-scroll").max_h(room * FOOT_SHARE)).child(foot(s, t)))
}
