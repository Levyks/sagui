//! What the command line, the MCP server and the window all do with an application.

use sagui_inspect::client::{Client, apps};
use sagui_inspect::limits::clean;
use sagui_inspect::protocol::{
    Action, Card, Item, MORE, Op, Performance, Picture, Problem, Reply, Status,
};
use std::time::{Duration, Instant};

/// Which application to talk to.
#[derive(Debug, Clone, Default)]
pub struct Pick {
    pub pid: Option<u32>,
    pub app: Option<String>,
    /// Only to look. The application itself refuses the rest then.
    pub look: bool,
}

impl Pick {
    pub fn card(&self) -> Result<Card, String> {
        let all = apps();
        let mut found: Vec<Card> = all
            .iter()
            .filter(|c| self.pid.is_none_or(|p| p == c.pid))
            .filter(|c| {
                self.app
                    .as_ref()
                    .is_none_or(|a| c.app.eq_ignore_ascii_case(a) || *a == c.pid.to_string())
            })
            .cloned()
            .collect();
        if found.is_empty()
            && let Some(card) = self.app.as_deref().and_then(crate::android::again)
        {
            return Ok(card);
        }
        if found.is_empty() {
            return Err(if all.is_empty() {
                "No sagui application is running that can be inspected. It needs the feature \
                 `inspect` of sagui and a debug build: `cargo run --features sagui/inspect`."
                    .into()
            } else {
                format!(
                    "{} is not running. Running: {}.",
                    match (&self.app, self.pid) {
                        (Some(app), _) => app.clone(),
                        (None, Some(pid)) => format!("pid {pid}"),
                        (None, None) => "The application".into(),
                    },
                    names(&all)
                )
            });
        }
        if found.len() > 1 && self.pid.is_none() && self.app.is_none() {
            return Err(format!(
                "Several applications are running: {}. Choose with --app or --pid.",
                names(&all)
            ));
        }
        Ok(found.remove(0))
    }

    pub fn open(&self) -> Result<Session, String> {
        Ok(Session {
            client: Client::connect_to(&self.card()?, self.look)?,
            window: None,
            look: self.look,
        })
    }
}

fn names(cards: &[Card]) -> String {
    cards
        .iter()
        .map(|c| format!("{} (pid {})", c.app, c.pid))
        .collect::<Vec<_>>()
        .join(", ")
}

pub struct Session {
    pub client: Client,
    pub window: Option<usize>,
    look: bool,
}

fn odd<T>(reply: Reply) -> Result<T, String> {
    Err(format!(
        "The application gave an unexpected answer: {reply:?}"
    ))
}

impl Session {
    pub fn ask(&mut self, op: Op) -> Result<Reply, String> {
        self.client.ask(self.window, op)
    }

    pub fn status(&mut self) -> Result<Status, String> {
        match self.ask(Op::Status)? {
            Reply::Status(status) => Ok(status),
            other => odd(other),
        }
    }

    pub fn tree(&mut self, under: Option<String>, full: bool) -> Result<Vec<Item>, String> {
        match self.ask(Op::Tree { under, full })? {
            Reply::Tree { items } => Ok(items),
            other => odd(other),
        }
    }

    pub fn problems(&mut self) -> Result<Vec<Problem>, String> {
        match self.ask(Op::Problems)? {
            Reply::Problems { problems } => Ok(problems),
            other => odd(other),
        }
    }

    pub fn performance(&mut self) -> Result<Performance, String> {
        match self.ask(Op::Performance)? {
            Reply::Performance(p) => Ok(p),
            other => odd(other),
        }
    }

    pub fn picture(&mut self, target: Option<String>, mark: bool) -> Result<Picture, String> {
        let picture = self.shot(target, mark)?;
        // It goes on to others, who may trust it more than it deserves.
        whole(&picture.bytes()?)?;
        Ok(picture)
    }

    /// A picture that nobody has checked yet.
    fn shot(&mut self, target: Option<String>, mark: bool) -> Result<Picture, String> {
        let shot = Op::Shot {
            target,
            mark,
            still: self.look,
        };
        match self.ask(shot)? {
            Reply::Picture(p) => Ok(p),
            other => odd(other),
        }
    }

    /// Acts, gives the application a moment, and says what is different then.
    pub fn act(&mut self, target: Option<String>, action: Action) -> Result<Vec<String>, String> {
        let mut last = match self.ask(Op::Act { target, action })? {
            Reply::Changes { changes } => changes,
            other => return odd(other),
        };
        // Work in the background, transitions and debounced input arrive a little later.
        let until = Instant::now() + Duration::from_millis(1200);
        let mut calm = 0;
        while calm < 3 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(70));
            let Ok(Reply::Changes { changes }) = self.ask(Op::Changes) else {
                return Ok(vec!["The application or its window has closed.".into()]);
            };
            calm = if changes == last { calm + 1 } else { 0 };
            last = changes;
        }
        Ok(last)
    }

    pub fn wait(&mut self, text: &str, gone: bool, seconds: f64) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        // What the application says has been cleaned as well.
        let mut wanted = text.to_owned();
        clean(&mut wanted, usize::MAX);
        loop {
            let items = self.tree(None, false)?;
            let there = items
                .iter()
                .any(|i| i.id != MORE && i.line().contains(&wanted));
            let whole = items.last().is_none_or(|i| i.id != MORE);
            // What is left out may still be there.
            if there != gone && (there || whole) {
                return Ok(());
            }
            if Instant::now() > until {
                return Err(format!(
                    "{text:?} {} after {seconds} seconds.",
                    if !whole {
                        "cannot be looked for everywhere, since the window has too many widgets: no answer"
                    } else if gone {
                        "is still there"
                    } else {
                        "did not appear"
                    }
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Changes the size of the real window and waits until it has it.
    pub fn resize(&mut self, width: f64, height: f64) -> Result<(f64, f64), String> {
        self.ask(Op::Resize { width, height })?;
        let index = self.window.unwrap_or(0);
        let until = Instant::now() + Duration::from_millis(1500);
        let mut got = (0.0, 0.0);
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
            let status = self.status()?;
            let w = status.windows.get(index).ok_or("The window is gone.")?;
            got = (w.width, w.height);
            if (w.width - width).abs() < 1.5 && (w.height - height).abs() < 1.5 {
                std::thread::sleep(Duration::from_millis(60));
                break;
            }
        }
        Ok(got)
    }
}

/// The tree as text: two spaces for each level, ids at the end of the line.
pub fn tree_text(items: &[Item], sources: bool) -> String {
    let mut out = String::new();
    for i in items {
        out += &"  ".repeat(i.depth);
        out += &i.line();
        out += &format!("  {}", i.id);
        if sources && let Some(source) = &i.source {
            out += &format!("  {source}");
        }
        out.push('\n');
    }
    out
}

pub fn problems_text(problems: &[Problem]) -> String {
    if problems.is_empty() {
        return "No problems found.\n".into();
    }
    let mut out = format!(
        "{} problem{}\n",
        problems.len(),
        if problems.len() == 1 { "" } else { "s" }
    );
    // One mistake often shows in many places.
    let mut fixes: Vec<&str> = Vec::new();
    for p in problems {
        out += &format!("- {} {}  {}", p.widget, p.what, p.target);
        if let Some(source) = &p.source {
            out += &format!("  {source}");
        }
        out.push('\n');
        if !fixes.contains(&p.fix.as_str()) {
            fixes.push(&p.fix);
            out += &format!("  try: {}\n", p.fix);
        }
    }
    out
}

pub fn changes_text(changes: &[String]) -> String {
    if changes.is_empty() {
        "Nothing changed on screen.\n".into()
    } else {
        changes.iter().map(|c| format!("{c}\n")).collect()
    }
}

/// Light and dark at a small, the present and a large size, in one picture. The window
/// is back as it was afterwards. With what is on it, in words: a size that the window does
/// not take, as on a phone, is left out.
pub fn sheet(
    session: &mut Session,
    small: Option<(f64, f64)>,
    large: Option<(f64, f64)>,
) -> Result<(Vec<u8>, String), String> {
    let status = session.status()?;
    let index = session.window.unwrap_or(0);
    let now = status
        .windows
        .get(index)
        .cloned()
        .ok_or("There is no window.")?;
    let small = small.unwrap_or(((now.width * 0.6).max(320.0), (now.height * 0.7).max(320.0)));
    let large = large.unwrap_or((now.width * 1.4, now.height * 1.2));
    let mut shots: Vec<Vec<(usize, usize, Vec<u8>)>> = Vec::new();
    let mut sizes: Vec<String> = Vec::new();
    // For all pictures together, before there is memory for the next one.
    let mut room = SHEET;
    let made = (|| {
        for (width, height) in [small, (now.width, now.height), large] {
            let got = session.resize(width, height)?;
            let size = format!("{:.0}x{:.0}", got.0, got.1);
            if sizes.contains(&size) {
                continue;
            }
            sizes.push(size);
            let mut row = Vec::new();
            for dark in [false, true] {
                session.ask(Op::Theme {
                    dark: Some(dark),
                    keep: false,
                })?;
                std::thread::sleep(Duration::from_millis(80));
                row.push(decode(&session.shot(None, false)?.bytes()?, &mut room)?);
            }
            shots.push(row);
        }
        Ok::<(), String>(())
    })();
    session.ask(Op::Theme {
        dark: None,
        keep: false,
    })?;
    if now.maximized {
        session.ask(Op::Maximize)?;
    } else {
        session.resize(now.width, now.height)?;
    }
    made?;
    let gap = 12;
    let width = shots
        .iter()
        .map(|r| r.iter().map(|s| s.0 + gap).sum::<usize>())
        .max()
        .unwrap_or(0)
        + gap;
    let height = shots
        .iter()
        .map(|r| r.iter().map(|s| s.1).max().unwrap_or(0) + gap)
        .sum::<usize>()
        + gap;
    if width.saturating_mul(height) > 2 * SHEET {
        return Err("The pictures are too large for one sheet.".into());
    }
    let mut data = vec![0x88u8; width * height * 4];
    let mut y = gap;
    for row in &shots {
        let mut x = gap;
        for (w, h, pixels) in row {
            for line in 0..*h {
                let to = ((y + line) * width + x) * 4;
                data[to..to + w * 4].copy_from_slice(&pixels[line * w * 4..(line + 1) * w * 4]);
            }
            x += w + gap;
        }
        y += row.iter().map(|s| s.1).max().unwrap_or(0) + gap;
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&data).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    let mut says = format!("{} in light and dark", sizes.join(", "));
    if sizes.len() == 1 {
        says += ". The window does not take another size";
    }
    if now.minimized {
        says += ". The window was minimized, and is open now";
    }
    Ok((out, says))
}

/// The most pixels of a picture each way.
const SIDE: u32 = 8000;

/// The most pixels of all pictures on one sheet together, which take 200 MB.
const SHEET: usize = 50_000_000;

/// Reads the beginning of a picture and refuses what an application of ours does not send,
/// before there is any memory for the rest.
fn header(bytes: &[u8]) -> Result<png::Reader<std::io::Cursor<&[u8]>>, String> {
    let limits = png::Limits {
        bytes: SIDE as usize * SIDE as usize * 4,
    };
    let reader = png::Decoder::new_with_limits(std::io::Cursor::new(bytes), limits)
        .read_info()
        .map_err(|e| e.to_string())?;
    let info = reader.info();
    if info.width > SIDE || info.height > SIDE || info.width == 0 || info.height == 0 {
        return Err(format!(
            "The picture has {} x {} pixels, and {SIDE} each way are the most.",
            info.width, info.height
        ));
    }
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err("The picture is of a kind that sagui does not make.".into());
    }
    Ok(reader)
}

/// Whether all of a picture is there. Reads it row by row, with memory for one.
fn whole(bytes: &[u8]) -> Result<(), String> {
    let mut reader = header(bytes)?;
    let height = reader.info().height;
    let mut rows = 0;
    while reader.next_row().map_err(|e| e.to_string())?.is_some() {
        rows += 1;
    }
    if rows != height {
        return Err("The picture is broken.".into());
    }
    reader.finish().map_err(|e| e.to_string())
}

/// `room` is how many pixels there may still be, and is less afterwards.
fn decode(bytes: &[u8], room: &mut usize) -> Result<(usize, usize, Vec<u8>), String> {
    let mut reader = header(bytes)?;
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    *room = room
        .checked_sub(width * height)
        .ok_or("The pictures are too large for one sheet.")?;
    let mut data = vec![0; width * height * 4];
    if reader.output_buffer_size() != Some(data.len()) {
        return Err("The picture is broken.".into());
    }
    let frame = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
    if frame.buffer_size() != data.len() {
        return Err("The picture is broken.".into());
    }
    Ok((width, height, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(data).unwrap();
        drop(writer);
        out
    }

    /// The same picture with another size in its header, and that signed again.
    fn claims(mut png: Vec<u8>, width: u32, height: u32) -> Vec<u8> {
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        let crc = !png[12..29].iter().fold(!0u32, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |c, _| {
                (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())
            })
        });
        png[29..33].copy_from_slice(&crc.to_be_bytes());
        png
    }

    fn decoded(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
        decode(bytes, &mut SHEET.clone())
    }

    #[test]
    fn a_picture_is_checked_before_there_is_memory_for_it() {
        let good = png(2, 3, png::ColorType::Rgba, &[7; 24]);
        assert_eq!(decoded(&good).unwrap(), (2, 3, vec![7; 24]));
        assert!(decoded(&claims(good.clone(), 2, 3)).is_ok());
        let huge = claims(good.clone(), 1_000_000, 1_000_000);
        let said = decoded(&huge).unwrap_err();
        assert!(said.contains("the most"), "{said}");
        assert!(decoded(&png(4, 4, png::ColorType::Grayscale, &[1; 16])).is_err());
        assert!(decoded(&good[..good.len() / 2]).is_err());
        assert!(decoded(&claims(good.clone(), 2, 7000)).is_err());
        assert!(decoded(b"GIF89a").is_err());
        // What goes on to others is there to the last row and the end.
        let large = png(64, 64, png::ColorType::Rgba, &[9; 64 * 64 * 4]);
        assert!(whole(&good).is_ok() && whole(&large).is_ok());
        for cut in [12, 13, 20, large.len() / 2] {
            assert!(whole(&large[..large.len() - cut]).is_err(), "{cut}");
        }
        assert!(whole(&claims(good.clone(), 2, 7000)).is_err());
    }

    #[test]
    fn a_sheet_has_room_for_so_many_pixels() {
        let picture = png(10, 10, png::ColorType::Rgba, &[7; 400]);
        let mut room = 250;
        assert!(decode(&picture, &mut room).is_ok());
        assert!(decode(&picture, &mut room).is_ok());
        assert_eq!(room, 50);
        let said = decode(&picture, &mut room).unwrap_err();
        assert!(said.contains("too large"), "{said}");
    }
}
