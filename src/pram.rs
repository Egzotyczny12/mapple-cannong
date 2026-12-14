//! XNU osfmk/kern/debug.h packed embedded_panic_header v4.
//! PE_update_panic_crc covers bytes from eph_version to the end of /pram.
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    process::ExitCode,
};
const SIZE: usize = 1 << 20;
const HEADER: usize = 0xa1;
fn primary(buf: &[u8]) -> Result<&[u8], &'static str> {
    if buf.len() != SIZE {
        return Err("expected exactly 1 MiB of PRAM");
    }
    let word = |i: usize| u32::from_le_bytes(buf[i..i + 4].try_into().unwrap());
    if word(0) != 0x46554e4b || word(8) != 4 {
        return Err("expected an XNU FUNK v4 panic");
    }
    if crc32fast::hash(&buf[8..]) != word(4) {
        return Err("panic CRC mismatch");
    }
    if word(12) & 0x8000 != 0 {
        return Err("XNU marked panic log incoherent");
    }
    let start = word(20) as usize;
    let len = word(24) as usize;
    if start < HEADER || len == 0 || start > SIZE || len > SIZE - start {
        return Err("invalid panic text bounds");
    }
    for i in [28, 36] {
        let other = word(i) as usize;
        let size = word(i + 4) as usize;
        if size != 0 && (other < start + len || other > SIZE || size > SIZE - other) {
            return Err("overlapping or invalid auxiliary data");
        }
    }
    let text = &buf[start..start + len];
    if text
        .iter()
        .any(|b| b.is_ascii_control() && !matches!(b, b'\r' | b'\n' | b'\t'))
        || std::str::from_utf8(text).is_err()
    {
        return Err("invalid panic text");
    }
    Ok(text)
}
pub fn run(path: &Path) -> ExitCode {
    let extract = || -> io::Result<()> {
        let mut buf = Vec::new();
        File::open(path)?
            .take(SIZE as u64 + 1)
            .read_to_end(&mut buf)?;
        io::stdout()
            .lock()
            .write_all(primary(&buf).map_err(io::Error::other)?)
    };
    match extract() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("PRAM: {e}");
            ExitCode::FAILURE
        }
    }
}
#[test]
fn rejects_bad_capture() {
    let mut b = vec![0; SIZE];
    let seal = |v: &mut [u8]| {
        let crc = crc32fast::hash(&v[8..]);
        v[4..8].copy_from_slice(&crc.to_le_bytes());
    };
    b[..4].copy_from_slice(&0x46554e4bu32.to_le_bytes());
    b[8] = 4;
    b[20] = HEADER as u8;
    b[24] = 5;
    b[HEADER..HEADER + 5].copy_from_slice(b"panic");
    seal(&mut b);
    assert_eq!(primary(&b), Ok(&b"panic"[..]));
    assert!(primary(&b[..SIZE - 1]).is_err());
    for (index, value) in [(0, 0), (8, 3), (13, 128), (20, 1), (24, 0), (HEADER, 27)] {
        let mut bad = b.clone();
        bad[index] = value;
        seal(&mut bad);
        assert!(primary(&bad).is_err());
    }
    b[28] = HEADER as u8;
    b[32] = 1;
    seal(&mut b);
    assert!(primary(&b).is_err());
    b[32] = 0;
    assert_eq!(primary(&b), Err("panic CRC mismatch"));
}
