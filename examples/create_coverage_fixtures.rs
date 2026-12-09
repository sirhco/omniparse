//! Generates the hand-authored fixtures used by `tests/fixture_coverage_test.rs`
//! for formats that the other `create_*_fixtures` examples don't cover:
//! HTML, CSS, RTF, Markdown, SVG, WebP and MP3.
//!
//! Run from the repository root:
//!
//! ```sh
//! cargo run --example create_coverage_fixtures
//! ```
//!
//! The binary fixtures (WebP, MP3) are written with the same crates the
//! parsers read them with, so the output is deterministic.

use std::fs;
use std::path::Path;

const HTML: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>Omniparse Sample Page</title>
  <meta name="description" content="A sample HTML page for omniparse tests">
  <meta name="author" content="Test Author">
  <meta name="keywords" content="omniparse, html, fixture">
  <meta property="og:title" content="Sample OG Title">
  <meta name="twitter:card" content="summary">
  <link rel="canonical" href="https://example.com/sample">
  <style>body { color: red; }</style>
  <script>console.log("should not appear in text");</script>
</head>
<body>
  <h1>Main Heading</h1>
  <p>First paragraph of sample HTML content.</p>
  <h2>Section One</h2>
  <p>Second paragraph with a <a href="https://example.com">link</a>.</p>
  <h2>Section Two</h2>
  <ul><li>List item alpha</li><li>List item beta</li></ul>
</body>
</html>
"#;

const CSS: &str = r#"@import url("base.css");

/* Sample stylesheet for omniparse tests */
body {
  font-family: sans-serif;
  color: #333;
}

h1, h2 {
  margin: 0;
}

.container > .item {
  padding: 4px;
}
"#;

const RTF: &str = r"{\rtf1\ansi\deff0
{\fonttbl{\f0 Times New Roman;}}
{\info{\title Sample RTF Document}{\author Test Author}{\subject Fixture Subject}}
\f0\fs24 Hello from the sample RTF document.\par
Second line of RTF text.\par
}
";

const MARKDOWN: &str = r#"# Sample Markdown

An introductory paragraph for the markdown fixture.

## Details

- first bullet
- second bullet

```rust
fn main() {}
```

See [the docs](https://example.com/docs).
"#;

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100" width="200" height="100">
  <title>Sample SVG</title>
  <desc>An SVG fixture for omniparse tests.</desc>
  <rect x="10" y="10" width="50" height="50"/>
  <circle cx="120" cy="40" r="20"/>
  <text x="10" y="90">fixture label</text>
</svg>
"#;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all("test_data/text")?;
    fs::create_dir_all("test_data/image")?;
    fs::create_dir_all("test_data/audio")?;

    write("test_data/text/sample.html", HTML.as_bytes())?;
    write("test_data/text/sample.css", CSS.as_bytes())?;
    write("test_data/text/sample.rtf", RTF.as_bytes())?;
    write("test_data/text/sample.md", MARKDOWN.as_bytes())?;
    write("test_data/image/sample.svg", SVG.as_bytes())?;
    write("test_data/image/sample.webp", &webp()?)?;
    write("test_data/audio/sample.mp3", &mp3()?)?;

    println!("Coverage fixtures created.");
    Ok(())
}

fn write(path: &str, bytes: &[u8]) -> std::io::Result<()> {
    fs::write(Path::new(path), bytes)?;
    println!("Created {path} ({} bytes)", bytes.len());
    Ok(())
}

/// A 16x12 solid-colour lossless WebP.
fn webp() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    use image::{DynamicImage, Rgba, RgbaImage};
    let img = DynamicImage::ImageRgba8(RgbaImage::from_pixel(16, 12, Rgba([0, 128, 255, 255])));
    let mut buf = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut buf),
        image::ImageFormat::WebP,
    )?;
    Ok(buf)
}

/// An ID3v2.4 tag followed by a single silent MPEG-1 Layer III frame.
fn mp3() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    use id3::{Tag, TagLike, Version};
    let mut tag = Tag::new();
    tag.set_title("Sample Track");
    tag.set_artist("Test Artist");
    tag.set_album("Fixture Album");
    tag.set_year(2024);

    let mut buf = Vec::new();
    tag.write_to(&mut buf, Version::Id3v24)?;

    // MPEG-1 Layer III, 128 kbps, 44.1 kHz, no padding: 417-byte frame.
    let mut frame = vec![0u8; 417];
    frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
    buf.extend_from_slice(&frame);
    Ok(buf)
}
