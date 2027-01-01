use std::fs;
use std::path::{Path, PathBuf};

use super::import_any::import_any;

const HEADER: &str = "|HEADER=Protel for Windows - Schematic Capture Ascii File Version 5.0\r\n";
const TWO: [&str; 15] = [
    "RECORD=31|SHEETSTYLE=5",
    "RECORD=1|LIBREFERENCE=RES 1/4W|PARTCOUNT=2|DISPLAYMODECOUNT=1|INDEXINSHEET=-1|OWNERPARTID=-1|LOCATION.X=300|LOCATION.Y=480|CURRENTPARTID=1|SOURCELIBRARYNAME=Parts.SchLib|UNIQUEID=AAAAAAAA",
    "RECORD=2|OWNERINDEX=1|OWNERPARTID=1|FORMALTYPE=1|ELECTRICAL=4|PINCONGLOMERATE=33|PINLENGTH=20|LOCATION.X=300|LOCATION.Y=480|NAME=2|DESIGNATOR=2",
    "RECORD=14|OWNERINDEX=1|OWNERPARTID=1|LOCATION.X=290|LOCATION.Y=460|CORNER.X=310|CORNER.Y=480|ISSOLID=F|LINEWIDTH=1",
    "RECORD=34|OWNERINDEX=1|OWNERPARTID=-1|LOCATION.X=300|LOCATION.Y=450|TEXT=R1|NAME=Designator",
    "RECORD=44|OWNERINDEX=1",
    "RECORD=45|OWNERINDEX=5|MODELNAME=r0805|MODELTYPE=PCBLIB|ISCURRENT=T",
    "RECORD=17|OWNERPARTID=-1|STYLE=2|LOCATION.X=200|LOCATION.Y=500|ORIENTATION=1|TEXT=+5|SHOWNETNAME=T",
    "RECORD=17|OWNERPARTID=-1|STYLE=4|LOCATION.X=400|LOCATION.Y=700|ORIENTATION=3|TEXT=GND|SHOWNETNAME=T",
    "RECORD=4|OWNERPARTID=-1|LOCATION.X=100|LOCATION.Y=700|TEXT==PROJ_Title",
    "RECORD=27|OWNERPARTID=-1|LINEWIDTH=1|LOCATIONCOUNT=2|X1=100|Y1=500|X2=200|Y2=500",
    "RECORD=27|OWNERPARTID=-1|LINEWIDTH=1|LOCATIONCOUNT=2|X1=200|Y1=500|X2=300|Y2=500",
    "RECORD=27|OWNERPARTID=-1|LINEWIDTH=1|LOCATIONCOUNT=2|X1=300|Y1=500|X2=400|Y2=500",
    "RECORD=29|OWNERPARTID=-1|LOCATION.X=200|LOCATION.Y=500",
    "RECORD=29|OWNERPARTID=-1|LOCATION.X=300|LOCATION.Y=500",
];

fn sheet(records: &[&str]) -> String {
    records.iter().fold(HEADER.to_owned(), |text, record| text + "|" + record + "\r\n")
}

fn design(name: &str) -> PathBuf {
    let folder = crate::test_ref::scratch(&format!("altium-import-{name}"));
    fs::write(folder.join("Two.SchDoc"), sheet(&TWO)).expect("the sheet is written");
    folder
}

fn run(input: &Path, project: &str) -> (PathBuf, Vec<String>) {
    let out = crate::test_ref::scratch("altium-import-out");
    let result = import_any(input, &out.join(project), None, false, false).expect("the import works");
    let notes = result["notes"].as_array().expect("notes").iter().filter_map(|note| note.as_str().map(str::to_owned)).collect();
    (out, notes)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("the file is read")
}

#[test]
fn an_altium_design_keeps_its_nets_links_and_parameters_through_import() {
    let cases: &[(&str, fn())] = &[("a_power_port_and_a_pin_on_junctions_of_collinear_wires_stay_connected", || {
        let (out, _) = run(&design("junctions").join("Two.SchDoc"), "P");
        let text = read(&out.join("P.kicad_sch"));
        assert_eq!((text.matches("\t(junction").count(), text.matches("\t(wire").count()), (2, 3));
    })];
    crate::test_ref::run_cases(cases);
}
