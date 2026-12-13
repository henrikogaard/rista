use super::{prepare, save, tests::style, ExportError, Format, Options, Output, Paper};
use resvg::usvg::roxmltree::Document;
use std::{collections::HashMap, fs, path::Path};

const NOTE: &str = r#"---
title: private-metadata
...
# A & B

%% private-comment
![hidden](private.png) %%

<!-- private-html -->
[Visible](https://example.org/?a=1&b=2) [[Private|Label]] ![[Private]] [unsafe](javascript:bad)
[Later](#next)
[Coffee](#caf%C3%A9) [Literal](#a%2520b) [Snow](#100%雪)

- [x] Done
- [ ] Open

4. First
5. Second

> [!TIP] Take **care**

| Head | Value |
| --- | --- |
| Item | 24 |

## A & B

## Next

### [[private-target|Summary]]

## Café

## A%20B

## 100%雪

```rust
let a = x < y;
```

Inline $x^2$ and `%%literal%%`.

```mermaid
graph LR; A-->B
```
"#;

fn render(format: Format) -> Vec<u8> {
    let mut look = style();
    look.typography.heading_sizes = Some(vec![Some(32.)]);
    let options = Options {
        format,
        paper: Paper::Letter,
        margin_mm: 25.4,
        ..Default::default()
    };
    let result = prepare(
        NOTE,
        Path::new("/vault/Fjord & Field.md"),
        None,
        &[],
        &look,
        options,
    )
    .unwrap();
    let bytes = match result {
        Output::Print(s) => s.into_bytes(),
        Output::File(bytes) => bytes,
    };
    let text = String::from_utf8_lossy(&bytes);
    for secret in ["private-", "javascript:", "/vault/", "Private"] {
        assert!(!text.contains(secret), "{secret}")
    }
    for expected in [
        "%%literal%%",
        "Label",
        "Embed omitted",
        "☑ Done",
        "☐ Open",
        "let a = x &lt; y;",
        "https://example.org/?a=1&amp;b=2",
    ] {
        assert!(text.contains(expected), "{expected}");
    }
    bytes
}

#[test]
fn export_offline_note_and_print_source_share_the_same_structure() {
    for format in [Format::Pdf, Format::Html] {
        let html = String::from_utf8(render(format)).unwrap();
        assert_eq!(html.matches("data:image/png;base64,").count(), 2);
        for expected in [
            "<title>Fjord &amp; Field</title>",
            "h1{font-size:32px",
            r##"href="#next""##,
            r##"href="#café""##,
            r#"id="café""#,
            r##"href="#a20b""##,
            r#"id="a20b""#,
            r##"href="#100雪""##,
            r#"id="100雪""#,
            r#"id="summary""#,
            r#"<ol start="4">"#,
            "<li><p>☑ Done",
            "<th>Head",
            "class=\"callout\"",
            "break-inside:avoid",
        ] {
            assert!(html.contains(expected), "{expected}");
        }
    }
}

// Read the stored entries independently, checking the directory offset, CRC and XML.
fn parts(bytes: &[u8]) -> HashMap<&str, &[u8]> {
    let end = &bytes[bytes.len() - 22..];
    assert!(end.starts_with(b"PK\x05\x06"));
    let u32_at =
        |b: &[u8], offset: usize| u32::from_le_bytes(b[offset..offset + 4].try_into().unwrap());
    let mut parts = HashMap::new();
    let mut pos = 0;
    while bytes[pos..].starts_with(b"PK\x03\x04") {
        let header = &bytes[pos..pos + 30];
        let len = u32_at(header, 18) as usize;
        let n = u16::from_le_bytes(header[26..28].try_into().unwrap()) as usize;
        let name = std::str::from_utf8(&bytes[pos + 30..pos + 30 + n]).unwrap();
        pos += 30 + n;
        let data = &bytes[pos..pos + len];
        assert_eq!(crc32fast::hash(data), u32_at(header, 14));
        if name.ends_with(".png") {
            assert!(data.starts_with(b"\x89PNG"));
        } else {
            Document::parse(std::str::from_utf8(data).unwrap()).unwrap();
        }
        assert!(parts.insert(name, data).is_none());
        pos += len;
    }
    assert_eq!(pos, u32_at(end, 16) as usize);
    assert!(bytes[pos..].starts_with(b"PK\x01\x02"));
    parts
}

#[test]
fn export_word_reflows_prose_but_keeps_hard_breaks_and_code_lines() {
    let Output::File(bytes) = prepare(
        "soft\nwrap  \nhard\n\n```\nfirst\nsecond\n```",
        Path::new("/vault/Note.md"),
        None,
        &[],
        &style(),
        Options {
            format: Format::Docx,
            ..Default::default()
        },
    )
    .unwrap() else {
        panic!()
    };
    let xml = std::str::from_utf8(parts(&bytes)["word/document.xml"]).unwrap();
    assert!(xml.contains("soft wrap"));
    assert_eq!(xml.matches("<w:br/>").count(), 2);
    assert!(xml.contains("first</w:t><w:br/>"));
}

#[test]
fn export_word_document_has_editable_blocks_links_and_embedded_drawings() {
    let bytes = render(Format::Docx);
    let parts = parts(&bytes);
    let xml = |name: &str| std::str::from_utf8(parts[name]).unwrap();
    let document = xml("word/document.xml");
    for expected in [
        "Heading1",
        "Heading2",
        "w:tblHeader",
        "w:tbl",
        "w:numPr",
        "<w:b/>",
        "<w:pBdr",
        "w:hyperlink",
        r#"w:anchor="Heading3""#,
        r#"w:anchor="Heading5""#,
        r#"w:anchor="Heading6""#,
        r#"w:anchor="Heading7""#,
        r#"<w:sz w:val="48""#,
        r#"w:top="1440""#,
        r#"w:w="12240""#,
    ] {
        assert!(document.contains(expected), "{expected}");
    }
    assert!(xml("word/numbering.xml").contains(r#"<w:start w:val="4""#));
    assert!(xml("word/styles.xml").contains(r#"<w:sz w:val="48""#));
    let rels = xml("word/_rels/document.xml.rels");
    assert_eq!(rels.matches("TargetMode=\"External\"").count(), 1);
    for id in [1, 2] {
        assert!(document.contains(&format!("r:embed=\"img{id}\"")));
        assert!(rels.contains(&format!("Target=\"media/{id}.png\"")));
        assert!(parts.contains_key(format!("word/media/{id}.png").as_str()));
    }
}

#[test]
fn export_rejects_escape_ambiguous_or_corrupt_assets_and_existing_outputs() {
    let dir = std::env::temp_dir().join(format!("rista-boundary-{}", std::process::id()));
    let root = dir.join("vault");
    let a = root.join("a/pic.png");
    let b = root.join("b/pic.png");
    let image = image::RgbaImage::new(120, 40);
    for path in [&a, &b] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        image.save(path).unwrap();
    }
    image.save(dir.join("outside.png")).unwrap();
    fs::write(root.join("bad.png"), b"not an image").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("outside.png"), root.join("link.png")).unwrap();
    let source = "![[pic.png]] ![escape](../outside.png) ![link](link.png) ![broken](bad.png)
![path](unknown/pic.png) ![net](//example.org/pic.png) ![url](file:///pic.png)
![chart|50](a/pic.png)";
    let Output::Print(html) = prepare(
        source,
        &root.join("Note.md"),
        Some(&root),
        &[a, b],
        &style(),
        Options::default(),
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(html.matches("<img").count(), 1);
    assert!(html.contains(r#"alt="chart" width="50""#));
    for format in [Format::Html, Format::Pdf, Format::Docx] {
        let target = root.join("Existing").with_extension(format.extension());
        fs::write(&target, b"original").unwrap();
        let signature: &[u8] = match format {
            Format::Pdf => b"%PDF-",
            Format::Html => b"<!doctype html>",
            Format::Docx => b"PK\x03\x04",
        };
        assert_eq!(save(&target, signature), Err(ExportError::Exists));
        assert_eq!(fs::read(target).unwrap(), b"original");
    }
    fs::remove_dir_all(dir).unwrap();
}
