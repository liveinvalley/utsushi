//! 32-bit BGRX pictures.

use std::fs::File;
use std::io::BufWriter;

use serde_json::json;

use super::log::Log;

/// True if every pixel is black. The fourth byte is ignored.
pub fn is_black(pixels: &[u8]) -> bool {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[..3] == [0, 0, 0])
}

/// Saves tightly packed pixels beside the log and logs the result.
pub fn save(log: &Log, prefix: &str, desktop: &str, width: u32, height: u32, pixels: &[u8]) {
    let safe: String = desktop
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let path = log.png_path(&format!("{prefix}-{safe}"));
    let rgb: Vec<u8> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0]])
        .collect();
    let write = || -> Result<(), png::EncodingError> {
        let mut encoder = png::Encoder::new(BufWriter::new(File::create(&path)?), width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&rgb)?;
        writer.finish()
    };
    let error = write().err().map(|e| e.to_string());
    log.write(
        "snapshot",
        json!({
            "file": path.file_name().map(|n| n.to_string_lossy()),
            "desktop": desktop,
            "width": width,
            "height": height,
            "black": is_black(pixels),
            "error": error,
        }),
    );
}

#[cfg(test)]
mod tests {
    #[test]
    fn black_ignores_the_fourth_byte() {
        assert!(super::is_black(&[0, 0, 0, 255, 0, 0, 0, 0]));
        assert!(!super::is_black(&[0, 0, 0, 255, 0, 1, 0, 0]));
    }
}
