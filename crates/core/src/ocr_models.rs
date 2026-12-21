//! The PaddleOCR model files: where they live, how they are fetched once, and the
//! check that what is on disk is exactly what was published.
//!
//! Owns: the list of files with their SHA-256 sums, the download (through the
//! system `curl`, which ships with Windows 10 and later and with macOS and Linux,
//! so no HTTP or TLS crate is needed), and the checksum. Does not own: loading the
//! models (see `ocr_paddle.rs`).
//!
//! Models are Apache-2.0, official ONNX exports by PaddlePaddle from
//! https://huggingface.co/PaddlePaddle (the sums match the ones Darkline pins).
//! They are not bundled: 38 MB would triple the exe for people who never OCR.

use std::path::{Path, PathBuf};
use std::process::Command;

/// (file name on disk, Hugging Face repo, file in the repo, SHA-256).
const FILES: [(&str, &str, &str, &str); 5] = [
    ("det.onnx", "PP-OCRv6_small_det_onnx", "inference.onnx", "d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e"),
    ("det.yml", "PP-OCRv6_small_det_onnx", "inference.yml", "193f435274bf9f0b5f71a929bbfbcf148282df7e633b34e7c373e8f44741b516"),
    ("rec.onnx", "PP-OCRv6_small_rec_onnx", "inference.onnx", "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634"),
    ("rec.yml", "PP-OCRv6_small_rec_onnx", "inference.yml", "ab078671bb49f06228eadccd34f1bb501e157f7a047095ffb943ba81512c77d1"),
    ("ori.onnx", "PP-LCNet_x1_0_doc_ori_onnx", "inference.onnx", "af9a0a4f317ff0709ce752067807f819cb15d883f8ecad89f28df1c6ee2d9c92"),
];

/// True when every model file is present and has the right checksum.
pub fn present(dir: &Path) -> bool {
    FILES.iter().all(|f| sha256_file(&dir.join(f.0)).is_some_and(|h| h == f.3))
}

/// A cheap look (no checksums): every model file exists. `ensure` is what proves them.
pub fn looks_present(dir: &Path) -> bool {
    FILES.iter().all(|f| dir.join(f.0).is_file())
}

/// Download whatever is missing or damaged into `dir`. `say` is told what is happening.
pub fn ensure(dir: &Path, say: &dyn Fn(&str)) -> crate::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (n, (name, repo, remote, sum)) in FILES.into_iter().enumerate() {
        let dest = dir.join(name);
        if sha256_file(&dest).is_some_and(|h| h == sum) {
            continue;
        }
        say(&format!("Downloading models, file {} of {} ({repo})", n + 1, FILES.len()));
        let tmp = dir.join(format!("{name}.part"));
        let url = format!("https://huggingface.co/PaddlePaddle/{repo}/resolve/main/{remote}");
        let status = Command::new("curl").args(["-fL", "--silent", "--show-error", "--retry", "2", "-o"]).arg(&tmp).arg(&url).status().map_err(|e| format!("cannot run curl to download models: {e}"))?;
        if !status.success() {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("download of {url} failed").into());
        }
        if sha256_file(&tmp).as_deref() != Some(sum) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("{name}: checksum does not match what was published; not using it").into());
        }
        std::fs::rename(&tmp, &dest)?;
    }
    Ok(())
}

/// Where models go: `SLATER_MODELS` if set, else `%LOCALAPPDATA%\\Slater\\models` on Windows
/// and `~/.local/state/slater/models` elsewhere (beside the log, see the app's `log.rs`).
pub fn default_dir() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    var("SLATER_MODELS").or_else(|| var("LOCALAPPDATA").map(|d| d.join("Slater").join("models"))).or_else(|| var("HOME").map(|h| h.join(".local/state/slater/models")))
}

fn sha256_file(p: &Path) -> Option<String> {
    Some(sha256(&std::fs::read(p).ok()?).iter().map(|b| format!("{b:02x}")).collect())
}

/// SHA-256 (FIPS 180-4), written out here to avoid a dependency for one use.
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&(data.len() as u64 * 8).to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, c) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    let mut out = [0u8; 32];
    for (i, x) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::sha256;

    fn hex(b: [u8; 32]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn sha256_matches_the_published_test_vectors() {
        assert_eq!(hex(sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        // 56 bytes: the padding spills into a second block.
        assert_eq!(hex(sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
    }
}
