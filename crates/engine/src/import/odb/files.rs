use std::cell::Cell;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::pcb::export::archive::{gunzip, untar, unzip};
use crate::project::zip;

const MATRIX: &str = "matrix/matrix";
const DEEPEST_FOLDER: usize = 8;
pub const MOST_BYTES: usize = 1 << 30;

pub struct Package {
    files: HashMap<String, Vec<u8>>,
    too_large: Cell<bool>,
}

impl Package {
    pub fn open(path: &Path) -> Option<Package> {
        let name = path.file_name()?.to_string_lossy().to_lowercase();
        if name == "matrix" || name == "matrix.z" {
            let folder = path.parent().filter(|folder| folder.file_name().is_some_and(|name| name.eq_ignore_ascii_case("matrix")))?;
            let root = folder.parent()?;
            let mut files = Vec::new();
            for part in ["matrix", "misc", "steps", "symbols"] {
                read_folder(&root.join(part), part, 0, &mut files);
            }
            return Package::from_entries(files);
        }
        let (_, ending) = name.rsplit_once('.').filter(|(_, ending)| ["zip", "tgz", "gz", "tar"].contains(ending))?;
        let bytes = fs::read(path).ok()?;
        match ending {
            "zip" => {
                let entries = zip::entries(&bytes).ok()?;
                if entries.iter().map(|entry| entry.size).fold(0, u64::saturating_add) > MOST_BYTES as u64 {
                    let package = Package::from_entries(entries.into_iter().map(|entry| (entry.name, Vec::new())).collect())?;
                    return Some(Package { too_large: Cell::new(true), ..package });
                }
                Package::from_entries(unzip(&bytes)?)
            }
            "tar" => Package::from_entries(untar(&bytes)?),
            _ => {
                let tar = gunzip(&bytes, MOST_BYTES)?;
                if tar.len() > MOST_BYTES {
                    return Some(Package { files: HashMap::new(), too_large: Cell::new(true) });
                }
                Package::from_entries(untar(&tar)?)
            }
        }
    }

    pub fn too_large(&self) -> bool {
        self.too_large.get()
    }

    pub fn from_entries(entries: Vec<(String, Vec<u8>)>) -> Option<Package> {
        let mut files: HashMap<String, Vec<u8>> = entries.into_iter().map(|(name, data)| (name.replace('\\', "/").trim_start_matches("./").to_lowercase(), data)).collect();
        let root = files
            .keys()
            .filter_map(|name| name.strip_suffix(".z").unwrap_or(name).strip_suffix(MATRIX))
            .filter(|root| root.is_empty() || root.ends_with('/'))
            .min_by_key(|root| root.len())?
            .to_owned();
        if !root.is_empty() {
            files = files.into_iter().filter_map(|(name, data)| Some((name.strip_prefix(&root)?.to_owned(), data))).collect();
        }
        Some(Package { files, too_large: Cell::new(false) })
    }

    pub fn text(&self, path: &str) -> Option<String> {
        let path = path.to_lowercase();
        let bytes = match self.files.get(&path) {
            Some(bytes) => bytes.clone(),
            None => uncompress(self.files.get(&format!("{path}.z"))?, MOST_BYTES)?,
        };
        if bytes.len() > MOST_BYTES {
            self.too_large.set(true);
            return None;
        }
        Some(String::from_utf8(bytes).unwrap_or_else(|error| error.into_bytes().into_iter().map(char::from).collect()))
    }
}

fn read_folder(folder: &Path, name: &str, depth: usize, files: &mut Vec<(String, Vec<u8>)>) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let inner = format!("{name}/{}", entry.file_name().to_string_lossy());
        if kind.is_dir() && depth < DEEPEST_FOLDER {
            read_folder(&entry.path(), &inner, depth + 1, files);
        } else if kind.is_file()
            && let Ok(data) = fs::read(entry.path())
        {
            files.push((inner, data));
        }
    }
}

fn uncompress(bytes: &[u8], most: usize) -> Option<Vec<u8>> {
    const CLEAR: usize = 256;
    let [0x1f, 0x9d, flags, packed @ ..] = bytes else { return None };
    let (widest, clears) = (u32::from(flags & 0x1f), flags & 0x80 != 0);
    if !(9..=16).contains(&widest) {
        return None;
    }
    let first_free = if clears { 257 } else { 256 };
    let mut table: Vec<(usize, u8)> = (0..first_free).map(|code| (usize::MAX, code as u8)).collect();
    let mut out: Vec<u8> = Vec::new();
    let mut previous: Option<usize> = None;
    let mut first = 0u8;
    let (mut width, mut bit, mut block) = (9u32, 0usize, 0usize);
    loop {
        if out.len() > most || (bit + width as usize).div_ceil(8) > packed.len() {
            return Some(out);
        }
        let mut code = (0..width as usize).fold(0usize, |code, at| code | usize::from(packed[(bit + at) / 8] >> ((bit + at) % 8) & 1) << at);
        bit += width as usize;
        let aligned = |bit: usize, block: usize, width: u32| block + (bit - block).next_multiple_of(8 * width as usize);
        if clears && code == CLEAR {
            bit = aligned(bit, block, width);
            block = bit;
            table.truncate(first_free);
            width = 9;
            previous = None;
            continue;
        }
        let known = table.len();
        let start = out.len();
        if let Some(last) = previous {
            if code > known {
                return None;
            }
            if code == known {
                out.push(first);
                code = last;
            }
        } else if code >= 256 {
            return None;
        }
        let whole = if start == out.len() { code } else { known };
        while code != usize::MAX {
            let (before, byte) = table[code];
            out.push(byte);
            first = byte;
            code = before;
        }
        out[start..].reverse();
        if let Some(last) = previous
            && known < 1 << widest
        {
            table.push((last, first));
        }
        previous = Some(whole);
        if table.len() >= 1 << width && width < widest {
            bit = aligned(bit, block, width);
            block = bit;
            width += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_keeps_the_empty_areas_of_its_copper_and_stops_unpacking_at_the_limit() {
        let square = |from: i32, to: i32, kind: char| format!("OB {from} {from} {kind}\nOS {from} {to}\nOS {to} {to}\nOS {to} {from}\nOS {from} {from}\nOE\n");
        let matrix = "STEP {\n COL=1\n NAME=PCB\n}\nLAYER {\n ROW=1\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=TOP\n POLARITY=POSITIVE\n}\nLAYER {\n ROW=2\n CONTEXT=BOARD\n TYPE=SIGNAL\n NAME=BOT\n POLARITY=POSITIVE\n}\n";
        let copper = format!("UNITS=MM\nS P 0\n{}{}SE\n", square(0, 20, 'I'), square(5, 9, 'H'));
        let tar = crate::pcb::export::archive::tgz(&[("job/matrix/matrix", matrix.as_bytes()), ("job/steps/pcb/layers/top/features", copper.as_bytes())], 0);
        let file = crate::test_ref::scratch("odb-empty-area").join("job.tgz");
        fs::write(&file, tar).unwrap();
        let board = super::super::load_board(&file, &mut Default::default()).unwrap();
        let _ = fs::remove_dir_all(file.parent().unwrap());
        let spans: Vec<i32> = board.zones[0].outline.iter().map(|chain| chain.points.iter().map(|at| at.x).max().unwrap() - chain.points.iter().map(|at| at.x).min().unwrap()).collect();
        assert_eq!(spans, [20_000_000, 4_000_000]);

        let codes = std::iter::once(97u32).chain(257..512).chain(std::iter::repeat_n(511, 8_000));
        let bits: Vec<bool> = codes.flat_map(|code| (0..9).map(move |bit| code >> bit & 1 == 1)).collect();
        let packed: Vec<u8> = [0x1f, 0x9d, 0x89].into_iter().chain(bits.chunks(8).map(|byte| byte.iter().rev().fold(0, |byte, &bit| byte << 1 | u8::from(bit)))).collect();
        assert!(uncompress(&packed, usize::MAX).unwrap().len() > 2_000_000);
        assert!((10_001..11_000).contains(&uncompress(&packed, 10_000).unwrap().len()));
    }
}
