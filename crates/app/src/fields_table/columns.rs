// Port of KiCad 10.0.8 eeschema/dialogs/dialog_symbol_fields_table.cpp (SetupAllColumnProperties, OnColMove, OnTableColSize, OnSidebarToggle): the width and the order of the columns, and the panel of the fields.

use std::collections::BTreeMap;

use kelvin_engine::settings::eeschema_settings::new_eeschema_settings;

use super::table;
use crate::dialogs::save_app_settings;
use crate::shell::State;

pub const LEAST_W: f32 = 48.0;
const MOST_W: f32 = 900.0;

pub type Widths = BTreeMap<String, i32>;

pub fn moved_to(widths: &[(usize, f32)], from: usize, travel: f32) -> usize {
    let Some(start) = widths.iter().position(|(at, _)| *at == from) else { return from };
    let mut left = travel.abs();
    let mut to = start;
    while let Some(next) = if travel > 0.0 { Some(to + 1).filter(|next| *next < widths.len()) } else { to.checked_sub(1) } {
        let width = widths[next].1;
        if left < width / 2.0 {
            break;
        }
        left -= width;
        to = next;
    }
    widths[to].0
}

impl State {
    pub fn fields_table_resize(&mut self, column: usize, width: Option<f32>) {
        let t = table(self);
        let Some(name) = t.columns.get(column).map(|c| c.name.clone()) else { return };
        match width {
            Some(width) => t.widths.insert(name, width.clamp(LEAST_W, MOST_W).round() as i32),
            None => t.widths.remove(&name),
        };
    }

    pub fn fields_table_keep_widths(&mut self) {
        self.ui.eeschema.field_editor_field_widths = table(self).widths.clone();
        save_app_settings(new_eeschema_settings, &self.ui.eeschema);
    }

    pub fn fields_table_move_column(&mut self, from: usize, to: usize) {
        let t = table(self);
        if from == to || from.max(to) >= t.columns.len() {
            return;
        }
        let column = t.columns.remove(from);
        t.columns.insert(to, column);
        t.active.1 = to;
        t.anchor = None;
        t.selected = None;
        self.fields_table_load();
    }

    pub fn fields_table_sidebar(&mut self) {
        let hidden = &mut self.ui.eeschema.field_editor_sidebar_collapsed;
        *hidden = !*hidden;
        save_app_settings(new_eeschema_settings, &self.ui.eeschema);
    }
}
