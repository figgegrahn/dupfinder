use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

const PARTIAL_BYTES: u64 = 4096;

/// Hash av filens första 4 KB (snabbt förfilter).
pub fn partial_hash(path: &Path) -> io::Result<[u8; 32]> {
    let mut buf = Vec::with_capacity(PARTIAL_BYTES as usize);
    File::open(path)?.take(PARTIAL_BYTES).read_to_end(&mut buf)?;
    Ok(*blake3::hash(&buf).as_bytes())
}

/// BLAKE3-hash av hela filen, läst i 1 MB-block.
pub fn full_hash(path: &Path) -> io::Result<[u8; 32]> {
    let mut f = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(*hasher.finalize().as_bytes())
}

fn read_full(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        let n = r.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

/// Byte-för-byte-jämförelse. Används som sista kontroll före radering.
pub fn files_identical(a: &Path, b: &Path) -> io::Result<bool> {
    let mut fa = File::open(a)?;
    let mut fb = File::open(b)?;
    if fa.metadata()?.len() != fb.metadata()?.len() {
        return Ok(false);
    }
    let mut ba = vec![0u8; 1 << 18];
    let mut bb = vec![0u8; 1 << 18];
    loop {
        let na = read_full(&mut fa, &mut ba)?;
        let nb = read_full(&mut fb, &mut bb)?;
        if na != nb || ba[..na] != bb[..nb] {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
    }
}
