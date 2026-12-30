use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::pcb::export::archive::{untar, untgz, unzip};

const MATRIX: &str = "matrix/matrix";
const DEEPEST_FOLDER: usize = 8;

pub struct Package {
    files: HashMap<String, Vec<u8>>,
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
        let read: fn(&[u8]) -> Option<Vec<(String, Vec<u8>)>> = match name.rsplit_once('.')?.1 {
            "zip" => unzip,
            "tgz" | "gz" => untgz,
            "tar" => untar,
            _ => return None,
        };
        Package::from_entries(read(&fs::read(path).ok()?)?)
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
        Some(Package { files })
    }

    pub fn text(&self, path: &str) -> Option<String> {
        let path = path.to_lowercase();
        let bytes = match self.files.get(&path) {
            Some(bytes) => bytes.clone(),
            None => uncompress(self.files.get(&format!("{path}.z"))?)?,
        };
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

fn uncompress(bytes: &[u8]) -> Option<Vec<u8>> {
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
        if (bit + width as usize).div_ceil(8) > packed.len() {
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
