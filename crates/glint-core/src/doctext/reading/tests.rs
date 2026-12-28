use super::*;
use crate::doctext::tests::zip;
use proptest::prelude::*;
use std::fmt::Write;
use std::path::PathBuf;

/// A folder for the documents of a test, which goes with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("glint-reading-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// A document named `name` with these `parts`.
    fn file(&self, name: &str, parts: &[(&str, &str)]) -> PathBuf {
        let path = self.0.join(name);
        zip(&path, parts);
        path
    }

    /// The Markdown of a document named `name` with these `parts`.
    fn read(&self, name: &str, parts: &[(&str, &str)]) -> String {
        let reading = read(&self.file(name, parts)).unwrap();
        assert!(!reading.more);
        reading.text
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the main part of the Word documents here refers to.
const WORD_RELATIONS: (&str, &str) = (
    "word/_rels/document.xml.rels",
    r#"<Relationships>
        <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
        <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="/word/numbering.xml"/>
        <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/>
        <Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/endnotes" Target="endnotes.xml"/>
        <Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/>
        <Relationship Id="rId6" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/a b?x=1&amp;y=(2)" TargetMode="External"/>
        <Relationship Id="rId7" Type="http://schemas.microsoft.com/office/2007/relationships/diagramData" Target="diagrams/data1.xml"/>
    </Relationships>"#,
);

/// The Markdown of a Word document with this `body`, and `parts` beside its main one.
fn word(test: &str, body: &str, parts: &[(&str, &str)]) -> String {
    let document = format!("<w:document><w:body>{body}<w:sectPr/></w:body></w:document>");
    let parts = [&[("word/document.xml", document.as_str()), WORD_RELATIONS], parts].concat();
    Scratch::new(test).read("a.docx", &parts)
}

/// A paragraph of `text`, with `properties`.
fn p(properties: &str, text: &str) -> String {
    format!("<w:p><w:pPr>{properties}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
}

/// The style `id` for a paragraph.
fn style(id: &str) -> String {
    format!(r#"<w:pStyle w:val="{id}"/>"#)
}

/// That a paragraph is an item of the list `list`, which is in `depth` others.
fn item(list: usize, depth: usize) -> String {
    format!(r#"<w:numPr><w:ilvl w:val="{depth}"/><w:numId w:val="{list}"/></w:numPr>"#)
}

#[test]
fn text_looks_as_it_does_in_word_and_says_what_it_says_there() {
    let body = r#"
        <w:p>
            <w:r><w:t xml:space="preserve">Plain, </w:t></w:r>
            <w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">bold </w:t></w:r>
            <w:r><w:rPr><w:b/><w:i w:val="true"/></w:rPr><w:t>and italic</w:t></w:r>
            <w:r><w:rPr><w:b w:val="0"/><w:u w:val="single"/></w:rPr><w:t xml:space="preserve"> underlined</w:t></w:r>
            <w:r><w:rPr><w:u w:val="none"/><w:strike/></w:rPr><w:t>struck</w:t></w:r>
        </w:p>
        <w:p><w:r><w:t>  *not* _Markdown_ [a](b) &lt;b&gt; a|b # $x$ ~~s~~ `c` 1:2 &amp;amp; C:\x  </w:t></w:r></w:p>
        <w:p><w:r><w:t>www.example.com, WWW.example.com, me@example.com</w:t></w:r></w:p>
        <w:p><w:r><w:t>1. Not a list</w:t></w:r></w:p>
        <w:p><w:r><w:t>2) nor this</w:t></w:r></w:p>
        <w:p><w:r><w:t>- nor that</w:t></w:r></w:p>
        <w:p><w:r><w:t>1.5 m</w:t></w:r><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:t>2</w:t></w:r>
            <w:r><w:t xml:space="preserve"> H</w:t></w:r><w:r><w:rPr><w:vertAlign w:val="subscript"/></w:rPr><w:t>2</w:t></w:r><w:r><w:t>O, the 1</w:t></w:r>
            <w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:t>st</w:t></w:r></w:p>
        <w:p><w:r><w:t>one</w:t><w:br/><w:t>two</w:t><w:br/><w:br/><w:t>four</w:t><w:br w:type="page"/><w:tab/><w:t>tab</w:t><w:br/></w:r></w:p>
        <w:p><w:r><w:sym w:font="Wingdings" w:char="F0FC"/><w:t xml:space="preserve"> done, 4</w:t><w:noBreakHyphen/><w:t>5</w:t></w:r>
            <w:r><w:rPr><w:rFonts w:ascii="Symbol" w:hAnsi="Symbol"/></w:rPr><w:t xml:space="preserve"> m = 1</w:t></w:r></w:p>
        <w:p><w:r><w:t>   </w:t></w:r></w:p>
        <w:p/>
        <w:p><w:r><w:t>粗</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>体</w:t></w:r><w:r><w:t>字</w:t></w:r></w:p>"#;
    let expected = [
        "Plain, <b>bold</b> <b><i>and italic</i></b> <u>underlined</u><s>struck</s>",
        r"\*not\* \_Markdown\_ \[a\](b) \<b\> a\|b \# \$x\$ \~\~s\~\~ \`c\` 1\:2 \&amp; C\:\\x",
        r"www\.example.com, WWW\.example.com, me\@example.com",
        r"1\. Not a list",
        r"2\) nor this",
        r"\- nor that",
        r"1\.5 m² H₂O, the 1st",
        "one<br>two<br><br>four tab",
        "✓ done, 4\u{2011}5 μ = 1",
        "粗<b>体</b>字",
    ];
    assert_eq!(word("looks", body, &[]), expected.join("\n\n"));
}

/// Word's styles, whose ids are in the language of the Word that wrote them.
const STYLES: (&str, &str) = (
    "word/styles.xml",
    r#"<w:styles>
        <w:style w:type="paragraph" w:styleId="a1"><w:name w:val="Title"/><w:rPr><w:b/></w:rPr></w:style>
        <w:style w:type="paragraph" w:styleId="1"><w:name w:val="heading 1"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>
        <w:style w:type="paragraph" w:styleId="2"><w:name w:val="heading 2"/><w:basedOn w:val="1"/></w:style>
        <w:style w:type="paragraph" w:styleId="20"><w:name w:val="Mine"/><w:basedOn w:val="2"/><w:pPr/></w:style>
        <w:style w:type="paragraph" w:styleId="TOC"><w:name w:val="TOC Heading"/><w:basedOn w:val="1"/><w:pPr><w:outlineLvl w:val="9"/></w:pPr></w:style>
        <w:style w:type="paragraph" w:styleId="10"><w:name w:val="toc 1"/></w:style>
        <w:style w:type="paragraph" w:styleId="quote"><w:name w:val="Quote"/><w:basedOn w:val="loop"/><w:rPr><w:i/></w:rPr></w:style>
        <w:style w:type="paragraph" w:styleId="loop"><w:name w:val="Loop"/><w:basedOn w:val="quote"/></w:style>
        <w:style w:type="paragraph" w:styleId="listed"><w:name w:val="List Bullet"/><w:pPr><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:style>
        <w:style w:type="character" w:styleId="strong"><w:name w:val="Strong"/><w:rPr><w:b/></w:rPr></w:style>
    </w:styles>"#,
);

#[test]
fn headings_are_known_by_the_names_of_their_styles_and_by_their_levels() {
    let contents = format!(
        r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/></w:docPartObj></w:sdtPr>
            <w:sdtContent>{}{}</w:sdtContent></w:sdt>"#,
        p(&style("TOC"), "Contents"),
        p(&style("10"), "One 1"),
    );
    let control = format!(
        "<w:sdt><w:sdtPr/><w:sdtContent>{}</w:sdtContent></w:sdt>",
        p("", "In a control")
    );
    let body = [
        p(&style("a1"), "The title"),
        contents,
        p(&style("10"), "Left out too 1"),
        p(&style("1"), "One"),
        p(&style("2"), "Two"),
        p(&style("20"), "Based on two"),
        p(r#"<w:outlineLvl w:val="7"/>"#, "Far down"),
        p(
            &format!(r#"{}<w:outlineLvl w:val="9"/>"#, style("1")),
            "Only looks like one",
        ),
        p(&style("quote"), "Said"),
        r#"<w:p><w:r><w:rPr><w:rStyle w:val="strong"/></w:rPr><w:t>Strong</w:t></w:r></w:p>"#.to_owned(),
        control,
    ];
    let expected = [
        "# The title",
        "# One",
        "## Two",
        "## Based on two",
        "###### Far down",
        "<b>Only looks like one</b>",
        "<i>Said</i>",
        "<b>Strong</b>",
        "In a control",
    ];
    assert_eq!(word("headings", &body.concat(), &[STYLES]), expected.join("\n\n"));
}

/// Bullets (1), letters in numbers (2, and 3 from another number on), and the numbers of a contract (4).
const NUMBERING: (&str, &str) = (
    "word/numbering.xml",
    r#"<w:numbering>
        <w:abstractNum w:abstractNumId="1">
            <w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/></w:lvl>
            <w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/><w:lvlText w:val="o"/></w:lvl>
        </w:abstractNum>
        <w:abstractNum w:abstractNumId="2">
            <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
            <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/></w:lvl>
            <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="-"/></w:lvl>
        </w:abstractNum>
        <w:abstractNum w:abstractNumId="3"><w:numStyleLink w:val="Contract"/></w:abstractNum>
        <w:abstractNum w:abstractNumId="4">
            <w:styleLink w:val="Contract"/>
            <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="§ %1"/></w:lvl>
            <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:isLgl/><w:lvlText w:val="%1.%2"/></w:lvl>
            <w:lvl w:ilvl="2"><w:start w:val="1"/><w:numFmt w:val="none"/><w:lvlText w:val=""/></w:lvl>
        </w:abstractNum>
        <w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num>
        <w:num w:numId="2"><w:abstractNumId w:val="2"/></w:num>
        <w:num w:numId="3"><w:abstractNumId w:val="2"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="4"/></w:lvlOverride></w:num>
        <w:num w:numId="4"><w:abstractNumId w:val="3"/></w:num>
    </w:numbering>"#,
);

#[test]
fn the_items_of_lists_have_the_numbers_that_word_gives_them() {
    let body = [
        p(&item(2, 0), "one"),
        p(&item(2, 1), "in one"),
        p(&item(2, 1), "in one too"),
        p(&item(2, 2), "deep"),
        p(&item(2, 0), "two"),
        // It is counted, though there is nothing to show.
        p(&item(2, 0), ""),
        p(&item(2, 1), "in the empty one"),
        p(&item(2, 0), "four"),
        p("", "Between"),
        p(&item(2, 0), "five"),
        p(&item(3, 0), "four, anew"),
        p(&item(3, 0), "five"),
        p(&item(1, 0), "bullet"),
        p(&item(1, 1), "in it"),
        p(&item(1, 0), "- a sign"),
        p(&style("listed"), "by its style"),
        p(&[style("listed"), item(0, 0)].concat(), "None"),
    ];
    let expected = r"1. one

   a) in one

   b) in one too
   - deep
2. two

   a) in the empty one

4) four

Between

5. five

4) four, anew
5) five

- bullet
  - in it
- \- a sign
- by its style

None";
    assert_eq!(word("lists", &body.concat(), &[STYLES, NUMBERING]), expected);
}

#[test]
fn a_contract_has_the_numbers_of_its_headings_and_clauses() {
    let body = [
        p(&[style("1"), item(4, 0)].concat(), "Scope"),
        p(&item(4, 1), "The first clause."),
        p(&item(4, 1), "The second."),
        p(&item(4, 2), "Its text."),
        p(&[style("1"), item(4, 0)].concat(), "Terms"),
        p(&item(4, 1), "Another."),
    ];
    let expected = [
        "# § I Scope",
        r"1\.1 The first clause.",
        r"1\.2 The second.",
        "Its text.",
        "# § II Terms",
        r"2\.1 Another.",
    ];
    assert_eq!(
        word("contract", &body.concat(), &[STYLES, NUMBERING]),
        expected.join("\n\n")
    );
}

#[test]
fn what_was_deleted_or_is_hidden_or_only_makes_a_field_is_left_out() {
    let body = r#"
        <w:p>
            <w:r><w:t>Kept</w:t></w:r>
            <w:del><w:r><w:delText>deleted</w:delText><w:t>deleted</w:t></w:r></w:del>
            <w:moveFrom><w:r><w:t>moved away</w:t></w:r></w:moveFrom>
            <w:ins><w:r><w:t>, inserted</w:t></w:r></w:ins>
            <w:r><w:rPr><w:vanish/></w:rPr><w:t>hidden</w:t></w:r>
            <w:commentRangeStart/><w:proofErr/>
            <w:smartTag><w:r><w:t>, tagged</w:t></w:r></w:smartTag>
            <w:r><w:fldChar w:fldCharType="begin"/></w:r>
            <w:r><w:instrText>IF</w:instrText></w:r>
            <w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r>
            <w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>7</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>
            <w:r><w:fldChar w:fldCharType="separate"/></w:r>
            <w:r><w:t>, shown</w:t></w:r>
            <w:r><w:fldChar w:fldCharType="end"/></w:r>
            <w:fldSimple w:instr="DATE"><w:r><w:t>, today</w:t></w:r></w:fldSimple>
        </w:p>"#;
    assert_eq!(word("left-out", body, &[]), "Kept, inserted, tagged, shown, today");
}

#[test]
fn links_notes_pictures_and_boxes_are_where_they_are_in_the_text() {
    let body = r#"
        <w:p>
            <w:hyperlink r:id="rId6"><w:r><w:rPr><w:u/></w:rPr><w:t>The site</w:t></w:r></w:hyperlink>
            <w:r><w:t>, </w:t></w:r>
            <w:hyperlink w:anchor="here"><w:r><w:t>a place here</w:t></w:r></w:hyperlink>
            <w:hyperlink r:id="rId6"/>
            <w:r><w:endnoteReference w:id="2"/></w:r>
            <w:r><w:t> and</w:t><w:footnoteReference w:id="2"/></w:r>
            <w:r><w:footnoteReference w:id="3"/></w:r>
        </w:p>
        <w:p><w:r>
            <mc:AlternateContent>
                <mc:Choice><w:drawing><wp:inline>
                    <wp:extent cx="1905000" cy="952500"/><wp:docPr id="1" name="Picture 1" descr="A &quot;cat&quot; | dog"/>
                    <a:graphic><a:graphicData><pic:pic>
                        <pic:nvPicPr><pic:cNvPr id="0" name="x.png" descr=""/></pic:nvPicPr>
                        <pic:blipFill><a:blip r:embed="rId5"/></pic:blipFill>
                    </pic:pic></a:graphicData></a:graphic>
                </wp:inline></w:drawing></mc:Choice>
                <mc:Fallback><w:pict><v:imagedata r:id="rId5"/></w:pict></mc:Fallback>
            </mc:AlternateContent>
        </w:r></w:p>
        <w:p>
            <w:r><w:pict><v:shape><v:imagedata r:id="rId5"/><v:textbox><w:txbxContent><w:p><w:r><w:t>In a box</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r>
            <w:r><w:t>Beside it</w:t></w:r>
        </w:p>
        <w:p><w:r><w:drawing><a:graphicData><dgm:relIds r:dm="rId7" r:lo="rId8"/></a:graphicData></w:drawing></w:r></w:p>
        <w:p><m:oMath><m:r><m:t>E=m</m:t></m:r><m:sSup><m:e><m:r><m:t>c</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup></m:oMath></w:p>"#;
    let notes = [
        (
            "word/footnotes.xml",
            r#"<w:footnotes><w:footnote w:id="0"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>
                <w:footnote w:id="2"><w:p><w:r><w:footnoteRef/><w:t> A note.</w:t></w:r></w:p><w:p><w:r><w:t>Its end.</w:t></w:r></w:p></w:footnote></w:footnotes>"#,
        ),
        (
            "word/endnotes.xml",
            r#"<w:endnotes><w:endnote w:id="2"><w:p><w:hyperlink r:id="rId1"><w:r><w:t>At the end.</w:t></w:r></w:hyperlink></w:p></w:endnote></w:endnotes>"#,
        ),
        (
            "word/_rels/endnotes.xml.rels",
            r#"<Relationships><Relationship Id="rId1" Type="x/hyperlink" Target="mailto:me@example.com" TargetMode="External"/></Relationships>"#,
        ),
        (
            "word/diagrams/data1.xml",
            "<dgm:dataModel><dgm:pt><dgm:t><a:p><a:r><a:t>First</a:t></a:r></a:p></dgm:t></dgm:pt><dgm:pt><dgm:t><a:p/></dgm:t></dgm:pt>
                <dgm:pt><dgm:t><a:p><a:r><a:t>Then</a:t></a:r></a:p></dgm:t></dgm:pt></dgm:dataModel>",
        ),
    ];
    let expected = [
        "[<u>The site</u>](https://example.com/a%20b?x=1&amp;y=%282%29), a place here[^1] and[^2][^3]",
        r#"<img src="part:word/media/image1.png" alt="A &quot;cat&quot; &#124; dog" width="200">"#,
        r#"<img src="part:word/media/image1.png" alt="">Beside it"#,
        "In a box",
        "- First\n- Then",
        "E=mc^2",
        "[^1]: [At the end.](mailto:me@example.com)",
        "[^2]: A note.<br>Its end.",
        "[^3]: …",
    ];
    assert_eq!(word("notes", body, &notes), expected.join("\n\n"));
}

#[test]
fn a_table_has_its_cells_and_one_for_layout_is_taken_apart() {
    let cell = |blocks: &str| format!("<w:tc><w:tcPr/>{blocks}</w:tc>");
    let row = |cells: &[String]| format!("<w:tr><w:trPr/>{}</w:tr>", cells.concat());
    let table = |rows: &[String]| format!("<w:tbl><w:tblPr/><w:tblGrid/>{}</w:tbl>", rows.concat());
    let wide = format!(
        r#"<w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr>{}</w:tc>"#,
        p("", "a | b")
    );
    let read = table(&[
        row(&[cell(&p("", "Name")), cell(&p("", "Size")), cell("<w:p/>")]),
        row(&[
            wide,
            cell(&[p("", "one"), p(&item(1, 0), "two"), p(&item(2, 0), "three")].concat()),
        ]),
        row(&[cell("<w:p/>"), cell("<w:p><w:r><w:t> </w:t></w:r></w:p>")]),
        row(&[cell(&p("", "alone"))]),
    ]);
    let page = table(&[
        row(&[cell("<w:p/>"), cell(&p("", "Only here"))]),
        row(&[cell("<w:p/>"), cell(&p("", "and here"))]),
    ]);
    let framed = table(&[row(&[cell(&[p("", "In a frame"), p(&item(1, 0), "item")].concat())])]);
    let laid_out = table(&[row(&[
        cell(&[p(&style("1"), "Left"), p("", "beside")].concat()),
        cell(&table(&[row(&[cell(&p("", "x")), cell(&p("", "y"))])])),
    ])]);
    let empty = table(&[row(&[cell("<w:p/>"), cell("<w:p/>")])]);
    let body = [read, page, framed, laid_out, empty];
    let expected = [
        "| Name | Size |  |\n| --- | --- | --- |\n| a \\| b |  | one<br>• two<br>1. three |\n| alone |  |  |",
        "Only here",
        "and here",
        "In a frame",
        "- item",
        "# Left",
        "beside",
        "| x | y |\n| --- | --- |",
    ];
    assert_eq!(
        word("tables", &body.concat(), &[STYLES, NUMBERING]),
        expected.join("\n\n")
    );
}

/// The parts of a presentation with the `slides`, which are in another order in its file.
fn deck(slides: &[&str]) -> Vec<(String, String)> {
    let count = slides.len();
    let mut ids = String::new();
    let mut relations = String::new();
    let mut trees = Vec::new();
    for (nth, slide) in slides.iter().enumerate() {
        let name = format!("slides/slide{}.xml", count - nth);
        write!(ids, r#"<p:sldId id="{}" r:id="rId{nth}"/>"#, 256 + nth).unwrap();
        write!(
            relations,
            r#"<Relationship Id="rId{nth}" Type="x/slide" Target="{name}"/>"#
        )
        .unwrap();
        let tree = format!("<p:sld><p:cSld><p:spTree>{slide}</p:spTree></p:cSld></p:sld>");
        trees.push((format!("ppt/{name}"), tree));
    }
    let ids = format!("<p:presentation><p:sldMasterIdLst/><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>");
    let relations = format!("<Relationships>{relations}</Relationships>");
    let main = r#"<Relationships><Relationship Id="r" Type="x/officeDocument" Target="ppt/show.xml"/></Relationships>"#;
    let mut all = vec![
        ("_rels/.rels".to_owned(), main.to_owned()),
        ("ppt/show.xml".to_owned(), ids),
        ("ppt/_rels/show.xml.rels".to_owned(), relations),
    ];
    all.extend(trees);
    all
}

/// `parts`, for a document's file.
fn borrowed(parts: &[(String, String)]) -> Vec<(&str, &str)> {
    parts
        .iter()
        .map(|(name, part)| (name.as_str(), part.as_str()))
        .collect()
}

/// The Markdown of a presentation with the `slides`, and `parts` beside them.
fn presentation(test: &str, slides: &[&str], parts: &[(&str, &str)]) -> String {
    let deck = deck(slides);
    Scratch::new(test).read("a.pptx", &[&borrowed(&deck), parts].concat())
}

/// A shape of the kind `place` in its layout, with the `paragraphs`.
fn shape(place: &str, paragraphs: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="x"/><p:cNvSpPr/><p:nvPr>{place}</p:nvPr></p:nvSpPr><p:spPr/>
            <p:txBody><a:bodyPr/>{paragraphs}</p:txBody></p:sp>"#
    )
}

/// A paragraph of a slide, with `properties`.
fn line(properties: &str, text: &str) -> String {
    format!("<a:p>{properties}<a:r><a:rPr/><a:t>{text}</a:t></a:r></a:p>")
}

#[test]
fn a_presentation_is_read_slide_after_slide() {
    let first = [
        shape("", &line("", "Before the title in the file")),
        shape(
            r#"<p:ph type="ctrTitle"/>"#,
            "<a:p><a:r><a:t>The</a:t></a:r><a:br/><a:r><a:t>title</a:t></a:r></a:p>",
        ),
        shape(r#"<p:ph type="subTitle" idx="1"/>"#, &line("", "Its line")),
        shape(r#"<p:ph type="sldNum"/>"#, &line("", "1")),
    ];
    let second = r#"
        <p:pic><p:nvPicPr><p:cNvPr id="4" name="Picture 3" descr="A view"/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/></p:blipFill>
            <p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="952500" cy="952500"/></a:xfrm></p:spPr></p:pic>
        <p:grpSp><p:nvGrpSpPr/><p:sp><p:txBody><a:p>
            <a:r><a:rPr><a:sym typeface="Wingdings"/></a:rPr><a:t>à </a:t></a:r>
            <a:r><a:rPr b="1" u="sng" strike="noStrike"><a:sym typeface="Wingdings"/></a:rPr><a:t>In a</a:t></a:r>
            <a:r><a:rPr baseline="30000"/><a:t>2</a:t></a:r>
            <a:r><a:rPr i="0"><a:hlinkClick r:id="rId1"/></a:rPr><a:t>group</a:t></a:r>
        </a:p></p:txBody></p:sp></p:grpSp>
        <p:graphicFrame><a:graphic><a:graphicData><a:tbl><a:tblPr/><a:tblGrid/><a:tr>
            <a:tc><a:txBody><a:p><a:r><a:t>a</a:t></a:r></a:p></a:txBody></a:tc>
            <a:tc><a:txBody><a:p><a:r><a:t>b</a:t></a:r></a:p></a:txBody></a:tc>
        </a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#;
    let relations = r#"<Relationships>
        <Relationship Id="rId1" Type="x/hyperlink" Target="https://example.com/" TargetMode="External"/>
        <Relationship Id="rId2" Type="x/image" Target="../media/image7.jpeg"/>
    </Relationships>"#;
    let expected = r#"## 1. The title

Before the title in the file

Its line

---

## Slide 2

<img src="part:ppt/media/image7.jpeg" alt="A view" width="100">

→ <b><u>In a</u></b>²[group](https://example.com/)

| a | b |
| --- | --- |

---

## Slide 3"#;
    let parts = [("ppt/slides/_rels/slide2.xml.rels", relations)];
    assert_eq!(presentation("slides", &[&first.concat(), second, ""], &parts), expected);
}

/// Bug (issue #149): a search counted the slides by the names of their files, which stay as they are when a slide is
/// moved, so a line said it was on another slide than the one that the preview has it on.
#[test]
fn a_slide_has_one_number_to_the_search_and_in_the_preview() {
    let slides = ["Welcome", "Costs", "Thanks"].map(|text| shape("", &line("", text)));
    let deck = deck(&slides.each_ref().map(String::as_str));
    let scratch = Scratch::new("slide-numbers");
    let path = scratch.file("a.pptx", &borrowed(&deck));
    let found = crate::doctext::formats::slides(&path).unwrap();
    let lines = [("slide 1", "Welcome"), ("slide 2", "Costs"), ("slide 3", "Thanks")];
    assert_eq!(found, lines.map(|(label, text)| (label.to_owned(), text.to_owned())));

    let reading = read(&path).unwrap();
    let begin = reading.slides.iter().map(|&slide| reading.text.split_at(slide).1);
    let shown: Vec<&str> = begin.map(|slide| slide.split("\n\n---").next().unwrap()).collect();
    assert_eq!(
        shown,
        ["## Slide 1\n\nWelcome", "## Slide 2\n\nCosts", "## Slide 3\n\nThanks"]
    );

    // One whose file is gone keeps its number.
    let parts: Vec<_> = borrowed(&deck)
        .into_iter()
        .filter(|(name, _)| *name != "ppt/slides/slide2.xml")
        .collect();
    let found = crate::doctext::formats::slides(&scratch.file("b.pptx", &parts)).unwrap();
    assert_eq!(
        found.iter().map(|(label, _)| label.as_str()).collect::<Vec<_>>(),
        ["slide 1", "slide 3"]
    );
}

#[test]
fn the_lists_of_a_slide_are_as_it_its_layout_and_its_master_say() {
    let numbered = |kind: &str, rest: &str, text: &str| {
        line(&format!(r#"<a:pPr {rest}><a:buAutoNum type="{kind}"/></a:pPr>"#), text)
    };
    let own = r#"<a:lstStyle><a:lvl1pPr><a:buChar char="-"/></a:lvl1pPr></a:lstStyle>"#.to_owned();
    let slide = [
        shape(
            r#"<p:ph idx="1"/>"#,
            &[
                line("", "point"),
                line(r#"<a:pPr lvl="1"/>"#, "in it"),
                line(r#"<a:pPr lvl="2"/>"#, "only further in"),
                line("<a:pPr><a:buNone/></a:pPr>", "no point"),
                numbered("arabicPeriod", "", "one"),
                numbered("alphaLcParenR", r#"lvl="1""#, "a"),
                numbered("alphaLcParenR", r#"lvl="1""#, "b"),
                "<a:p/>".to_owned(),
                numbered("arabicPeriod", "", "two"),
                line(
                    r#"<a:pPr><a:buAutoNum type="romanUcPeriod" startAt="4"/></a:pPr>"#,
                    "in Roman",
                ),
            ]
            .concat(),
        ),
        shape(r#"<p:ph type="body" idx="14"/>"#, &line("", "a caption")),
        shape(r#"<p:ph type="body" idx="15"/>"#, &[own, line("", "its own")].concat()),
    ];
    let relation = |kind: &str, target: &str| {
        format!(r#"<Relationships><Relationship Id="rId1" Type="x/{kind}" Target="../{target}"/></Relationships>"#)
    };
    let layout = [
        shape(
            r#"<p:ph type="body" idx="14"/>"#,
            r#"<a:lstStyle><a:lvl1pPr marL="0"><a:buNone/></a:lvl1pPr></a:lstStyle><a:p/>"#,
        ),
        shape(r#"<p:ph idx="1"/>"#, "<a:lstStyle/><a:p/>"),
    ];
    let master = [
        shape(r#"<p:ph type="body" idx="1"/>"#, "<a:lstStyle/><a:p/>"),
        r#"<p:txStyles><p:titleStyle><a:lvl1pPr><a:buNone/></a:lvl1pPr></p:titleStyle><p:bodyStyle>
            <a:lvl1pPr><a:buChar char="•"/></a:lvl1pPr><a:lvl2pPr><a:buChar char="–"/></a:lvl2pPr><a:lvl3pPr><a:defRPr/></a:lvl3pPr>
        </p:bodyStyle></p:txStyles>"#
            .to_owned(),
    ];
    let parts = [
        (
            "ppt/slides/_rels/slide1.xml.rels",
            relation("slideLayout", "slideLayouts/one.xml"),
        ),
        (
            "ppt/slideLayouts/one.xml",
            format!("<p:sldLayout>{}</p:sldLayout>", layout.concat()),
        ),
        (
            "ppt/slideLayouts/_rels/one.xml.rels",
            relation("slideMaster", "slideMasters/one.xml"),
        ),
        (
            "ppt/slideMasters/one.xml",
            format!("<p:sldMaster>{}</p:sldMaster>", master.concat()),
        ),
    ];
    let parts = parts.each_ref().map(|(name, text)| (*name, text.as_str()));
    let expected = "## Slide 1

- point
  - in it

only further in

no point

1. one

   a) a

   b) b
2. two

IV. in Roman

a caption

- its own";
    assert_eq!(presentation("lists-of-slides", &[&slide.concat()], &parts), expected);
}

/// Styles that OpenDocument's files have beside their text.
const OPEN_STYLES: (&str, &str) = (
    "styles.xml",
    r#"<office:document-styles><office:styles>
        <style:style style:name="Title" style:family="paragraph"><style:text-properties fo:font-weight="bold"/></style:style>
        <style:style style:name="Strong" style:family="text"><style:text-properties fo:font-weight="700"/></style:style>
    </office:styles></office:document-styles>"#,
);

/// What comes before the text of the OpenDocument files here, and after it.
fn open_content(body: &str) -> String {
    format!(
        r#"<office:document-content><office:automatic-styles>
            <style:style style:name="P1" style:family="paragraph" style:parent-style-name="Title"/>
            <style:style style:name="T1" style:family="text"><style:text-properties fo:font-style="italic" fo:font-weight="normal"/></style:style>
            <style:style style:name="T2" style:family="text" style:parent-style-name="Strong"><style:text-properties style:text-underline-style="solid"/></style:style>
            <style:style style:name="T3" style:family="text"><style:text-properties style:text-position="super 58%"/></style:style>
            <style:style style:name="fr1" style:family="graphic"><style:text-properties fo:font-weight="bold"/></style:style>
            <text:list-style style:name="L1">
                <text:list-level-style-number text:level="1" style:num-format="1" style:num-suffix="."/>
                <text:list-level-style-number text:level="2" style:num-format="1" style:num-suffix=")" text:display-levels="2"/>
            </text:list-style>
            <text:list-style style:name="L2"><text:list-level-style-bullet text:level="1" text:bullet-char="•"/></text:list-style>
        </office:automatic-styles><office:body>{body}</office:body></office:document-content>"#
    )
}

#[test]
fn an_opendocument_text_is_read_as_word_documents_are() {
    let body = r#"<office:text>
        <text:sequence-decls/><text:tracked-changes><text:p>deleted</text:p></text:tracked-changes>
        <text:p text:style-name="P1">The title</text:p>
        <text:table-of-content><text:index-body><text:p>The first 1</text:p></text:index-body></text:table-of-content>
        <text:h text:outline-level="2">The <text:span text:style-name="T2">first</text:span></text:h>
        <text:p>Some
            <text:span text:style-name="T1">slanted</text:span>, <text:span text:style-name="T2">strong<text:line-break/>and<text:s text:c="3"/>so on</text:span>,
            m<text:span text:style-name="T3">2</text:span><text:bookmark/><text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>The note.</text:p></text:note-body></text:note>
            <text:a xlink:href="https://example.com/">a link</text:a><office:annotation><text:p>a comment</text:p></office:annotation>.</text:p>
        <text:list text:style-name="L1">
            <text:list-item><text:p>one</text:p><text:p>goes on</text:p>
                <text:list><text:list-item><text:p>in it</text:p></text:list-item></text:list></text:list-item>
            <text:list-item text:start-value="5"><text:p>five</text:p></text:list-item>
        </text:list>
        <text:p>Between</text:p>
        <text:list text:continue-numbering="true" text:style-name="L1"><text:list-item><text:p>six</text:p></text:list-item></text:list>
        <text:list text:style-name="L2"><text:list-header><text:p>no item</text:p></text:list-header><text:list-item><text:p>point</text:p></text:list-item></text:list>
        <text:section><text:p>In a section <draw:frame svg:width="2.54cm"><draw:image xlink:href="Pictures/a.svg"/><draw:image xlink:href="Pictures/a.png"/><svg:title>A view</svg:title></draw:frame>
            <draw:frame><draw:image xlink:href="https://example.com/a.png"/></draw:frame></text:p></text:section>
        <draw:frame><draw:text-box><text:p>In a box</text:p></draw:text-box></draw:frame>
        <table:table><table:table-column/><table:table-header-rows><table:table-row>
            <table:table-cell table:number-columns-spanned="2"><text:p>Wide</text:p></table:table-cell><table:covered-table-cell/></table:table-row></table:table-header-rows>
            <table:table-row><table:table-cell><text:p>a</text:p></table:table-cell><table:table-cell table:number-columns-repeated="1"><text:p>b</text:p></table:table-cell></table:table-row></table:table>
        </office:text>"#;
    let expected = r#"# The title

## The <u>first</u>

Some <i>slanted</i>, <b><u>strong<br>and so on</u></b>, m²[^1] [a link](https://example.com/).

1. one

   goes on

   1\.1) in it

5) five

Between

6. six

no item

- point

In a section <img src="part:Pictures/a.png" alt="A view" width="96">

In a box

| Wide |  |
| --- | --- |
| a | b |

[^1]: The note."#;
    let content = open_content(body);
    let read = Scratch::new("odt").read("a.odt", &[("content.xml", &content), OPEN_STYLES]);
    assert_eq!(read, expected);
}

#[test]
fn an_opendocument_presentation_is_read_slide_after_slide() {
    let body = r#"<office:presentation>
        <draw:page draw:name="page1">
            <draw:frame presentation:class="title"><draw:text-box><text:p>Hello</text:p><text:p>there</text:p></draw:text-box></draw:frame>
            <draw:frame presentation:class="outline"><draw:text-box><text:list text:style-name="L2"><text:list-item><text:p>point</text:p></text:list-item></text:list></draw:text-box></draw:frame>
            <draw:g><draw:custom-shape><text:p>In a shape</text:p></draw:custom-shape><draw:frame><draw:image xlink:href="Pictures/a.png"/></draw:frame></draw:g>
            <draw:frame><table:table><table:table-row><table:table-cell><text:p>a</text:p></table:table-cell><table:table-cell><text:p>b</text:p></table:table-cell></table:table-row></table:table>
                <draw:image xlink:href="Pictures/table.png"/></draw:frame>
            <presentation:notes><draw:frame><draw:text-box><text:p>To be said</text:p></draw:text-box></draw:frame></presentation:notes>
        </draw:page>
        <draw:page><draw:frame presentation:class="page-number"><draw:text-box><text:p>2</text:p></draw:text-box></draw:frame></draw:page>
        </office:presentation>"#;
    let expected = r#"## 1. Hello there

- point

In a shape

<img src="part:Pictures/a.png" alt="">

| a | b |
| --- | --- |

---

## Slide 2"#;
    let read = Scratch::new("odp").read("a.odp", &[("content.xml", &open_content(body))]);
    assert_eq!(read, expected);
}

#[test]
fn a_long_document_is_read_up_to_a_whole_block() {
    let dir = Scratch::new("long");
    let read = |body: &str| {
        let document = format!("<w:document><w:body>{body}</w:body></w:document>");
        let path = dir.0.join("long.docx");
        zip(&path, &[("word/document.xml", &document)]);
        read(&path).unwrap()
    };
    let block = p("", &"word ".repeat(2000));
    let reading = read(&block.repeat(120));
    assert!(reading.more);
    let length = "word ".repeat(2000).trim_end().len() + 2;
    assert_eq!(reading.text.len(), MAX_MARKDOWN / length * length - 2);
    // Of a table, as many rows as there is room for.
    let row = format!("<w:tr><w:tc>{block}</w:tc><w:tc>{block}</w:tc></w:tr>");
    let reading = read(&format!("<w:tbl>{}</w:tbl>{}", row.repeat(100), p("", "after")));
    assert!(reading.more && reading.text.starts_with("| word "));
    assert_eq!(reading.text.lines().count(), 2 + MAX_MARKDOWN / (2 * length + 3) - 1);
}

#[test]
fn what_cant_be_read_says_why() {
    let dir = Scratch::new("refused");
    let read = |name: &str, bytes: &[u8]| {
        let path = dir.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        read(&path)
    };
    assert_eq!(read("blank.docx", b"").unwrap(), Reading::default());
    assert!(matches!(read("a.docx", b"no zip"), Err(Error::Zip(_))));
    assert!(matches!(read("a.txt", b"text"), Err(Error::NotADocument(_))));
    let locked = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1 and the rest";
    assert!(matches!(read("locked.docx", locked), Err(Error::Locked)));
    let path = dir.0.join("empty.docx");
    zip(&path, &[("other.xml", "")]);
    assert!(matches!(super::read(&path), Err(Error::Part { .. })));
    assert!(matches!(super::read(&dir.0.join("none.docx")), Err(Error::Io(_))));
}

#[test]
fn a_picture_is_read_out_of_its_document() {
    let dir = Scratch::new("picture");
    let path = dir.0.join("a.docx");
    zip(&path, &[("word/media/image1.png", "its bytes")]);
    assert_eq!(picture(&path, "word/media/image1.png").unwrap(), b"its bytes");
    assert!(matches!(
        picture(&path, "word/media/image2.png"),
        Err(Error::Part { .. })
    ));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Whatever elements are in one another, the document is read to its end.
    #[test]
    fn no_document_makes_the_reader_panic(pieces in prop::collection::vec(any_piece(), 0..60)) {
        let xml = pieces.concat();
        let dir = Scratch::new("any");
        let text = format!("<a><body>{xml}</body></a>");
        let tree = format!("<a><spTree>{xml}</spTree></a>");
        let list = r#"<a><sldIdLst><sldId r:id="1"/></sldIdLst></a>"#;
        let relations = format!(r#"<Relationships><Relationship Id="1" Type="slide" Target="slide.xml"/></Relationships>{xml}"#);
        let parts = [
            ("word/document.xml", text.as_str()),
            ("word/styles.xml", &xml),
            ("content.xml", &text),
            ("styles.xml", &xml),
            ("ppt/presentation.xml", list),
            ("ppt/_rels/presentation.xml.rels", &relations),
            ("ppt/slide.xml", &tree),
            WORD_RELATIONS,
            NUMBERING,
        ];
        for name in ["a.docx", "a.pptx", "a.odt"] {
            let path = dir.0.join(name);
            zip(&path, &parts);
            let _ = read(&path);
        }
    }
}

/// A piece of XML: a start or an end of an element that the readers know, or text.
fn any_piece() -> impl Strategy<Value = String> {
    const NAMES: &[&str] = &[
        "p",
        "r",
        "t",
        "rPr",
        "pPr",
        "b",
        "numPr",
        "numId",
        "ilvl",
        "tbl",
        "tr",
        "tc",
        "tcPr",
        "gridSpan",
        "hyperlink",
        "drawing",
        "blip",
        "txbxContent",
        "sdt",
        "sdtPr",
        "docPartObj",
        "fldChar",
        "oMath",
        "f",
        "num",
        "sSup",
        "e",
        "sup",
        "footnoteReference",
        "sp",
        "nvSpPr",
        "nvPr",
        "ph",
        "txBody",
        "buAutoNum",
        "pic",
        "graphicFrame",
        "span",
        "a",
        "list",
        "list-item",
        "h",
        "frame",
        "image",
        "table",
        "table-row",
        "table-cell",
        "note",
        "note-body",
        "presentation",
        "page",
        "g",
        "relIds",
        "AlternateContent",
        "Fallback",
        "pStyle",
    ];
    const ATTRIBUTES: &[&str] = &[
        "",
        r#" val="1""#,
        r#" w:val="99999999999999999999""#,
        r#" w:val="-1" lvl="300" type="title""#,
        r#" r:id="rId6" r:embed="rId5" r:dm="rId7""#,
        r#" w:fldCharType="begin" id="2" style-name="L1" class="title""#,
        r#" number-columns-repeated="4000000000" xlink:href="Pictures/a" svg:width="1e300cm""#,
        r#" startAt="18446744073709551615" type="romanUcPeriod""#,
    ];
    let name = prop::sample::select(NAMES);
    prop_oneof![
        4 => (name.clone(), prop::sample::select(ATTRIBUTES)).prop_map(|(name, attributes)| format!("<w:{name}{attributes}>")),
        2 => (name.clone(), prop::sample::select(ATTRIBUTES)).prop_map(|(name, attributes)| format!("<{name}{attributes}/>")),
        4 => name.prop_map(|name| format!("</w:{name}>")),
        2 => prop::sample::select(&["text", " ", "1. ", "&amp;", "&#x41;", "&", "]]>", "<", "é公司", "www.x"][..]).prop_map(str::to_owned),
    ]
}
