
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
fn cell_edits_a_pasted_range_and_the_cost_of_the_boards_reach_only_their_rows() {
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

    let supply = |number: &str, stock: u64| kelvin_engine::fab::parts_order::Supply { number: number.into(), mpn: String::new(), maker: String::new(), package: String::new(), stock, basic: true, prices: vec![(1, 0.5), (10, 0.25)] };
    let wanted = |number: &str| kelvin_engine::parts::jlc::Wanted::Number(kelvin_engine::parts::PartNumber::parse(number).unwrap());
    let call = |command: &str, args: serde_json::Value| kelvin_engine::core::Call { command: command.into(), args };
    let edits = serde_json::json!({ "edits": [{ "reference": "C6", "field": "LCSC", "value": "C11" }, { "reference": "C7", "field": "LCSC", "value": "C11" }, { "reference": "C9", "field": "LCSC", "value": "C22" }] });
    s.engine_apply_all(&[call("symbol.add_field", serde_json::json!({ "name": "LCSC" })), call("symbol.set_fields", edits)]).unwrap();
    assert!(s.fields_table_follow(), "a change made outside the table reaches it");
    for (number, stock) in [("C11", 9), ("C22", 100)] {
        s.workspace.supplies.learn(wanted(number), Some(supply(number, stock)), std::time::SystemTime::now());
    }
    s.workspace.supplies.boards = rune::TextEdit::new("5");
    let supplies = std::mem::take(&mut s.workspace.supplies);
    let cost = table(&mut s).cost(&supplies);
    assert_eq!((cost.total, cost.priced), (10.0 * 0.25 + 5.0 * 0.5, 2), "two of C11 on five boards reach the price of ten, one of C22 does not");

    table(&mut s).settings.insert("include_excluded_from_bom".into(), true.into());
    s.fields_table_load();
    let before = table(&mut s).lines();
    s.engine_apply_all(&[call("symbol.set_fields", serde_json::json!({ "edits": [{ "reference": "C9", "field": "${EXCLUDE_FROM_BOM}", "value": "1" }] }))]).unwrap();
    s.fields_table_follow();
    let t = table(&mut s);
    assert!(t.rows.iter().any(|row| row.cells[0] == "C9"), "the row stays in sight");
    assert_eq!((t.lines().out, t.lines().all, t.cost(&supplies).total), (before.out + 1, before.all - 1, 2.5), "a symbol that the export leaves out is not counted and costs nothing");

    let found = |s: &mut State, words: &str| -> Vec<String> {
        table(s).find = rune::TextEdit::new(words);
        s.fields_table_find();
        table(s).rows.iter().filter(|row| row.place != crate::fields_table::Place::Child).map(|row| row.cells[0].clone()).collect()
    };
    assert_eq!(found(&mut s, "bat43"), ["D2-D7, D11"], "a value is found without its case");
    assert_eq!(found(&mut s, "d4"), ["D2-D7, D11"], "a reference inside a range is found");
    assert_eq!(found(&mut s, "led green"), ["D9"], "every word has to be there, in any field");
    assert_eq!(found(&mut s, "c22"), ["C9"], "a field without a column is found");
}
