//! The families an application chose, and what the renderers need to know about
//! a font file it brings along.
//!
//! An application uses `App::font`, `App::ui_font` and `App::mono_font`. This
//! module is for the renderers.

use std::sync::{Arc, Mutex, PoisonError};

static UI: Mutex<Option<Arc<str>>> = Mutex::new(None);
static MONO: Mutex<Option<Arc<str>>> = Mutex::new(None);

fn read(slot: &Mutex<Option<Arc<str>>>) -> Option<Arc<str>> {
    slot.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn write(slot: &Mutex<Option<Arc<str>>>, name: &str) {
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(name.into());
}

/// Chooses the family that `FontFamily::System` stands for, for the whole process.
#[doc(hidden)]
pub fn set_ui_family(name: &str) {
    write(&UI, name);
}

/// The family chosen for the interface, if any.
#[doc(hidden)]
pub fn ui_family() -> Option<Arc<str>> {
    read(&UI)
}

/// Chooses the family that `FontFamily::Monospace` stands for, for the whole process.
#[doc(hidden)]
pub fn set_mono_family(name: &str) {
    write(&MONO, name);
}

/// The family chosen for monospace text, if any.
#[doc(hidden)]
pub fn mono_family() -> Option<Arc<str>> {
    read(&MONO)
}

/// What one face of a font file is, as its own tables say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct FaceInfo {
    /// The weight of the face, or of a variable font's default.
    pub weight: u16,
    pub italic: bool,
    /// The least and the greatest weight of a variable font.
    pub weight_range: Option<(u16, u16)>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The tag, checksum, offset and length of a table of a font.
type Table = ([u8; 4], u32, usize, usize);

/// The tables of the face whose offset table is at `start`.
fn tables(data: &[u8], start: usize) -> Option<Vec<Table>> {
    if !matches!(
        u32_at(data, start)?,
        0x0001_0000 | 0x4F54_544F | 0x7472_7565
    ) {
        return None;
    }
    (0..usize::from(u16_at(data, start + 4)?))
        .map(|index| {
            let at = start + 12 + index * 16;
            let tag = data.get(at..at + 4)?.try_into().ok()?;
            let offset = u32_at(data, at + 8)? as usize;
            let length = u32_at(data, at + 12)? as usize;
            data.get(offset..offset.checked_add(length)?)?;
            Some((tag, u32_at(data, at + 4)?, offset, length))
        })
        .collect()
}

impl FaceInfo {
    /// Reads a TTF or OTF file, or the first face of a collection. `None` for
    /// anything else, such as WOFF.
    pub fn read(data: &[u8]) -> Option<Self> {
        let start = if data.starts_with(b"ttcf") {
            u32_at(data, 12)? as usize
        } else {
            0
        };
        let tables = tables(data, start)?;
        let find = |name: &[u8; 4]| tables.iter().find(|table| &table.0 == name).map(|t| t.2);
        let os2 = find(b"OS/2");
        let weight = os2.and_then(|at| u16_at(data, at + 4)).unwrap_or(400);
        let italic = os2
            .and_then(|at| u16_at(data, at + 62))
            .is_some_and(|flags| flags & 1 != 0);
        let weight_range = find(b"fvar").and_then(|at| {
            let axes = at + usize::from(u16_at(data, at + 4)?);
            let count = usize::from(u16_at(data, at + 8)?);
            let size = usize::from(u16_at(data, at + 10)?);
            (0..count).map(|i| axes + i * size).find_map(|axis| {
                if data.get(axis..axis + 4)? != b"wght" {
                    return None;
                }
                // 16.16 fixed point, of which the whole part is enough.
                Some((u16_at(data, axis + 4)?, u16_at(data, axis + 12)?))
            })
        });
        Some(Self {
            weight,
            italic,
            weight_range,
        })
    }

    /// Whether the face can be drawn at `weight` itself.
    fn covers(&self, weight: u16) -> bool {
        self.weight_range
            .map_or(self.weight == weight, |(low, high)| {
                (low..=high).contains(&weight)
            })
    }
}

/// The face of a family to draw `weight` with, as CSS chooses one: a face of
/// the wanted slant before any other, then the exact weight; above 500 a
/// heavier face before a lighter one, below 400 a lighter one first.
pub fn best_face(
    faces: impl IntoIterator<Item = FaceInfo>,
    weight: u16,
    italic: bool,
) -> Option<usize> {
    faces
        .into_iter()
        .enumerate()
        .min_by_key(|(_, face)| {
            let have = face.weight;
            let (rank, distance) = if face.covers(weight) {
                (0, 0)
            } else if (400..=500).contains(&weight) {
                match have {
                    _ if have >= weight && have <= 500 => (1, have - weight),
                    _ if have < weight => (2, weight - have),
                    _ => (3, have - weight),
                }
            } else if (weight < 400) == (have < weight) {
                (1, have.abs_diff(weight))
            } else {
                (2, have.abs_diff(weight))
            };
            (face.italic != italic, rank, distance)
        })
        .map(|(index, _)| index)
}

/// A copy of a TTF or OTF file whose family is called `family`, for the engines
/// which find a font by the name inside it. `None` for anything else.
pub fn renamed(data: &[u8], family: &str) -> Option<Vec<u8>> {
    let tables = tables(data, 0)?;
    let index = tables.iter().position(|table| &table.0 == b"name")?;
    let (_, _, offset, length) = tables[index];
    let old = data.get(offset..offset + length)?;
    let count = usize::from(u16_at(old, 2)?);
    let strings = usize::from(u16_at(old, 4)?);

    // (platform, encoding, language, name id) and the string.
    let mut records: Vec<([u16; 4], Vec<u8>)> = Vec::new();
    for i in 0..count {
        let at = 6 + i * 12;
        let key = [
            u16_at(old, at)?,
            u16_at(old, at + 2)?,
            u16_at(old, at + 4)?,
            u16_at(old, at + 6)?,
        ];
        // Family, full and PostScript names, which are replaced below, and the
        // other family names, which would group the faces differently.
        if matches!(key[3], 1 | 4 | 6 | 16 | 21 | 22) || key[2] >= 0x8000 {
            continue;
        }
        let len = usize::from(u16_at(old, at + 8)?);
        let start = strings + usize::from(u16_at(old, at + 10)?);
        records.push((key, old.get(start..start + len)?.to_vec()));
    }
    let style = records
        .iter()
        .find(|(key, _)| key[0] == 3 && key[3] == 2)
        .map_or_else(
            || "Regular".to_owned(),
            |(_, value)| {
                let units: Vec<u16> = value
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&pair| u16::from_be_bytes(pair))
                    .collect();
                String::from_utf16_lossy(&units)
            },
        );
    let utf16 =
        |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_be_bytes).collect() };
    let postscript: String = format!("{family}-{style}")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    for (id, value) in [
        (1, family.to_owned()),
        (4, format!("{family} {style}")),
        (6, postscript),
        (16, family.to_owned()),
    ] {
        records.push(([3, 1, 0x409, id], utf16(&value)));
    }
    records.sort_by_key(|record| record.0);

    let mut table = Vec::new();
    let mut storage = Vec::new();
    for value in [0, records.len() as u16, (6 + records.len() * 12) as u16] {
        table.extend_from_slice(&value.to_be_bytes());
    }
    for (key, value) in &records {
        let entry = [
            key[0],
            key[1],
            key[2],
            key[3],
            u16::try_from(value.len()).ok()?,
            u16::try_from(storage.len()).ok()?,
        ];
        for part in entry {
            table.extend_from_slice(&part.to_be_bytes());
        }
        storage.extend_from_slice(value);
    }
    table.append(&mut storage);

    // The new table goes at the end, and its directory entry points there.
    let mut out = data.to_vec();
    out.resize(out.len().next_multiple_of(4), 0);
    let at = 12 + index * 16;
    let checksum = table.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    });
    out[at + 4..at + 8].copy_from_slice(&checksum.to_be_bytes());
    let end = u32::try_from(out.len()).ok()?;
    out[at + 8..at + 12].copy_from_slice(&end.to_be_bytes());
    out[at + 12..at + 16].copy_from_slice(&u32::try_from(table.len()).ok()?.to_be_bytes());
    out.append(&mut table);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(weight: u16, italic: bool) -> FaceInfo {
        FaceInfo {
            weight,
            italic,
            weight_range: None,
        }
    }

    #[test]
    fn a_missing_weight_takes_the_nearest_face_as_css_does() {
        let faces = [face(300, false), face(400, false), face(700, false)];
        let chosen = |weight| best_face(faces, weight, false).map(|index| faces[index].weight);
        assert_eq!(chosen(100), Some(300));
        assert_eq!(chosen(350), Some(300));
        assert_eq!(chosen(450), Some(400));
        assert_eq!(chosen(600), Some(700));
        assert_eq!(chosen(900), Some(700));
    }

    #[test]
    fn slant_comes_before_weight_and_a_variable_face_covers_its_range() {
        let faces = [
            FaceInfo {
                weight_range: Some((100, 900)),
                ..face(400, false)
            },
            face(400, true),
        ];
        assert_eq!(best_face(faces, 650, false), Some(0));
        assert_eq!(best_face(faces, 650, true), Some(1));
    }
}
