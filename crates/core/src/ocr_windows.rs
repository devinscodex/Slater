//! The Windows recogniser: `Windows.Media.Ocr`, built into Windows 10 and 11, so
//! nothing is downloaded. It reads the languages whose OCR component is installed
//! (the user's display languages as a rule) and gives words with boxes.
//!
//! The way of calling it follows Darkline's `crates/ocr/src/windows.rs` (MIT or
//! Apache-2.0; see THIRD_PARTY.md), cut down to what Slater needs.

use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

use crate::doc::Image;
use crate::ocr::Word;

fn platform(e: windows::core::Error) -> Box<dyn std::error::Error> {
    format!("Windows OCR: {}", e.message()).into()
}

/// Read the words in `img`. Images larger than the recogniser accepts are not
/// resized here; `ocr_pdf` renders at a scale that stays under the limit.
pub fn recognize(img: &Image) -> crate::Result<Vec<Word>> {
    // Needed on a thread with no window (the command line); a repeat or a thread that
    // was set up another way answers with a harmless error.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| "Windows has no OCR language installed for your profile")?;
    let max = OcrEngine::MaxImageDimension().map_err(platform)? as usize;
    if img.width > max || img.height > max {
        return Err(format!("page image {}x{} is larger than Windows OCR accepts ({max})", img.width, img.height).into());
    }
    let mut bgra = Vec::with_capacity(img.rgba.len());
    for px in img.rgba.chunks_exact(4) {
        bgra.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    let writer = DataWriter::new().map_err(platform)?;
    writer.WriteBytes(&bgra).map_err(platform)?;
    let buffer = writer.DetachBuffer().map_err(platform)?;
    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&buffer, BitmapPixelFormat::Bgra8, img.width as i32, img.height as i32, BitmapAlphaMode::Ignore)
        .map_err(platform)?;
    let result = engine.RecognizeAsync(&bitmap).map_err(platform)?.join().map_err(platform)?;
    let mut words = Vec::new();
    for line in result.Lines().map_err(platform)? {
        for w in line.Words().map_err(platform)? {
            let r = w.BoundingRect().map_err(platform)?;
            words.push(Word { text: w.Text().map_err(platform)?.to_string(), rect: [r.X, r.Y, r.Width, r.Height] });
        }
    }
    Ok(words)
}
