//! What Finder keeps about a folder's window, written directly: the `.DS_Store` of a macOS disk image
//! (its size, the background picture and where each icon sits) and the alias record that names the
//! picture. Writing the files ourselves needs no Finder, so a build lays the window out on a CI
//! server or over SSH exactly as on a desk, and never falls back to Finder's big default window.

/// Seconds from 1904-01-01, the classic Mac epoch, to 1970-01-01.
const MAC_EPOCH: u64 = 2_082_844_800;

/// The background picture on the mounted volume, as the alias names it.
pub struct Picture<'a> {
    pub volume: &'a str,
    /// The hidden folder at the root of the volume and the file in it.
    pub folder: &'a str,
    pub file: &'a str,
    /// Their file system numbers, and when the volume and the file were made (Unix seconds).
    pub folder_id: u32,
    pub file_id: u32,
    pub volume_created: u64,
    pub file_created: u64,
}

/// A version 2 Carbon alias record pointing at the background picture.
pub fn alias(picture: &Picture) -> Vec<u8> {
    let Picture { volume, folder, file, .. } = *picture;
    let mut out = vec![0; 4]; // application info
    out.extend([0, 0]); // the record's length, filled in last
    out.extend(2u16.to_be_bytes()); // version
    out.extend(0u16.to_be_bytes()); // a file, not a folder
    pascal(&mut out, volume, 28);
    out.extend(mac_time(picture.volume_created).to_be_bytes());
    out.extend(*b"H+");
    out.extend(0u16.to_be_bytes()); // a fixed disk
    out.extend(picture.folder_id.to_be_bytes());
    pascal(&mut out, file, 64);
    out.extend(picture.file_id.to_be_bytes());
    out.extend(mac_time(picture.file_created).to_be_bytes());
    out.extend([0; 8]); // creator and type codes
    out.extend([0xff; 4]); // levels from and to: unknown
    out.extend([0; 4 + 2 + 10]); // volume attributes, file system id, reserved

    tag(&mut out, 0, folder.as_bytes());
    tag(&mut out, 16, &(u64::from(mac_time(picture.volume_created)) << 16).to_be_bytes());
    tag(&mut out, 17, &(u64::from(mac_time(picture.file_created)) << 16).to_be_bytes());
    tag(&mut out, 1, &picture.folder_id.to_be_bytes());
    tag(&mut out, 2, format!("{volume}:{folder}:\0{file}").as_bytes());
    tag(&mut out, 14, &counted_utf16(file));
    tag(&mut out, 15, &counted_utf16(volume));
    tag(&mut out, 18, format!("/{folder}/{file}").as_bytes());
    tag(&mut out, 19, format!("/Volumes/{volume}").as_bytes());
    out.extend([0xff, 0xff, 0, 0]);
    let length = u16::try_from(out.len()).unwrap_or(u16::MAX);
    out[4..6].copy_from_slice(&length.to_be_bytes());
    out
}

fn mac_time(unix: u64) -> u32 {
    u32::try_from(unix.saturating_add(MAC_EPOCH)).unwrap_or(u32::MAX)
}

/// A length byte and the text, padded with zeros to `width` bytes; a longer text is cut (the full
/// name is in the Unicode tags).
fn pascal(out: &mut Vec<u8>, text: &str, width: usize) {
    let bytes = &text.as_bytes()[..text.len().min(width - 1)];
    out.push(bytes.len() as u8);
    out.extend_from_slice(bytes);
    out.resize(out.len() + width - 1 - bytes.len(), 0);
}

fn counted_utf16(text: &str) -> Vec<u8> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut out = (units.len() as u16).to_be_bytes().to_vec();
    out.extend(units.iter().flat_map(|unit| unit.to_be_bytes()));
    out
}

fn tag(out: &mut Vec<u8>, tag: u16, value: &[u8]) {
    out.extend(tag.to_be_bytes());
    out.extend((value.len() as u16).to_be_bytes());
    out.extend_from_slice(value);
    if value.len() % 2 == 1 {
        out.push(0);
    }
}

/// One thing Finder remembers about one item of the folder.
pub enum Record<'a> {
    /// Where the item's icon sits: its centre, from the window's top left.
    Position { name: &'a str, x: u32, y: u32 },
    /// The window itself (`bwsp`), as a binary property list.
    Window(Vec<u8>),
    /// The icon view (`icvp`), as a binary property list.
    IconView(Vec<u8>),
}

impl Record<'_> {
    fn name(&self) -> &str {
        match self {
            Record::Position { name, .. } => name,
            Record::Window(_) | Record::IconView(_) => ".",
        }
    }

    fn code(&self) -> &'static [u8; 4] {
        match self {
            Record::Position { .. } => b"Iloc",
            Record::Window(_) => b"bwsp",
            Record::IconView(_) => b"icvp",
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        let units: Vec<u16> = self.name().encode_utf16().collect();
        out.extend((units.len() as u32).to_be_bytes());
        out.extend(units.iter().flat_map(|unit| unit.to_be_bytes()));
        out.extend(self.code());
        out.extend(*b"blob");
        let value = match self {
            Record::Position { x, y, .. } => [x.to_be_bytes(), y.to_be_bytes(), [0xff; 4], [0xff, 0xff, 0, 0]].concat(),
            Record::Window(plist) | Record::IconView(plist) => plist.clone(),
        };
        out.extend((value.len() as u32).to_be_bytes());
        out.extend(value);
    }
}

/// Where the blocks of the store sit, counted from the file's fifth byte.
const INFO_AT: usize = 2048;
const TREE_AT: usize = 32;
const LEAF_AT: usize = 4096;
/// The size of the one leaf, a page of the tree. A folder of a few items fits many times over.
const PAGE: usize = 4096;

/// A `.DS_Store` holding `records`: Finder's "buddy allocator" file with a tree of one leaf.
/// None when the records don't fit in that leaf.
pub fn ds_store(mut records: Vec<Record>) -> Option<Vec<u8>> {
    // Finder searches the tree, so the records are in its order: by name without case, then by kind.
    records.sort_by(|a, b| (a.name().to_lowercase(), a.code()).cmp(&(b.name().to_lowercase(), b.code())));
    let mut leaf = Vec::new();
    leaf.extend(0u32.to_be_bytes()); // no child pages
    leaf.extend((records.len() as u32).to_be_bytes());
    records.iter().for_each(|record| record.write(&mut leaf));
    if leaf.len() > PAGE {
        return None;
    }

    let mut file = vec![0; 4 + LEAF_AT + PAGE];
    let mut put = |at: usize, bytes: &[u8]| file[at..at + bytes.len()].copy_from_slice(bytes);
    let words = |values: &[u32]| values.iter().flat_map(|value| value.to_be_bytes()).collect::<Vec<u8>>();

    put(0, &words(&[1]));
    put(4, b"Bud1");
    put(8, &words(&[INFO_AT as u32, INFO_AT as u32, INFO_AT as u32]));

    // The allocator's own block: where each block is (its address with the size as a power of two
    // in the low bits), the one name it knows, and what is free.
    let mut info = words(&[3, 0, INFO_AT as u32 | 11, TREE_AT as u32 | 5, LEAF_AT as u32 | 12]);
    info.resize(8 + 256 * 4, 0);
    info.extend(words(&[1]));
    info.push(4);
    info.extend(*b"DSDB");
    info.extend(words(&[1]));
    for width in 0..32u32 {
        // Of the 2 GB the file may grow to, one block of each of these sizes is left.
        if (6..=10).contains(&width) || (13..=30).contains(&width) {
            info.extend(words(&[1, 1 << width]));
        } else {
            info.extend(words(&[0]));
        }
    }
    put(4 + INFO_AT, &info);
    // The tree: its root page, no levels above it, how many records, one page, the page size.
    put(4 + TREE_AT, &words(&[2, 0, records.len() as u32, 1, PAGE as u32]));
    put(4 + LEAF_AT, &leaf);
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(bytes: &[u8], at: usize) -> u32 {
        u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn the_alias_says_its_own_length_and_names_the_picture() {
        let picture = Picture {
            volume: "Hello",
            folder: ".background",
            file: "background.png",
            folder_id: 20,
            file_id: 21,
            volume_created: 1_000,
            file_created: 2_000,
        };
        let alias = alias(&picture);
        assert_eq!(usize::from(u16::from_be_bytes([alias[4], alias[5]])), alias.len());
        let text = String::from_utf8_lossy(&alias);
        assert!(text.contains("/Volumes/Hello") && text.contains("/.background/background.png"));
        assert!(alias.ends_with(&[0xff, 0xff, 0, 0]));
    }

    #[test]
    fn the_records_are_in_finders_order_and_the_blocks_where_the_header_says() {
        let file = ds_store(vec![
            Record::Position { name: "Install Hello.app", x: 280, y: 190 },
            Record::IconView(vec![2; 3]),
            Record::Window(vec![1; 3]),
        ])
        .unwrap();
        assert_eq!(&file[4..8], b"Bud1");
        assert_eq!(word(&file, 8), 2048);
        let leaf = 4 + LEAF_AT;
        assert_eq!(word(&file, leaf + 4), 3);
        let at = |needle: &[u8]| file.windows(needle.len()).position(|window| window == needle).unwrap();
        assert!(at(b"bwsp") < at(b"icvp") && at(b"icvp") < at(b"Iloc"));
    }

    #[test]
    fn records_that_fill_more_than_a_page_are_refused() {
        assert!(ds_store(vec![Record::Window(vec![0; PAGE])]).is_none());
    }
}
