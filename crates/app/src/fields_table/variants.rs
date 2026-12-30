// Port of KiCad 10.0.8 eeschema/dialogs/dialog_symbol_fields_table.cpp (onAddVariant, onDeleteVariant, onRenameVariant, onCopyVariant, onEditVariantDescription, syncVariantSelection): the variant strip of the table in Kelvin's look, a choice with Add, Rename, Copy, Description and Delete.

use crate::shell::chrome::Cut;
use kelvin_engine::core::Call;
use rune::{Cursor, El, Key, TextEdit, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Menu, MenuItem, TextInput};
use serde_json::{Map, Value, json};

use super::{FieldsTable, table};
use crate::shell::State;
use crate::shell::chrome::choice_mark;
use crate::theme::{Colors, radius, space, text as ty};

pub const DEFAULT: &str = "< Default >";
pub(super) const CHOICE_W: f32 = 240.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Add,
    Rename,
    Copy,
    Description,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Action::Add => "New variant name",
            Action::Rename => "New name of the variant",
            Action::Copy => "Name of the copy",
            Action::Description => "Description of the variant",
        }
    }

    fn command(self) -> &'static str {
        match self {
            Action::Add => "variant.add",
            Action::Rename => "variant.rename",
            Action::Copy => "variant.copy",
            Action::Description => "variant.set_description",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub action: Action,
    pub input: TextEdit,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Variants {
    pub names: Vec<String>,
    pub descriptions: Map<String, Value>,
    pub current: String,
    pub menu: bool,
    pub entry: Option<Entry>,
}

impl Variants {
    fn labels(&self) -> Vec<&str> {
        std::iter::once(DEFAULT).chain(self.names.iter().map(String::as_str)).collect()
    }

    fn current_label(&self) -> &str {
        if self.current.is_empty() { DEFAULT } else { &self.current }
    }

    pub fn shown_name(&self) -> &str {
        self.current_label()
    }

    pub fn is_default(&self) -> bool {
        self.current.is_empty()
    }
}

pub fn choice(s: &State, t: &FieldsTable, named: bool, layer: &mut Vec<El>) -> El {
    let c = &s.theme.c;
    let v = &t.variants;
    let pick = |label: &str| {
        let name = label.to_owned();
        MenuItem::new(label).checked(label == v.current_label()).on_select(move |s: &mut State| {
            table(s).variants.menu = false;
            s.fields_table_choose_variant(&name);
        })
    };
    let item = |label: &str, disabled: bool, action: Option<Action>| {
        MenuItem::new(label).disabled(disabled).danger(action.is_none()).on_select(move |s: &mut State| {
            table(s).variants.menu = false;
            match action {
                Some(action) => s.fields_table_variant_begin(action),
                None => s.fields_table_variant_delete(),
            }
        })
    };
    let default = v.is_default();
    let trigger = row().key("fields-variant")
        .h(space::ICON_BUTTON)
        .max_w(CHOICE_W)
        .px(space::ROW_PAD)
        .gap(space::STRIP_PAD)
        .items_center()
        .radius(radius::BUTTON)
        .fill(if v.menu { c.active } else { c.hover })
        .hover(c.hover)
        .press(c.pressed)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .role("button")
        .expanded(v.menu)
        .label(format!("Variant: {}", v.current_label()))
        .help("The variant that the table shows and edits")
        .on_press(|s: &mut State| table(s).variants.menu ^= true)
        .children(named.then(|| text("Variant").font(ty::LABEL).color(c.ink_muted)))
        .child(Cut::Tail.text(v.current_label()).font(ty::LABEL_STRONG).color(c.ink).min_w(0.0))
        .child(choice_mark(c, v.menu));
    let menu = v.labels().into_iter().fold(Menu::new("fields-variants"), |menu, label| menu.item(pick(label)));
    menu.separator()
        .item(item("Add variant\u{2026}", false, Some(Action::Add)))
        .item(item("Rename\u{2026}", default, Some(Action::Rename)))
        .item(item("Copy\u{2026}", default, Some(Action::Copy)))
        .item(item("Description\u{2026}", default, Some(Action::Description)))
        .item(item("Delete", default, None))
        .trigger(trigger)
        .open(v.menu)
        .on_close(|s: &mut State| table(s).variants.menu = false)
        .build(&t.kit, layer)
}

pub fn naming(t: &FieldsTable, c: &Colors) -> Option<El> {
    let k = &t.kit;
    let entry = t.variants.entry.as_ref()?;
    let input = TextInput::new(&entry.input)
        .width(None)
        .label(entry.action.label())
        .placeholder(entry.action.label())
        .text_style(ty::LABEL)
        .height(28.0)
        .invalid(entry.error.is_some())
        .on_edit(|s: &mut State| &mut table(s).variants.entry.as_mut().expect("a variant is being named").input)
        .on_change(|s: &mut State, _| {
            if let Some(entry) = table(s).variants.entry.as_mut() {
                entry.error = None;
            }
        })
        .on_submit(|s: &mut State, _| s.fields_table_variant_commit())
        .on_key(|s: &mut State, ev: &rune::KeyEvent, _| {
            let cancel = ev.key == Key::Escape;
            if cancel {
                s.fields_table_variant_cancel();
            }
            cancel
        })
        .build(k)
        .key("fields-variant-name")
        .autofocus();
    let empty = entry.input.text.trim().is_empty() && entry.action != Action::Description;
    let ok = Button::new("Save").control_size(ControlSize::Regular).disabled(empty).on_press(|s: &mut State| s.fields_table_variant_commit()).build(k).key("fields-variant-ok");
    let cancel = Button::new("Cancel").variant(ButtonVariant::Neutral).control_size(ControlSize::Regular).on_press(|s: &mut State| s.fields_table_variant_cancel()).build(k).key("fields-variant-cancel");
    let error = entry.error.as_ref().map(|message| Cut::Tail.text(message).font(ty::LABEL).color(c.error).min_w(0.0).shrink());
    Some(row().grow(1.0).gap(space::BUTTON_GAP).items_center().child(text(entry.action.label()).font(ty::LABEL).color(c.ink_muted)).child(input.grow(1.0).min_w(0.0)).children(error).child(cancel).child(ok))
}

impl State {
    pub(super) fn fields_table_load_variants(&mut self) {
        let Some(result) = self.engine.as_ref().and_then(|engine| engine.query("variants", &json!({})).ok()) else { return };
        let list = &result["schematic"];
        let v = &mut table(self).variants;
        v.names = list["names"].as_array().into_iter().flatten().filter_map(|name| name.as_str().map(str::to_owned)).collect();
        v.descriptions = list["descriptions"].as_object().cloned().unwrap_or_default();
        v.current = list["current"].as_str().unwrap_or_default().to_owned();
    }

    pub fn fields_table_choose_variant(&mut self, label: &str) {
        let name = if label == DEFAULT { "" } else { label };
        let v = &mut table(self).variants;
        v.menu = false;
        if v.current == name {
            return;
        }
        match self.engine_apply(Call { command: "variant.set_current".into(), args: json!({ "editor": "schematic", "name": name }) }) {
            Ok(_) => {
                self.fields_table_load_variants();
                self.fields_table_load();
                if name.is_empty() {
                    self.close_versions();
                } else {
                    self.show_versions(name.to_owned());
                }
                table(self).say(format!("The table shows the variant {}.", if name.is_empty() { DEFAULT } else { name }), false);
            }
            Err(error) => table(self).refuse(error),
        }
    }

    pub fn fields_table_variant_begin(&mut self, action: Action) {
        let v = &mut table(self).variants;
        let text = match action {
            Action::Add => String::new(),
            Action::Rename => v.current.clone(),
            Action::Copy => format!("{}_copy", v.current),
            Action::Description => v.descriptions.get(&v.current).and_then(Value::as_str).unwrap_or_default().to_owned(),
        };
        let input = crate::cells::selected_edit(text);
        v.entry = Some(Entry { action, input, error: None });
    }

    pub fn fields_table_variant_cancel(&mut self) {
        table(self).variants.entry = None;
    }

    pub fn fields_table_variant_commit(&mut self) {
        let v = &table(self).variants;
        let Some(entry) = v.entry.as_ref() else { return };
        let typed = entry.input.text.trim().to_owned();
        let args = match entry.action {
            Action::Add => json!({ "editor": "schematic", "name": typed }),
            Action::Rename | Action::Copy => json!({ "editor": "schematic", "name": v.current, "new_name": typed }),
            Action::Description => json!({ "editor": "schematic", "name": v.current, "description": typed }),
        };
        let action = entry.action;
        match self.engine_apply(Call { command: action.command().into(), args }) {
            Ok(_) => {
                table(self).variants.entry = None;
                self.fields_table_load_variants();
                self.fields_table_load();
                let done = match action {
                    Action::Add => format!("Variant {typed} added."),
                    Action::Rename => format!("Variant renamed to {typed}."),
                    Action::Copy => format!("Variant copied to {typed}."),
                    Action::Description => "Description saved.".to_owned(),
                };
                table(self).say(done, true);
            }
            Err(error) => {
                if let Some(entry) = table(self).variants.entry.as_mut() {
                    entry.error = Some(error);
                }
            }
        }
    }

    pub fn fields_table_variant_delete(&mut self) {
        let name = table(self).variants.current.clone();
        if name.is_empty() {
            return;
        }
        match self.engine_apply(Call { command: "variant.delete".into(), args: json!({ "editor": "schematic", "name": name }) }) {
            Ok(_) => {
                self.fields_table_load_variants();
                self.fields_table_load();
                table(self).say(format!("Variant {name} deleted."), true);
            }
            Err(error) => table(self).refuse(error),
        }
    }
}
