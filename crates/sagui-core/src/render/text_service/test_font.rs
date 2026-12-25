// A small font with colour glyphs and ligatures, built here so that no font of
// others is committed. Included by the tests of the renderers too.
//
// Glyphs: 1 U+1F600 (yellow), 2 U+1F44D (blue), 3 U+1F3FD (green), 4 the
// ligature of 2 and 3 (red), 5 U+200D, 6 the digit 1, 7 U+20E3 (green), 8 the
// keycap ligature of 6 and 7 (red), 9 U+2764 (red). 5 and 6 have no picture.
// The colours are bitmaps in [`font`] and one layer of a square outline in
// [`colr_font`], which every platform draws.

const COLOURS: [Option<[u8; 3]>; 9] = [
    Some([255, 200, 0]),
    Some([0, 0, 255]),
    Some([0, 160, 0]),
    Some([255, 0, 0]),
    None,
    None,
    Some([0, 160, 0]),
    Some([255, 0, 0]),
    Some([255, 0, 0]),
];

const GLYPHS: u16 = 10;

fn be16(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn be32(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// A PNG of one colour, stored without compression.
fn png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let crc = |data: &[u8]| {
        !data.iter().fold(!0u32, |mut crc, &byte| {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 * (crc & 1));
            }
            crc
        })
    };
    let chunk = |kind: &[u8; 4], data: &[u8]| {
        let body = [&kind[..], data].concat();
        [be32(&[data.len() as u32]), body.clone(), be32(&[crc(&body)])].concat()
    };
    let row: Vec<u8> = std::iter::once(0)
        .chain((0..width).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]))
        .collect();
    let raw: Vec<u8> = (0..height).flat_map(|_| row.clone()).collect();
    let mut zlib = vec![0x78, 0x01];
    let blocks = raw.chunks(0xFFFF).len();
    for (i, block) in raw.chunks(0xFFFF).enumerate() {
        let len = block.len() as u16;
        zlib.push(u8::from(i + 1 == blocks));
        zlib.extend(len.to_le_bytes());
        zlib.extend((!len).to_le_bytes());
        zlib.extend(block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &byte| {
        let a = (a + u32::from(byte)) % 65521;
        (a, (b + a) % 65521)
    });
    zlib.extend(be32(&[(b << 16) | a]));
    let header = [be32(&[width, height]), vec![8, 6, 0, 0, 0]].concat();
    [
        b"\x89PNG\r\n\x1a\n".to_vec(),
        chunk(b"IHDR", &header),
        chunk(b"IDAT", &zlib),
        chunk(b"IEND", &[]),
    ]
    .concat()
}

/// `GSUB` with the two ligatures, the second behind an extension lookup.
fn ligatures() -> Vec<u8> {
    // format, coverage, one set; set at 14, one ligature; coverage at 8.
    let subtable = |first: u16, second: u16, result: u16| {
        be16(&[1, 8, 1, 14, 1, 1, first, 1, 4, result, 2, second])
    };
    let plain = [be16(&[4, 0, 1, 8]), subtable(2, 3, 4)].concat();
    let extension = [
        be16(&[7, 0, 1, 8]),
        be16(&[1, 4]),
        be32(&[8]),
        subtable(6, 7, 8),
    ]
    .concat();
    let list = [be16(&[2, 6, 6 + plain.len() as u16]), plain, extension].concat();
    [be16(&[1, 0, 0, 0, 10]), list].concat()
}

/// `CBDT` and `CBLC`, one strike.
fn bitmaps() -> Vec<(&'static [u8; 4], Vec<u8>)> {
    let mut data = be16(&[3, 0]);
    let mut offsets = Vec::new();
    for picture in COLOURS {
        offsets.push(data.len() as u32 - 4);
        if let Some(rgb) = picture {
            let image = png(136, 128, rgb);
            data.extend([128, 136, 0, 101, 136]);
            data.extend(be32(&[image.len() as u32]));
            data.extend(image);
        }
    }
    offsets.push(data.len() as u32 - 4);
    // One strike at 109 pixels to the em, with an offset for each glyph.
    let subtable = [be16(&[1, 17]), be32(&[4]), be32(&offsets)].concat();
    let array = [be16(&[1, GLYPHS - 1]), be32(&[8])].concat();
    let line: [u8; 12] = [101, 229, 136, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let tables_size = (array.len() + subtable.len()) as u32;
    let location = [
        be16(&[3, 0]),
        be32(&[1, 8 + 48, tables_size, 1, 0]),
        line.to_vec(),
        line.to_vec(),
        be16(&[1, GLYPHS - 1]),
        vec![109, 109, 32, 1],
        array,
        subtable,
    ]
    .concat();
    vec![(b"CBDT", data), (b"CBLC", location)]
}

/// `COLR` version 0 with its palette, and the square outline of each coloured
/// glyph.
fn outlines() -> Vec<(&'static [u8; 4], Vec<u8>)> {
    let square = [
        be16(&[1, 0, 0xFE0C, 2550, 1900, 3, 0]),
        vec![1; 4],
        be16(&[0, 0, 2550, 0, 0xFE0C, 2400, 0, 0xF6A0]),
    ]
    .concat();
    let (mut glyf, mut loca) = (Vec::new(), vec![0, 0]);
    let (mut bases, mut layers, mut colours) = (Vec::new(), Vec::new(), Vec::new());
    for (id, colour) in (1..).zip(COLOURS) {
        if let Some([r, g, b]) = colour {
            let layer = layers.len() as u16 / 4;
            bases.extend(be16(&[id, layer, 1]));
            layers.extend(be16(&[id, layer]));
            colours.extend([b, g, r, 255]);
            glyf.extend(&square);
        }
        loca.push(glyf.len() as u16 / 2);
    }
    let count = colours.len() as u16 / 4;
    let colr = [
        be16(&[0, count]),
        be32(&[14, 14 + bases.len() as u32]),
        be16(&[count]),
        bases,
        layers,
    ]
    .concat();
    let cpal = [be16(&[0, count, 1, count]), be32(&[14]), be16(&[0]), colours].concat();
    vec![
        (b"COLR", colr),
        (b"CPAL", cpal),
        (b"glyf", glyf),
        (b"loca", be16(&loca)),
    ]
}

/// The whole file. Without `colour` it has the same glyphs and ligatures but no
/// bitmaps.
pub fn font(colour: bool) -> Vec<u8> {
    file(if colour { bitmaps() } else { Vec::new() })
}

/// The same with its colours as outlines.
pub fn colr_font() -> Vec<u8> {
    file(outlines())
}

fn file(mut tables: Vec<(&'static [u8; 4], Vec<u8>)>) -> Vec<u8> {
    let head = [
        be32(&[0x0001_0000, 0, 0, 0x5F0F_3CF5]),
        be16(&[0, 2048]),
        vec![0; 16],
        be16(&[0, 0, 2550, 2400, 0, 9, 2, 0, 0]),
    ]
    .concat();
    let hhea = [
        be32(&[0x0001_0000]),
        be16(&[1900, 0xFE0C, 0, 2550, 0, 0, 2550, 1]),
        vec![0; 14],
        be16(&[GLYPHS]),
    ]
    .concat();
    let maxp = [be32(&[0x5000]), be16(&[GLYPHS])].concat();
    let hmtx = be16(&[2550, 0]).repeat(usize::from(GLYPHS));
    let mapped: [(u32, u32); 7] = [
        (0x31, 6),
        (0x200D, 5),
        (0x20E3, 7),
        (0x2764, 9),
        (0x1F3FD, 3),
        (0x1F44D, 2),
        (0x1F600, 1),
    ];
    let groups: Vec<u32> = mapped.iter().flat_map(|&(c, g)| [c, c, g]).collect();
    let cmap = [
        be16(&[0, 1, 3, 10]),
        be32(&[12]),
        be16(&[12, 0]),
        be32(&[16 + 12 * mapped.len() as u32, 0, mapped.len() as u32]),
        be32(&groups),
    ]
    .concat();

    tables.push((b"GSUB", ligatures()));
    tables.push((b"cmap", cmap));
    tables.push((b"head", head));
    tables.push((b"hhea", hhea));
    tables.push((b"hmtx", hmtx));
    tables.push((b"maxp", maxp));
    tables.sort_by_key(|(tag, _)| **tag);

    let count = tables.len();
    let mut file = [be32(&[0x0001_0000]), be16(&[count as u16, 64, 2, 48])].concat();
    let mut body = Vec::new();
    for (tag, table) in tables {
        file.extend(tag);
        file.extend(be32(&[
            0,
            (12 + 16 * count + body.len()) as u32,
            table.len() as u32,
        ]));
        body.extend(&table);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    file.extend(body);
    file
}
