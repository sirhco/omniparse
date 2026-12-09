use std::fs::File;
use std::io::Write;
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("Creating Phase 3 test fixtures...");

    create_sample_ods()?;
    create_sample_odp()?;

    println!("All Phase 3 test fixtures created successfully!");
    Ok(())
}

fn create_sample_ods() -> Result<(), Box<dyn std::error::Error>> {
    println!("Creating sample.ods...");

    let file = File::create("test_data/document/sample.ods")?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // mimetype (must be first and uncompressed)
    let uncompressed = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", uncompressed)?;
    zip.write_all(b"application/vnd.oasis.opendocument.spreadsheet")?;

    // META-INF/manifest.xml
    zip.start_file("META-INF/manifest.xml", options)?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
<manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/>
<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
<manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#)?;

    // meta.xml
    zip.start_file("meta.xml", options)?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" 
                      xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0"
                      xmlns:dc="http://purl.org/dc/elements/1.1/">
<office:meta>
<dc:creator>Test Author</dc:creator>
<dc:title>Sample ODS Spreadsheet</dc:title>
<dc:subject>Test Subject</dc:subject>
<meta:creation-date>2024-01-15T00:00:00</meta:creation-date>
</office:meta>
</office:document-meta>"#,
    )?;

    // content.xml with multiple tables
    zip.start_file("content.xml", options)?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
                         xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
                         xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
<office:body>
<office:spreadsheet>
<table:table table:name="Sheet1">
<table:table-row>
<table:table-cell office:value-type="string"><text:p>Name</text:p></table:table-cell>
<table:table-cell office:value-type="string"><text:p>Age</text:p></table:table-cell>
<table:table-cell office:value-type="string"><text:p>City</text:p></table:table-cell>
</table:table-row>
<table:table-row>
<table:table-cell office:value-type="string"><text:p>Alice</text:p></table:table-cell>
<table:table-cell office:value-type="float" office:value="30"><text:p>30</text:p></table:table-cell>
<table:table-cell office:value-type="string"><text:p>New York</text:p></table:table-cell>
</table:table-row>
<table:table-row>
<table:table-cell office:value-type="string"><text:p>Bob</text:p></table:table-cell>
<table:table-cell office:value-type="float" office:value="25"><text:p>25</text:p></table:table-cell>
<table:table-cell office:value-type="string"><text:p>San Francisco</text:p></table:table-cell>
</table:table-row>
</table:table>
<table:table table:name="Sheet2">
<table:table-row>
<table:table-cell office:value-type="string"><text:p>Product</text:p></table:table-cell>
<table:table-cell office:value-type="string"><text:p>Price</text:p></table:table-cell>
</table:table-row>
<table:table-row>
<table:table-cell office:value-type="string"><text:p>Widget</text:p></table:table-cell>
<table:table-cell office:value-type="float" office:value="19.99"><text:p>19.99</text:p></table:table-cell>
</table:table-row>
<table:table-row>
<table:table-cell office:value-type="string"><text:p>Gadget</text:p></table:table-cell>
<table:table-cell office:value-type="float" office:value="29.99"><text:p>29.99</text:p></table:table-cell>
</table:table-row>
</table:table>
</office:spreadsheet>
</office:body>
</office:document-content>"#)?;

    zip.finish()?;
    println!("Created sample.ods");
    Ok(())
}

fn create_sample_odp() -> Result<(), Box<dyn std::error::Error>> {
    println!("Creating sample.odp...");

    let file = File::create("test_data/document/sample.odp")?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // mimetype (must be first and uncompressed)
    let uncompressed = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", uncompressed)?;
    zip.write_all(b"application/vnd.oasis.opendocument.presentation")?;

    // META-INF/manifest.xml
    zip.start_file("META-INF/manifest.xml", options)?;
    zip.write_all(br#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0">
<manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.presentation"/>
<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
<manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#)?;

    // meta.xml
    zip.start_file("meta.xml", options)?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" 
                      xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0"
                      xmlns:dc="http://purl.org/dc/elements/1.1/">
<office:meta>
<dc:creator>Test Presenter</dc:creator>
<dc:title>Test Presentation</dc:title>
<meta:creation-date>2024-01-01T00:00:00</meta:creation-date>
</office:meta>
</office:document-meta>"#,
    )?;

    // content.xml with multiple slides
    zip.start_file("content.xml", options)?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
                         xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
                         xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0">
<office:body>
<office:presentation>
<draw:page draw:name="Slide1">
<draw:frame>
<draw:text-box>
<text:p>Welcome to Our Presentation</text:p>
<text:p>Introduction to the topic</text:p>
</draw:text-box>
</draw:frame>
</draw:page>
<draw:page draw:name="Slide2">
<draw:frame>
<draw:text-box>
<text:p>Key Points</text:p>
<text:p>Point 1: Important information</text:p>
<text:p>Point 2: More details</text:p>
<text:p>Point 3: Conclusion</text:p>
</draw:text-box>
</draw:frame>
</draw:page>
<draw:page draw:name="Slide3">
<draw:frame>
<draw:text-box>
<text:p>Thank You</text:p>
<text:p>Questions?</text:p>
</draw:text-box>
</draw:frame>
</draw:page>
</office:presentation>
</office:body>
</office:document-content>"#,
    )?;

    zip.finish()?;
    println!("Created sample.odp");
    Ok(())
}
