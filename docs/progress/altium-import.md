# Altium import: nets, libraries, parameters, 1 January

Branch `altium-import-fixes`. Checked with one real binary Altium project (one sheet, 58 symbols, one board) and small ASCII sheets.

## Done

- A junction between two collinear wires keeps its pin connected. `LibSymbol::sort_items` returns where each item went, and `append_symbol` uses it for the pins. All importers that call `append_symbol` share this.
- The root sheet is named `<project>.kicad_sch`, so `pcb drc --schematic-parity` runs (docs/deviations.md has the one exception).
- Opening a `.SchDoc` imports the project that lists it, or the board beside it. If the project cannot be imported, the named sheet is imported alone, with a note.
- Symbols link to a native `<project>-altium-import.kicad_sym`. Footprint fields take the ID of the board's footprint, or of a library in the project's table.
- `.PrjPcb` parameters and sheet parameters become text variables. The sheet's value wins.
- Power symbols are numbered. Other references do not change.
- ERC and DRC open symbol and footprint library files of other tools.

The steps after KiCad's own import are in `core/import_altium_finish.rs`. They run only from `import_any`, on the staged files. `project.import` stays KiCad's.

## Open

Each item was reproduced on this branch with a debug build on Windows, unless it says otherwise.

Older than this branch:

1. A source path that starts with `..` loses the schematic. `kelvin import ../x/A.PrjPcb --to <folder>/P.kicad_pro` exits 0 with a board only, and the note says that no schematic was found. An absolute path works. `absolute_document_path` (`import/altium/project_files.rs`) calls `normalize` on a relative path, which drops the leading `..`. Making the input absolute at the top of `import_any` should fix it (not tried).
2. A two-unit part on a sheet that is used twice gets wrong instance data: the symbol shows `U1_Sub` unit 1 and has one instance, `U1_Sub400` unit 2, in place of two.
3. A sheet symbol whose `.SchDoc` is missing gives the note that its file name "is undefined", although the name is known. The root sheet keeps the name of the missing file.
4. A `.PrjPcb` whose board cannot be read gives two notes: the board's error, and "No board was found beside the input".
5. `import` of a `.PrjPcb` into a folder with a malformed `sym-lib-table` or `fp-lib-table` is refused with `syntax error: NoRootList at byte 0`, which names no file. Adding the name in `project_table` (`core/project_import.rs`) covers every caller.
6. DRC does not open footprint libraries that are folders of another tool (gEDA).

Left by this branch:

7. A `.PrjPcb` in Windows-1252 gives wrong characters in the parameters (`Jürgen Müller` becomes `J黵gen M黮ler`), because `decode_ini_bytes` reads each file that is not UTF-8 as GB18030.
8. Rows of the target folder's `fp-lib-table` with `${KIPRJMOD}` are not searched for footprints, because the import runs in a stage folder. The fields stay without a library, with a note.
9. A `.PcbDoc` whose schematic is left out gets no project parameters.
10. A malformed library table in the target folder can make a `.SchDoc` import fall back from the project to the named sheet. The note gives the error.
11. The note for an unmapped layer kind says that the drawings are on a user layer. By reading, this is wrong for a disabled mechanical layer and for layers past User.45.
12. When a second sheet has the project's name, no note says that the root sheet kept its own name.

Board variables such as `${PCB_FILE_NAME_NO_PATH}` are not project parameters and stay unresolved.

## Not run

The KiCad corpus was not on the machine, so `roundtrip`, `oracle` and the corpus tests did not run. The ported functions that changed are `sort_items`, `append_symbol`, `import_schematic`, and the library lookups of ERC and DRC. The app's own screens, macOS, Linux and a real Altium project with several sheets were not tried.
