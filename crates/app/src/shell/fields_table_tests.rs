
use super::State;
use crate::fields_table::table;


fn opened_pic() -> State {
    let mut s = crate::test_ref::pic_schematic();
    s.open_fields_table();
    s
}

fn name_variant(s: &mut State, action: crate::fields_table::VariantAction, text: &str) {
    s.fields_table_variant_begin(action);
    table(s).variants.entry.as_mut().unwrap().input = rune::TextEdit::new(text);
    s.fields_table_variant_commit();
}

#[test]
fn cell_edits_and_a_pasted_range_reach_only_their_cells_and_a_variant_leaves_the_default() {
    use crate::fields_table::VariantAction;
    let mut s = opened_pic();
    let value = table(&mut s).columns.iter().position(|column| column.name == "Value").expect("the table lists Value");
    let before = table(&mut s).rows[0].cells[value].clone();
    name_variant(&mut s, VariantAction::Add, "Assembly B");
    let mut tx = rune::Tx::default();
    s.fields_table_begin(0, value, Some("variant-value"), &mut tx);
    assert!(table(&mut s).cell.is_some(), "a variant is edited through the table");
    s.fields_table_commit(crate::fields_table::Step::Stay, &mut tx);
    assert!(table(&mut s).rows.iter().any(|r| r.cells[value] == "variant-value"), "the table shows the value of the variant");
    s.fields_table_choose_variant(crate::fields_table::DEFAULT_VARIANT);
    assert_eq!(table(&mut s).rows[0].cells[value], before, "the default is unchanged");
    s.fields_table_choose_variant("Assembly B");
    assert!(table(&mut s).rows.iter().any(|r| r.cells[value] == "variant-value"), "the variant keeps its value");
    s.fields_table_history(false);
    assert!(table(&mut s).rows.iter().all(|r| r.cells[value] != "variant-value"), "undo takes the value of the variant back");

    s.fields_table_choose_variant(crate::fields_table::DEFAULT_VARIANT);
    s.fields_table_apply_preset("Grouped By Value");
    let t = table(&mut s);
    let value = t.columns.iter().position(|column| column.name == "Value").unwrap();
    let group = t.rows.iter().position(|row| row.cells[0] == "C6, C7").expect("the demo groups C6 and C7");
    s.fields_table_expand(group, true);
    let values = |s: &mut State| -> Vec<(String, String)> { table(s).rows.iter().map(|row| (row.cells[0].clone(), row.cells[value].clone())).collect() };
    let before = values(&mut s);
    assert_eq!([&before[group + 1].0, &before[group + 2].0], ["C6", "C7"]);
    table(&mut s).active = (group + 1, value);
    s.fields_table_paste("33nF\r\n68nF\r\n");
    let after = values(&mut s);
    let of = |list: &[(String, String)], name: &str| list.iter().find(|(reference, _)| reference == name).map(|(_, value)| value.clone());
    assert_eq!([of(&after, "C6"), of(&after, "C7")], [Some("33nF".to_owned()), Some("68nF".to_owned())]);
    assert_eq!(of(&after, "C9"), of(&before, "C9"), "the cells past the pasted lines keep their value");
    s.fields_table_history(false);
    assert_eq!(values(&mut s), before, "one undo takes the whole paste back");
}
