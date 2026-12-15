//! Check a finished file against a checksum the user pasted (SHA-256, SHA-1 or MD5).

use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Algo {
    Sha256,
    Sha1,
    Md5,
}

impl Algo {
    pub fn name(self) -> &'static str {
        match self {
            Algo::Sha256 => "SHA-256",
            Algo::Sha1 => "SHA-1",
            Algo::Md5 => "MD5",
        }
    }
}

/// What the user pasted, cleaned: optional "sha256:" prefix, spaces, and a trailing file name
/// (as in `shasum` output) are dropped. Returns the lowercase hex and the algorithm its length says.
pub fn parse(text: &str) -> Option<(String, Algo)> {
    let word = text.split_whitespace().next()?;
    let hex = word.rsplit(':').next()?.to_ascii_lowercase();
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let algo = match hex.len() {
        64 => Algo::Sha256,
        40 => Algo::Sha1,
        32 => Algo::Md5,
        _ => return None,
    };
    Some((hex, algo))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn hash_file(path: &Path, algo: Algo) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut buf = vec![0u8; 256 * 1024];
    macro_rules! run {
        ($h:expr) => {{
            let mut h = $h;
            loop {
                let n = f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            hex(h.finalize().as_slice())
        }};
    }
    Ok(match algo {
        Algo::Sha256 => run!(Sha256::new()),
        Algo::Sha1 => run!(Sha1::new()),
        Algo::Md5 => run!(Md5::new()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors_and_pasted_forms() {
        let p = std::env::temp_dir().join(format!("nl-verify-{}", std::process::id()));
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(hash_file(&p, Algo::Sha256).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hash_file(&p, Algo::Sha1).unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hash_file(&p, Algo::Md5).unwrap(), "900150983cd24fb0d6963f7d28e17f72");
        std::fs::remove_file(&p).unwrap();
        let (h, a) = parse("  SHA256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD  file.iso").unwrap();
        assert_eq!((h.len(), a), (64, Algo::Sha256));
        assert_eq!(parse("900150983cd24fb0d6963f7d28e17f72").unwrap().1, Algo::Md5);
        assert!(parse("not a hash").is_none());
        assert!(parse("abc123").is_none());
    }
}
