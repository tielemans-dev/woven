use super::*;
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn fixture(files: &[(&str, &str)]) -> Vec<u8> {
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in
        std::iter::once(("[Content_Types].xml", "<Types/>")).chain(files.iter().copied())
    {
        out.start_file(name, SimpleFileOptions::default()).unwrap();
        out.write_all(data.as_bytes()).unwrap();
    }
    out.finish().unwrap().into_inner()
}
fn sample(ext: &str, files: &[(&str, &str)]) -> Document {
    let bytes = fixture(files);
    let sections = office::sections(&bytes, ext).unwrap();
    Document {
        name: format!("Sample.{ext}"),
        ext: ext.into(),
        sections,
        bytes,
    }
}
#[test]
fn edits_preserve_style_and_omit_hidden_word_content() {
    let doc = sample(
        "docx",
        &[(
            "word/document.xml",
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Work &amp; play</w:t></w:r><w:r><w:rPr><w:vanish/></w:rPr><w:t>Hidden</w:t></w:r></w:p></w:body></w:document>"#,
        )],
    );
    assert_eq!(doc.sections.len(), 1);
    assert_eq!(doc.sections[0].text, "Work & play");
    assert_eq!(doc.edited(&Edits::new()).unwrap(), doc.bytes);
    let changes = Edits::from([(0, " Spring <sun> & play ".into())]);
    let copy = doc.edited(&changes).unwrap();
    assert_eq!(
        office::sections(&copy, "docx").unwrap()[0].text,
        changes[&0]
    );
    assert!(doc.edited(&Edits::from([(0, "\0".into())])).is_err());
    assert!(doc.edited(&Edits::from([(1, "outside".into())])).is_err());
}
#[test]
fn visible_slides_follow_presentation_order_without_notes() {
    let deck = sample(
        "pptx",
        &[
            (
                "ppt/presentation.xml",
                r#"<p xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sldId r:id="b"/><sldId r:id="a"/><sldId r:id="c"/></p>"#,
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                r#"<Relationships><Relationship Id="a" Target="slides/slide1.xml"/><Relationship Id="b" Target="slides/slide2.xml"/><Relationship Id="c" Target="slides/slide3.xml"/></Relationships>"#,
            ),
            ("ppt/slides/slide1.xml", "<sld><r><t>Second</t></r></sld>"),
            ("ppt/slides/slide2.xml", "<sld><r><t>First</t></r></sld>"),
            (
                "ppt/slides/slide3.xml",
                "<sld show=\"0\"><r><t>Hidden</t></r></sld>",
            ),
            (
                "ppt/notesSlides/notesSlide1.xml",
                "<notes><r><t>Private</t></r></notes>",
            ),
        ],
    );
    let copy = deck.edited(&Edits::from([(1, "Updated".into())])).unwrap();
    let runs = office::sections(&copy, "pptx").unwrap();
    assert_eq!(
        runs.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
        ["First", "Updated"]
    );
}
#[test]
fn shared_string_edits_are_local_and_cannot_create_formulas() {
    let book = sample(
        "xlsx",
        &[
            (
                "xl/workbook.xml",
                r#"<workbook xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Budget" r:id="a"/><sheet name="Private" r:id="b" state="veryHidden"/></sheets><calcPr fullCalcOnLoad="0"/></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships><Relationship Id="a" Target="/xl/worksheets/sheet1.xml"/><Relationship Id="b" Target="worksheets/sheet2.xml"/></Relationships>"#,
            ),
            ("xl/sharedStrings.xml", "<sst><si><t>Title</t></si></sst>"),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><cols><col min="5" max="6" hidden="1"/></cols><sheetData><row><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>0</v></c><c r="C1"><v>1</v></c><c r="D1"><f>C1+1</f><v>2</v></c><c r="E1"><v>9</v></c></row><row hidden="1"><c r="B2"><v>97</v></c></row></sheetData></worksheet>"#,
            ),
            (
                "xl/worksheets/sheet2.xml",
                r#"<worksheet><sheetData><row><c r="A1"><v>55</v></c></row></sheetData></worksheet>"#,
            ),
        ],
    );
    assert_eq!(book.sections.len(), 4);
    assert!(book.sections[3].locked());
    for x in ["=$A1", "NaN", "-inf", "1e9999", ""] {
        assert!(book.sections[2].check(x).is_err());
    }
    assert!(book.edited(&Edits::from([(3, "99".into())])).is_err());
    let copy = book
        .edited(&Edits::from([(0, "=1+1".into()), (2, "4.25".into())]))
        .unwrap();
    let out = office::sections(&copy, "xlsx").unwrap();
    assert!(!out[0].locked());
    assert_eq!(
        out.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
        ["=1+1", "Title", "4.25", "=C1+1"]
    );
    assert!(out[3].locked());
}

#[test]
fn protected_unsafe_and_malformed_packages_are_declined() {
    for (name, part) in [
        ("word/vbaProject.bin", "code"),
        ("../payload", "unsafe"),
        ("word/embeddings/item.bin", "embedded"),
        (
            "word/settings.xml",
            "<settings><documentProtection/></settings>",
        ),
        (
            "_rels/.rels",
            r#"<R><Relationship Type="https://example.test/attachedTemplate"/></R>"#,
        ),
        ("_xmlsignatures/sig1.xml", "sig"),
        ("WORD/DOCUMENT.XML", "<other/>"),
    ] {
        let bytes = fixture(&[
            ("word/document.xml", "<document><body/></document>"),
            (name, part),
        ]);
        assert!(office::sections(&bytes, "docx").is_err(), "{name}");
    }
    for body in [
        "<doc",
        "<!DOCTYPE d [<!ENTITY x 'test'>]><document><body/></document>",
    ] {
        assert!(office::sections(&fixture(&[("word/document.xml", body)]), "docx").is_err());
    }
    assert!(office::sections(b"not a zip", "docx").is_err());
    #[cfg(target_os = "macos")]
    assert!(pdf::pages(b"not a PDF").is_err());
}
