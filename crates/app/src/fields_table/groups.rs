// Port of KiCad 10.0.8 eeschema/fields_data_model.cpp (ExpandRow, CollapseRow, ExpandCollapseRow, IsExpanderColumn, CollapseForSort, ExpandAfterSort): the rows of the table with the symbols of each open group below it.

use serde_json::Value;

use super::{FieldsTable, table};
use crate::shell::State;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Member {
    pub id: String,
    pub reference: String,
    pub sheet: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Single,
    Collapsed,
    Expanded,
    Child,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub cells: Vec<String>,
    pub resolved: Vec<String>,
    pub inherited: Vec<bool>,
    pub overridden: Vec<bool>,
    pub populated: usize,
    pub members: Vec<Member>,
    pub place: Place,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub row: Row,
    pub children: Vec<Row>,
}

fn row_of(answer: &Value, place: Place) -> Row {
    let texts = |key: &str| answer[key].as_array().into_iter().flatten().map(|cell| cell.as_str().unwrap_or_default().to_owned()).collect();
    let flags = |key: &str| answer[key].as_array().into_iter().flatten().map(|flag| flag.as_bool().unwrap_or(false)).collect();
    let member = |symbol: &Value| {
        let text = |key: &str| symbol[key].as_str().unwrap_or_default().to_owned();
        Member { id: text("id"), reference: text("reference"), sheet: text("sheet") }
    };
    Row {
        cells: texts("cells"),
        resolved: texts("resolved"),
        inherited: flags("inherited"),
        overridden: flags("overridden"),
        populated: answer["populated"].as_u64().unwrap_or(0) as usize,
        members: answer["symbols"].as_array().into_iter().flatten().map(member).collect(),
        place,
    }
}

pub fn read(answer: &Value) -> Vec<Group> {
    let group = |row: &Value| {
        let children: Vec<Row> = row["children"].as_array().into_iter().flatten().map(|child| row_of(child, Place::Child)).collect();
        Group { row: row_of(row, if children.is_empty() { Place::Single } else { Place::Collapsed }), children }
    };
    answer["rows"].as_array().into_iter().flatten().map(group).collect()
}

impl Row {
    pub fn group(&self) -> bool {
        matches!(self.place, Place::Collapsed | Place::Expanded)
    }
}

impl FieldsTable {
    pub fn lay_out_rows(&mut self) {
        let mut rows = Vec::new();
        for group in &self.groups {
            let open = !group.children.is_empty() && group.row.members.iter().any(|member| self.open.contains(member));
            rows.push(Row { place: if open { Place::Expanded } else { group.row.place }, ..group.row.clone() });
            if open {
                rows.extend(group.children.iter().cloned());
            }
        }
        self.rows = rows;
    }

    pub fn has_groups(&self) -> bool {
        self.groups.iter().any(|group| !group.children.is_empty())
    }

    pub fn all_expanded(&self) -> bool {
        self.rows.iter().all(|row| row.place != Place::Collapsed)
    }

    pub fn row_of(&self, member: &Member, child: bool) -> Option<usize> {
        let held = |row: &Row| row.members.contains(member);
        let exact = self.rows.iter().position(|row| (row.place == Place::Child) == child && held(row));
        exact.or_else(|| self.rows.iter().position(held))
    }
}

impl State {
    pub fn fields_table_expand(&mut self, row: usize, open: bool) {
        let t = table(self);
        let Some(found) = t.rows.get(row).filter(|found| found.place == if open { Place::Collapsed } else { Place::Expanded }) else { return };
        let members = found.members.clone();
        if open {
            t.open.extend(members);
        } else {
            t.open.retain(|member| !members.contains(member));
        }
        t.anchor = None;
        t.active.0 = row;
        t.lay_out_rows();
    }

    pub fn fields_table_expand_all(&mut self) {
        let t = table(self);
        let member = t.rows.get(t.active.0).and_then(|row| row.members.first()).cloned();
        if t.all_expanded() {
            t.open.clear();
        } else {
            t.open.extend(t.groups.iter().filter(|group| !group.children.is_empty()).flat_map(|group| group.row.members.iter().cloned()));
        }
        t.anchor = None;
        t.lay_out_rows();
        t.active.0 = member.and_then(|member| t.row_of(&member, false)).unwrap_or(0);
    }
}
