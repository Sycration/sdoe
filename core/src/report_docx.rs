//! The report as a Word document (.docx, Office Open XML): styled headings,
//! paragraphs, tables with repeated header rows, and the plots as SVG
//! pictures (Word 2016 and later, LibreOffice), with a blank PNG for
//! programs that cannot show SVG; the text of the plots is drawn as glyph
//! outlines. The document uses the bundled fonts (Liberation Sans and Mono)
//! and embeds them whole, so that it shows and stays editable with them on
//! computers without them. The file holds no author, dates or other details
//! of the machine that wrote it.

use crate::report::Block;
use crate::table::Table;

fn x(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Runs of a text, with line breaks for newlines.
fn runs(text: &str, rpr: &str) -> String {
    let mut s = String::new();
    for (i, line) in text.split('\n').enumerate() {
        s.push_str("<w:r>");
        if !rpr.is_empty() {
            s.push_str(&format!("<w:rPr>{rpr}</w:rPr>"));
        }
        if i > 0 {
            s.push_str("<w:br/>");
        }
        s.push_str(&format!("<w:t xml:space=\"preserve\">{}</w:t></w:r>", x(line)));
    }
    s
}

fn para(style: &str, text: &str, rpr: &str) -> String {
    let ppr = if style.is_empty() { String::new() } else { format!("<w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>") };
    format!("<w:p>{ppr}{}</w:p>", runs(text, rpr))
}

fn table(t: &Table, header: bool) -> String {
    let mut s = String::from(
        "<w:tbl><w:tblPr><w:tblStyle w:val=\"ReportTable\"/><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblLayout w:type=\"autofit\"/></w:tblPr><w:tblGrid>",
    );
    for _ in &t.columns {
        s.push_str("<w:gridCol/>");
    }
    s.push_str("</w:tblGrid>");
    let cell = |text: &str, right: bool, rpr: &str| {
        let jc = if right { "<w:jc w:val=\"right\"/>" } else { "" };
        format!("<w:tc><w:p><w:pPr><w:pStyle w:val=\"TableText\"/>{jc}</w:pPr>{}</w:p></w:tc>", runs(text, rpr))
    };
    let numeric = |c: usize| t.numeric.get(c).copied().unwrap_or(false);
    if header {
        s.push_str("<w:tr><w:trPr><w:tblHeader/></w:trPr>");
        for (c, h) in t.columns.iter().enumerate() {
            s.push_str(&cell(h, numeric(c), "<w:b/>"));
        }
        s.push_str("</w:tr>");
    }
    for (ri, row) in t.rows.iter().enumerate() {
        let rpr = match t.emphasis.get(ri).map(String::as_str).unwrap_or("") {
            "muted" => "<w:color w:val=\"888888\"/>",
            "bad" => "<w:color w:val=\"B03030\"/>",
            "strong" | "good" => "<w:b/>",
            _ => "",
        };
        s.push_str("<w:tr><w:trPr><w:cantSplit/></w:trPr>");
        for c in 0..t.columns.len() {
            s.push_str(&cell(row.get(c).map(String::as_str).unwrap_or(""), numeric(c), rpr));
        }
        s.push_str("</w:tr>");
    }
    s.push_str("</w:tbl><w:p><w:pPr><w:spacing w:after=\"60\"/></w:pPr></w:p>");
    s
}

/// An inline picture of the SVG `rIdSvg<id>`; a plot of 420 pixels is
/// shown 3.1 inches wide (6750 EMU per pixel).
fn picture(id: usize, w: f64, h: f64) -> String {
    let (cx, cy) = ((w * 6750.0) as i64, (h * 6750.0) as i64);
    format!(
        "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{id}\" name=\"Plot {id}\"/>\
<a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
<pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"plot{id}.svg\"/><pic:cNvPicPr/></pic:nvPicPr>\
<pic:blipFill><a:blip r:embed=\"rIdPng\"><a:extLst><a:ext uri=\"{{96DAC541-7B7A-43D3-8B79-37D633B846F1}}\">\
<asvg:svgBlip xmlns:asvg=\"http://schemas.microsoft.com/office/drawing/2016/SVG/main\" r:embed=\"rIdSvg{id}\"/></a:ext></a:extLst></a:blip>\
<a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
    )
}

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Liberation Sans" w:hAnsi="Liberation Sans" w:cs="Liberation Sans" w:eastAsia="Liberation Sans"/><w:sz w:val="19"/><w:szCs w:val="19"/><w:lang w:val="en-GB"/></w:rPr></w:rPrDefault>
<w:pPrDefault><w:pPr><w:spacing w:after="100" w:line="264" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="200"/></w:pPr><w:rPr><w:b/><w:sz w:val="36"/><w:szCs w:val="36"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="320" w:after="120"/><w:pBdr><w:bottom w:val="single" w:sz="8" w:space="2" w:color="CCCCCC"/></w:pBdr><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="27"/><w:szCs w:val="27"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="200" w:after="80"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="F3F3F3"/><w:spacing w:after="160" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:rFonts w:ascii="Liberation Mono" w:hAnsi="Liberation Mono" w:cs="Liberation Mono"/><w:sz w:val="16"/><w:szCs w:val="16"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Warning"><w:name w:val="Warning"/><w:basedOn w:val="Normal"/><w:rPr><w:color w:val="A04000"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="TableText"><w:name w:val="Table Text"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:sz w:val="16"/><w:szCs w:val="16"/></w:rPr></w:style>
<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>
<w:style w:type="table" w:styleId="ReportTable"><w:name w:val="Report Table"/><w:basedOn w:val="TableNormal"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="6" w:space="0" w:color="666666"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="DDDDDD"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="DDDDDD"/></w:tblBorders><w:tblCellMar><w:top w:w="20" w:type="dxa"/><w:left w:w="80" w:type="dxa"/><w:bottom w:w="20" w:type="dxa"/><w:right w:w="80" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>
</w:styles>"#;

/// Keys of the embedded fonts (fixed, so that the same report gives the
/// same file).
const FONT_KEYS: [&str; 3] = ["{6A1C7E32-4B9D-4F10-8E25-3C7A9B0D1E41}", "{6A1C7E32-4B9D-4F10-8E25-3C7A9B0D1E42}", "{6A1C7E32-4B9D-4F10-8E25-3C7A9B0D1E43}"];

/// A font obfuscated as Word embeds it (ECMA-376 part 1, 17.8.1): the
/// first 32 bytes XORed with the key's 16 bytes in reverse order.
fn obfuscate(font: &[u8], key: &str) -> Vec<u8> {
    let hex: String = key.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let mut k: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
    k.reverse();
    let mut out = font.to_vec();
    for (i, b) in out.iter_mut().take(32).enumerate() {
        *b ^= k[i % 16];
    }
    out
}

fn font_table() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:fonts xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<w:font w:name=\"Liberation Sans\"><w:panose1 w:val=\"020B0604020202020204\"/><w:charset w:val=\"00\"/><w:family w:val=\"swiss\"/><w:pitch w:val=\"variable\"/>\
<w:embedRegular r:id=\"rIdFont1\" w:fontKey=\"{}\"/><w:embedBold r:id=\"rIdFont2\" w:fontKey=\"{}\"/></w:font>\
<w:font w:name=\"Liberation Mono\"><w:panose1 w:val=\"02070409020205020404\"/><w:charset w:val=\"00\"/><w:family w:val=\"modern\"/><w:pitch w:val=\"fixed\"/>\
<w:embedRegular r:id=\"rIdFont3\" w:fontKey=\"{}\"/></w:font></w:fonts>",
        FONT_KEYS[0], FONT_KEYS[1], FONT_KEYS[2]
    )
}

/// The report blocks as a .docx file.
pub fn docx(blocks: &[Block]) -> Vec<u8> {
    let mut body = String::new();
    let mut svgs: Vec<String> = Vec::new();
    for b in blocks {
        match b {
            Block::Title(t) => body.push_str(&para("Title", t, "")),
            Block::Heading(t) => body.push_str(&para("Heading1", t, "")),
            Block::Subheading(t) => body.push_str(&para("Heading2", t, "")),
            Block::Para(t) => body.push_str(&para("", t, "")),
            Block::Warn(t) => body.push_str(&para("Warning", t, "")),
            Block::Pre(t) => body.push_str(&para("Code", t, "")),
            Block::Pairs(p) => {
                let mut t = Table::new(&["", ""], &[false, false]);
                for (k, v) in p {
                    t.push(vec![k.clone(), v.clone()], "", "");
                }
                body.push_str(&table(&t, false));
            }
            Block::Table(t) => body.push_str(&table(t, true)),
            Block::Plots(ps) => {
                for pair in ps.chunks(2) {
                    body.push_str("<w:p><w:pPr><w:keepLines/></w:pPr>");
                    for p in pair {
                        svgs.push(crate::canvas::svg_with_id(p, 420.0, 340.0, "p", true));
                        body.push_str(&picture(svgs.len(), 420.0, 340.0));
                        body.push_str("<w:r><w:t xml:space=\"preserve\"> </w:t></w:r>");
                    }
                    body.push_str("</w:p>");
                }
            }
        }
    }
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"><w:body>{body}\
<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1020\" w:bottom=\"1134\" w:left=\"1020\" w:header=\"567\" w:footer=\"567\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
    );
    let mut rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdStyles\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
<Relationship Id=\"rIdFonts\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/fontTable\" Target=\"fontTable.xml\"/>\
<Relationship Id=\"rIdSettings\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings\" Target=\"settings.xml\"/>",
    );
    if !svgs.is_empty() {
        rels.push_str("<Relationship Id=\"rIdPng\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/blank.png\"/>");
    }
    for i in 1..=svgs.len() {
        rels.push_str(&format!("<Relationship Id=\"rIdSvg{i}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/plot{i}.svg\"/>"));
    }
    rels.push_str("</Relationships>");
    let types = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"svg\" ContentType=\"image/svg+xml\"/>\
<Default Extension=\"odttf\" ContentType=\"application/vnd.openxmlformats-officedocument.obfuscatedFont\"/>\
<Override PartName=\"/word/fontTable.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml\"/>\
<Override PartName=\"/word/settings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
<Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/></Types>";
    let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";
    let png = crate::zipw::blank_png(42, 34);
    let fonts: Vec<Vec<u8>> = [crate::font::Face::Regular, crate::font::Face::Bold, crate::font::Face::Mono]
        .iter()
        .zip(FONT_KEYS)
        .map(|(f, k)| obfuscate(&crate::font::font(*f).data, k))
        .collect();
    let table = font_table();
    let font_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rIdFont1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/font\" Target=\"fonts/font1.odttf\"/>\
<Relationship Id=\"rIdFont2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/font\" Target=\"fonts/font2.odttf\"/>\
<Relationship Id=\"rIdFont3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/font\" Target=\"fonts/font3.odttf\"/></Relationships>";
    let settings = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:settings xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:embedTrueTypeFonts/></w:settings>";
    let names: Vec<String> = (1..=svgs.len()).map(|i| format!("word/media/plot{i}.svg")).collect();
    let mut members: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", root_rels.as_bytes()),
        ("word/document.xml", document.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/styles.xml", STYLES.as_bytes()),
        ("word/settings.xml", settings.as_bytes()),
        ("word/fontTable.xml", table.as_bytes()),
        ("word/_rels/fontTable.xml.rels", font_rels.as_bytes()),
        ("word/fonts/font1.odttf", &fonts[0]),
        ("word/fonts/font2.odttf", &fonts[1]),
        ("word/fonts/font3.odttf", &fonts[2]),
    ];
    if !svgs.is_empty() {
        members.push(("word/media/blank.png", &png));
    }
    for (n, s) in names.iter().zip(&svgs) {
        members.push((n.as_str(), s.as_bytes()));
    }
    crate::zipw::write(&members)
}
