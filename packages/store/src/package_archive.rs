use std::collections::BTreeMap;
use std::io::Read;

use flate2::read::MultiGzDecoder;
use pirap_application::ports::{PackageFiles, StopSwitch, UnpackError};

const BLOCK: usize = 512;
const MOST_ENTRIES: usize = 20_000;
const LONGEST_NOTE: u64 = 64 * 1024;
const NATIVE_RECIPE: &str = "binding.gyp";
const NATIVE_PART: &str = ".node";

type Header = [u8; BLOCK];

struct Unpacker<'a> {
    stream: MultiGzDecoder<&'a [u8]>,
    most: u64,
    left: u64,
    stop: &'a StopSwitch,
}

#[derive(Default)]
struct Notes {
    path: Option<String>,
    size: Option<u64>,
}

enum Entry {
    Content,
    Folder,
    NotAFile,
    NotesOfTheNext,
    LongPathOfTheNext,
    Ignored,
}

pub(crate) fn unpack(
    archive: &[u8],
    most: u64,
    stop: &StopSwitch,
) -> Result<PackageFiles, UnpackError> {
    let mut unpacker = Unpacker {
        stream: MultiGzDecoder::new(archive),
        most,
        left: most,
        stop,
    };
    unpacker.files().map(PackageFiles)
}

impl Unpacker<'_> {
    fn files(&mut self) -> Result<BTreeMap<String, Vec<u8>>, UnpackError> {
        let mut files = BTreeMap::new();
        let mut notes = Notes::default();
        for _ in 0..MOST_ENTRIES {
            let Some(header) = self.header()? else {
                return Ok(files);
            };
            let size = notes.size.map_or_else(|| number(&header[124..136]), Ok)?;
            match entry_of(header[156])? {
                Entry::NotesOfTheNext => notes = notes_in(&self.note(size)?)?,
                Entry::LongPathOfTheNext => {
                    let path = self.note(size)?;
                    notes.path = Some(text(until_zero(&path))?);
                }
                Entry::Ignored => {
                    self.content(size)?;
                }
                kind @ (Entry::Content | Entry::Folder | Entry::NotAFile) => {
                    let path = match std::mem::take(&mut notes).path {
                        Some(path) => path,
                        None => path_in(&header)?,
                    };
                    let inside = path_inside_the_package(&path)?;
                    if matches!(kind, Entry::NotAFile) {
                        return Err(UnpackError::NotAFile(path));
                    }
                    let content = self.content(size)?;
                    if matches!(kind, Entry::Content) && !inside.is_empty() {
                        refuse_native(&inside)?;
                        files.insert(inside, content);
                    }
                }
            }
        }
        Err(UnpackError::Unreadable)
    }

    fn header(&mut self) -> Result<Option<Header>, UnpackError> {
        let mut header = [0; BLOCK];
        self.fill(&mut header)?;
        if header == [0; BLOCK] {
            return Ok(None);
        }
        let claimed = number(&header[148..156])?;
        let sum: u64 = (header.iter().enumerate())
            .map(|(at, byte)| {
                let is_the_sum = (148..156).contains(&at);
                u64::from(if is_the_sum { b' ' } else { *byte })
            })
            .sum();
        if sum == claimed {
            Ok(Some(header))
        } else {
            Err(UnpackError::Unreadable)
        }
    }

    fn fill(&mut self, block: &mut [u8]) -> Result<(), UnpackError> {
        if self.stop.is_stopped() {
            return Err(UnpackError::Stopped);
        }
        let read = self.stream.read_exact(block);
        read.map_err(|_| UnpackError::Unreadable)
    }

    fn note(&mut self, size: u64) -> Result<Vec<u8>, UnpackError> {
        if size > LONGEST_NOTE {
            return Err(UnpackError::Unreadable);
        }
        self.content(size)
    }

    fn content(&mut self, size: u64) -> Result<Vec<u8>, UnpackError> {
        let left = self.left.checked_sub(size);
        self.left = left.ok_or(UnpackError::LargerThan(self.most))?;
        let mut content = Vec::new();
        let mut block = [0; BLOCK];
        let mut missing = size;
        while missing > 0 {
            self.fill(&mut block)?;
            let used = missing.min(BLOCK as u64);
            content.extend(block.iter().take(usize::try_from(used).unwrap_or(BLOCK)));
            missing -= used;
        }
        Ok(content)
    }
}

fn entry_of(kind: u8) -> Result<Entry, UnpackError> {
    match kind {
        b'0' | b'7' | 0 => Ok(Entry::Content),
        b'1'..=b'4' | b'6' => Ok(Entry::NotAFile),
        b'5' => Ok(Entry::Folder),
        b'x' => Ok(Entry::NotesOfTheNext),
        b'L' => Ok(Entry::LongPathOfTheNext),
        b'g' | b'K' => Ok(Entry::Ignored),
        _ => Err(UnpackError::Unreadable),
    }
}

fn until_zero(bytes: &[u8]) -> &[u8] {
    bytes.split(|byte| *byte == 0).next().unwrap_or_default()
}

fn text(bytes: &[u8]) -> Result<String, UnpackError> {
    let text = std::str::from_utf8(bytes).map_err(|_| UnpackError::Unreadable)?;
    Ok(text.to_owned())
}

fn number(field: &[u8]) -> Result<u64, UnpackError> {
    let digits = text(until_zero(field))?;
    let digits = digits.trim();
    if digits.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(digits, 8).map_err(|_| UnpackError::Unreadable)
}

fn path_in(header: &Header) -> Result<String, UnpackError> {
    let name = text(until_zero(&header[..100]))?;
    let has_a_prefix = &header[257..263] == b"ustar\0";
    let prefix = if has_a_prefix {
        text(until_zero(&header[345..500]))?
    } else {
        String::new()
    };
    Ok(if prefix.is_empty() {
        name
    } else {
        format!("{prefix}/{name}")
    })
}

fn notes_in(mut bytes: &[u8]) -> Result<Notes, UnpackError> {
    let mut notes = Notes::default();
    while !bytes.is_empty() {
        let space = bytes.iter().position(|byte| *byte == b' ');
        let space = space.ok_or(UnpackError::Unreadable)?;
        let length = text(&bytes[..space])?.parse::<usize>();
        let length = length.map_err(|_| UnpackError::Unreadable)?;
        let line = bytes.get(space + 1..length);
        let line = line.and_then(|line| line.strip_suffix(b"\n"));
        let line = text(line.ok_or(UnpackError::Unreadable)?)?;
        match line.split_once('=') {
            Some(("path", path)) => notes.path = Some(path.to_owned()),
            Some(("size", size)) => {
                notes.size = Some(size.parse().map_err(|_| UnpackError::Unreadable)?);
            }
            Some(_) => {}
            None => return Err(UnpackError::Unreadable),
        }
        bytes = &bytes[length..];
    }
    Ok(notes)
}

fn path_inside_the_package(path: &str) -> Result<String, UnpackError> {
    let is_outside = path.starts_with('/')
        || path.contains(['\\', '\0'])
        || path.split('/').any(|part| part == "..");
    if is_outside {
        return Err(UnpackError::OutsideItsFolder(path.to_owned()));
    }
    let parts = path.split('/').filter(|part| !matches!(*part, "" | "."));
    Ok(parts.skip(1).collect::<Vec<_>>().join("/"))
}

fn refuse_native(path: &str) -> Result<(), UnpackError> {
    if path == NATIVE_RECIPE || path.ends_with(NATIVE_PART) {
        Err(UnpackError::NeedsANativePart(path.to_owned()))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;

    const MOST: u64 = 10_000;

    fn entry(kind: u8, path: &str, content: &[u8]) -> Vec<u8> {
        let mut header = [0; BLOCK];
        header[..path.len()].copy_from_slice(path.as_bytes());
        header[124..135].copy_from_slice(format!("{:011o}", content.len()).as_bytes());
        header[148..156].fill(b' ');
        header[156] = kind;
        header[257..263].copy_from_slice(b"ustar\0");
        let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
        header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        let mut entry = header.to_vec();
        entry.extend_from_slice(content);
        entry.resize(entry.len().next_multiple_of(BLOCK), 0);
        entry
    }

    fn archive(entries: &[Vec<u8>]) -> Vec<u8> {
        let mut packed = GzEncoder::new(Vec::new(), Compression::default());
        for entry in entries {
            packed.write_all(entry).unwrap();
        }
        packed.write_all(&[0; BLOCK * 2]).unwrap();
        packed.finish().unwrap()
    }

    fn unpacked(entries: &[Vec<u8>]) -> Result<PackageFiles, UnpackError> {
        unpack(&archive(entries), MOST, &StopSwitch::default())
    }

    #[test]
    fn the_files_of_an_archive_lose_the_folder_they_share() {
        let long = format!("package/{}/a.js", "deep/".repeat(30));
        let note = format!("path={long}\n");
        let note = format!("{} {note}", note.len() + 4);
        let long_of_gnu = format!("{long}x\0");
        let files = unpacked(&[
            entry(b'g', "pax_global_header", b"12 comment=\n"),
            entry(b'5', "package/", b""),
            entry(b'0', "package/package.json", b"{}"),
            entry(b'0', "./package/./lib/index.js", &[b'a'; 700]),
            entry(b'x', "PaxHeader/a.js", note.as_bytes()),
            entry(b'0', "package/short.js", b"long"),
            entry(b'L', "././@LongLink", long_of_gnu.as_bytes()),
            entry(0, "package/short.js", b"gnu"),
        ])
        .unwrap();
        let inside = format!("{}a.js", "deep/".repeat(30));
        let sizes: Vec<(&str, usize)> = (files.0.iter())
            .map(|(path, bytes)| (path.as_str(), bytes.len()))
            .collect();
        assert_eq!(
            sizes,
            [
                (inside.as_str(), 4),
                (format!("{inside}x").as_str(), 3),
                ("lib/index.js", 700),
                ("package.json", 2),
            ]
        );
        assert_eq!(files.size(), 709);
    }

    #[test]
    fn a_path_that_leaves_the_folder_is_refused() {
        for path in [
            "../evil.js",
            "package/../../evil.js",
            "package/lib/..",
            "/etc/evil.js",
            "package\\..\\evil.js",
        ] {
            let problem = UnpackError::OutsideItsFolder(path.to_owned());
            assert_eq!(unpacked(&[entry(b'0', path, b"x")]), Err(problem.clone()));
            assert_eq!(unpacked(&[entry(b'5', path, b"")]), Err(problem));
        }
        let note = entry(b'x', "PaxHeader/a", b"22 path=../../evil.js\n");
        assert_eq!(
            unpacked(&[note, entry(b'0', "package/a.js", b"x")]),
            Err(UnpackError::OutsideItsFolder("../../evil.js".to_owned()))
        );
    }

    #[test]
    fn a_link_or_a_device_is_refused() {
        for kind in *b"12346" {
            assert_eq!(
                unpacked(&[entry(kind, "package/a.js", b"")]),
                Err(UnpackError::NotAFile("package/a.js".to_owned()))
            );
        }
    }

    #[test]
    fn a_small_archive_that_opens_to_too_much_is_refused_before_it_is_open() {
        let bomb = archive(&[entry(b'0', "package/zeros.js", &vec![0; 30_000_000])]);
        assert!(bomb.len() < 50_000);
        let stop = StopSwitch::default();
        assert_eq!(
            unpack(&bomb, MOST, &stop),
            Err(UnpackError::LargerThan(MOST))
        );
        let many = [
            entry(b'0', "package/a.js", &[0; 6_000]),
            entry(b'0', "package/a.js", &[0; 6_000]),
        ];
        assert_eq!(unpacked(&many), Err(UnpackError::LargerThan(MOST)));
        let exact = [entry(b'0', "package/a.js", &[0; 10_000])];
        assert_eq!(unpacked(&exact).unwrap().size(), MOST);
        let empty: Vec<_> = (0..20_001)
            .map(|_| entry(b'0', "package/a.js", b""))
            .collect();
        assert_eq!(unpacked(&empty), Err(UnpackError::Unreadable));
    }

    #[test]
    fn a_package_with_a_native_part_is_refused() {
        for path in ["binding.gyp", "build/Release/a.node"] {
            assert_eq!(
                unpacked(&[entry(b'0', &format!("package/{path}"), b"x")]),
                Err(UnpackError::NeedsANativePart(path.to_owned()))
            );
        }
    }

    #[test]
    fn a_broken_archive_is_refused_and_a_stop_ends_the_work() {
        let whole = archive(&[entry(b'0', "package/a.js", &[7; 5_000])]);
        let stop = StopSwitch::default();
        for broken in [&b"not an archive"[..], &[], &whole[..whole.len() / 2]] {
            assert_eq!(unpack(broken, MOST, &stop), Err(UnpackError::Unreadable));
        }
        let mut wrong_sum = entry(b'0', "package/a.js", b"x");
        wrong_sum[0] = b'q';
        assert_eq!(unpacked(&[wrong_sum]), Err(UnpackError::Unreadable));
        stop.stop();
        assert_eq!(unpack(&whole, MOST, &stop), Err(UnpackError::Stopped));
    }
}
