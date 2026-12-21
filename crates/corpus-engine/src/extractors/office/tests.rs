// SPDX-License-Identifier: AGPL-3.0-or-later
//! Office files made here part by part, each holding one thing a careless
//! reader loses or gets wrong.

use std::io::Write as _;

use super::*;

/// A zip of these parts, at a path that lives as long as the folder.
pub(crate) fn file(dir: &Path, name: &str, parts: &[(&str, &str)]) -> std::path::PathBuf {
    let path = dir.join(name);
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    for (part, xml) in parts {
        zip.start_file(*part, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

const W: &str = r#"xmlns:w="w" xmlns:r="r" xmlns:mc="mc""#;

fn word(body: &str, more: &[(&str, &str)]) -> String {
    let dir = tempfile::tempdir().unwrap();
    let document = format!("<w:document {W}><w:body>{body}</w:body></w:document>");
    let mut parts = vec![(super::word::MAIN, document.as_str())];
    parts.extend_from_slice(more);
    super::word::text(&file(dir.path(), "a.docx", &parts)).unwrap()
}

fn p(props: &str, text: &str) -> String {
    format!("<w:p><w:pPr>{props}</w:pPr><w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r></w:p>")
}

/// Word stores a clause's rule and not its number. The heading takes level 0
/// of the outline through its style, the clauses levels 1 and 2 themselves.
#[test]
fn a_contract_s_clause_numbers_are_read_as_word_shows_them() {
    let styles = format!(
        r#"<w:styles {W}>
        <w:style w:styleId="Clause"><w:name w:val="heading 1"/>
          <w:pPr><w:numPr><w:numId w:val="3"/></w:numPr></w:pPr></w:style>
        <w:style w:styleId="Kop"><w:name w:val="My heading"/><w:basedOn w:val="Clause"/></w:style>
        </w:styles>"#
    );
    let numbering = format!(
        r#"<w:numbering {W}><w:abstractNum w:abstractNumId="0">
        <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
        <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1.%2"/></w:lvl>
        <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="(%3)"/></w:lvl>
        </w:abstractNum>
        <w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/></w:lvl></w:abstractNum>
        <w:num w:numId="3"><w:abstractNumId w:val="0"/></w:num>
        <w:num w:numId="4"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#
    );
    let list = |id: u8, level: u8| {
        format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{id}"/></w:numPr>"#)
    };
    let body = [
        p(r#"<w:pStyle w:val="Clause"/>"#, "Term"),
        p(&list(3, 1), "It starts in May."),
        p(r#"<w:pStyle w:val="Kop"/>"#, "Ending it"),
        p(&list(3, 1), "Either side may end it:"),
        p(&list(3, 2), "on notice;"),
        p(&list(3, 2), "for a breach."),
        p(&list(3, 1), "Notice is 60 days."),
        p(&list(4, 0), "a loose point"),
        p(
            r#"<w:pStyle w:val="Clause"/><w:numPr><w:numId w:val="0"/></w:numPr>"#,
            "Unnumbered",
        ),
    ]
    .concat();
    assert_eq!(
        word(
            &body,
            &[
                ("word/styles.xml", styles.as_str()),
                ("word/numbering.xml", numbering.as_str())
            ]
        )
        .split("\n\n")
        .collect::<Vec<_>>(),
        vec![
            "# 1. Term",
            "1.1 It starts in May.",
            "# 2. Ending it",
            "2.1 Either side may end it:",
            "(a) on notice;",
            "(b) for a breach.",
            "2.2 Notice is 60 days.",
            "- a loose point",
            "# Unnumbered",
        ]
    );
}

#[test]
fn a_tracked_change_is_read_as_accepted_and_what_is_outside_the_page_is_said() {
    let body = r#"<w:p><w:r><w:t xml:space="preserve">The fee is </w:t></w:r>
        <w:del><w:r><w:delText>$900</w:delText></w:r></w:del>
        <w:ins><w:r><w:t>$950</w:t></w:r></w:ins>
        <w:r><w:footnoteReference w:id="2"/></w:r><w:r><w:commentReference w:id="0"/></w:r></w:p>
        <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Part</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Price</w:t></w:r></w:p></w:tc></w:tr>
        <w:tr><w:tc><w:p><w:r><w:t>Hinge</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>4.20</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
        <w:p><w:r><mc:AlternateContent><mc:Choice><w:txbxContent><w:p><w:r><w:t>Boxed</w:t></w:r></w:p></w:txbxContent></mc:Choice>
        <mc:Fallback><w:txbxContent><w:p><w:r><w:t>Boxed</w:t></w:r></w:p></w:txbxContent></mc:Fallback></mc:AlternateContent></w:r></w:p>"#;
    let notes = format!(
        r#"<w:footnotes {W}><w:footnote w:id="0" w:type="separator"><w:p><w:r><w:t>x</w:t></w:r></w:p></w:footnote>
        <w:footnote w:id="2"><w:p><w:r><w:t>Before tax.</w:t></w:r></w:p></w:footnote></w:footnotes>"#
    );
    let comments = format!(
        r#"<w:comments {W}><w:comment w:id="0" w:author="Ines" w:date="2024-03-02T10:00:00Z"><w:p><w:r><w:t>Too high?</w:t></w:r></w:p></w:comment></w:comments>"#
    );
    let rels = r#"<Relationships><Relationship Id="rId1" Target="header1.xml"/></Relationships>"#;
    let header = format!(r#"<w:hdr {W}><w:p><w:r><w:t>DRAFT 2</w:t></w:r></w:p></w:hdr>"#);
    assert_eq!(
        word(
            body,
            &[
                ("word/footnotes.xml", notes.as_str()),
                ("word/comments.xml", comments.as_str()),
                ("word/_rels/document.xml.rels", rels),
                ("word/header1.xml", header.as_str()),
            ]
        )
        .split("\n\n")
        .collect::<Vec<_>>(),
        vec![
            "The fee is $950 [note 2] [comment 0]",
            "Part | Price\nHinge | 4.20",
            "Boxed",
            "[note 2] Before tax.",
            "[comment 0] Ines, 2024-03-02: Too high?",
            "[page header or footer] DRAFT 2",
        ]
    );
}

#[test]
fn a_sheet_s_dates_percentages_and_gaps_are_read_as_shown() {
    let dir = tempfile::tempdir().unwrap();
    let book = r#"<workbook xmlns:r="r"><sheets><sheet name="Orders" sheetId="1" r:id="rId1"/>
        <sheet name="Blank" sheetId="2" r:id="rId2"/></sheets></workbook>"#;
    let rels = r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/>
        <Relationship Id="rId2" Target="/xl/worksheets/sheet2.xml"/></Relationships>"#;
    let strings = "<sst><si><t>Part</t></si><si><r><t>Or</t></r><r><t>dered</t></r></si>\
        <si><t>Share</t></si><si><t>Paid</t></si><si><t>Hinge</t></si><si><t>Orders 2023</t></si></sst>";
    let styles = r#"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="[$-409]d\-mmm\-yy;@"/>
        <numFmt numFmtId="165" formatCode="&quot;due &quot;0.0"/></numFmts>
        <cellXfs><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="9"/><xf numFmtId="165"/></cellXfs></styleSheet>"#;
    let sheet = r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>5</v></c></row>
        <row r="3"><c r="A3" t="s"><v>0</v></c><c r="B3" t="s"><v>1</v></c><c r="C3" t="s"><v>2</v></c><c r="D3" t="s"><v>3</v></c></row>
        <row r="4"><c r="A4" t="s"><v>4</v></c><c r="B4" s="1"><v>45020</v></c><c r="D4" s="3"><v>0.30000000000000004</v></c></row>
        <row r="5"><c r="A5" t="inlineStr"><is><t>Bolt</t></is></c><c r="C5" s="2"><v>0.15</v></c><c r="D5"><f>D4*2</f></c></row>
        </sheetData></worksheet>"#;
    let path = file(
        dir.path(),
        "a.xlsx",
        &[
            (super::sheet::MAIN, book),
            ("xl/_rels/workbook.xml.rels", rels),
            ("xl/sharedStrings.xml", strings),
            ("xl/styles.xml", styles),
            ("xl/worksheets/sheet1.xml", sheet),
            (
                "xl/worksheets/sheet2.xml",
                "<worksheet><sheetData/></worksheet>",
            ),
        ],
    );
    assert_eq!(
        super::sheet::sheets(&path).unwrap(),
        vec![(
            "Orders".to_string(),
            "Orders 2023\nPart | Ordered | Share | Paid\n\
             Part: Hinge | Ordered: 2023-04-04 | Paid: 0.3\n\
             Part: Bolt | Share: 15% | Paid: =D4*2"
                .to_string()
        )]
    );
}

/// The slides' files are numbered in the order they were made, not shown.
#[test]
fn slides_are_read_in_the_order_they_are_shown_with_their_notes() {
    let dir = tempfile::tempdir().unwrap();
    let slide = |text: &str| {
        format!(
            r#"<p:sld xmlns:p="p" xmlns:a="a"><p:sp><p:txBody><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp></p:sld>"#
        )
    };
    let notes = r#"<p:notes xmlns:p="p" xmlns:a="a">
        <p:sp><p:nvPr><p:ph type="sldNum"/></p:nvPr><p:txBody><a:p><a:fld><a:t>1</a:t></a:fld></a:p></p:txBody></p:sp>
        <p:sp><p:nvPr><p:ph type="body"/></p:nvPr><p:txBody><a:p><a:r><a:t>Say it slowly.</a:t></a:r></a:p></p:txBody></p:sp></p:notes>"#;
    let path = file(
        dir.path(),
        "a.pptx",
        &[
            (
                super::slides::MAIN,
                r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="256" r:id="rId9"/><p:sldId id="257" r:id="rId2"/></p:sldIdLst></p:presentation>"#,
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                r#"<Relationships><Relationship Id="rId2" Target="slides/slide1.xml"/><Relationship Id="rId9" Target="slides/slide2.xml"/></Relationships>"#,
            ),
            ("ppt/slides/slide1.xml", &slide("Costs")),
            ("ppt/slides/slide2.xml", &slide("Welcome")),
            (
                "ppt/slides/_rels/slide2.xml.rels",
                r#"<Relationships><Relationship Id="rId1" Target="../notesSlides/notesSlide1.xml"/></Relationships>"#,
            ),
            ("ppt/notesSlides/notesSlide1.xml", notes),
        ],
    );
    assert_eq!(
        super::slides::slides(&path).unwrap(),
        vec!["Welcome\n\nSpeaker notes: Say it slowly.", "Costs"]
    );
}

#[test]
fn a_file_that_is_not_what_its_name_says_is_refused_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let locked = dir.path().join("locked.docx");
    std::fs::write(&locked, b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1 and more").unwrap();
    let why = super::word::text(&locked).unwrap_err().to_string();
    assert!(why.contains("password"), "{why}");
    let other = file(dir.path(), "other.docx", &[("readme.txt", "hello")]);
    let why = super::word::text(&other).unwrap_err().to_string();
    assert!(why.contains("holds no word/document.xml"), "{why}");
    let deep = format!("<w:document {W}>{}", "<w:p>".repeat(100_000));
    let deep = file(dir.path(), "deep.docx", &[(super::word::MAIN, &deep)]);
    let why = super::word::text(&deep).unwrap_err().to_string();
    assert!(why.contains("nested deeper"), "{why}");
}
