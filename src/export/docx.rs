//! Serialize only our escaped XHTML body. Note HTML never enters the XML tree as markup.
//! The image source here is an ordinal into media, never a path or remote resource.
mod package;
use super::{escape, ExportError, Options, Style};
use resvg::usvg::roxmltree::{Document, Node};
use std::collections::HashMap;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="png" ContentType="image/png"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>
</Types>"#;

pub(super) fn document(
    body: &str,
    media: Vec<Vec<u8>>,
    style: &Style,
    options: Options,
) -> Result<Vec<u8>, ExportError> {
    let xml = format!("<body>{body}</body>");
    let tree = Document::parse(&xml).map_err(|_| ExportError::Invalid)?;
    let mut package = package::Package::default();
    package.add("[Content_Types].xml", TYPES.as_bytes())?;
    let root_rels = format!(
        r#"<Relationships xmlns="{RELS}"><Relationship Id="document" Type="{R}/officeDocument" Target="word/document.xml"/></Relationships>"#
    );
    package.add("_rels/.rels", root_rels.as_bytes())?;
    package.add("word/styles.xml", styles(style).as_bytes())?;
    let mut word = Word {
        headings: std::array::from_fn(|index| heading_run(style, index + 1)),
        rels: format!(
            r#"<Relationships xmlns="{RELS}"><Relationship Id="styles" Type="{R}/styles" Target="styles.xml"/><Relationship Id="lists" Type="{R}/numbering" Target="numbering.xml"/>"#
        ),
        ..Default::default()
    };
    for (i, bytes) in media.into_iter().enumerate() {
        let id = i + 1;
        package.add(&format!("word/media/{id}.png"), &bytes)?;
        word.rels.push_str(&format!(
            r#"<Relationship Id="img{id}" Type="{R}/image" Target="media/{id}.png"/>"#
        ));
    }
    for (index, id) in tree
        .descendants()
        .filter_map(|node| node.attribute("id"))
        .enumerate()
    {
        word.anchors.entry(id.into()).or_insert(index + 1);
    }
    for block in tree.root_element().children() {
        word.block(block, 0, None, false);
        if word.body.len() > 64 * 1024 * 1024 {
            return Err(ExportError::TooLarge);
        }
    }
    let (w, h) = options.paper.points();
    let (w, h, m) = (
        (w * 20.).round(),
        (h * 20.).round(),
        (options.margin_mm * 1440. / 25.4).round(),
    );
    let body = word.body;
    let document = format!(
        r#"<w:document xmlns:w="{W}" xmlns:r="{R}"
xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">
<w:body>{body}<w:sectPr><w:pgSz w:w="{w}" w:h="{h}"/>
<w:pgMar w:top="{m}" w:right="{m}" w:bottom="{m}" w:left="{m}" w:header="0" w:footer="0" w:gutter="0"/>
</w:sectPr></w:body></w:document>"#
    );
    package.add("word/document.xml", document.as_bytes())?;
    word.rels.push_str("</Relationships>");
    package.add("word/_rels/document.xml.rels", word.rels.as_bytes())?;
    let lists = format!(
        r#"<w:numbering xmlns:w="{W}">{}{}</w:numbering>"#,
        word.lists, word.instances
    );
    package.add("word/numbering.xml", lists.as_bytes())?;
    Ok(package.finish())
}

fn font(name: Option<&str>, size: f32) -> String {
    let family = name
        .filter(|name| !name.starts_with('.'))
        .map(|name| {
            let name = escape(name);
            format!(r#"<w:rFonts w:ascii="{name}" w:hAnsi="{name}"/>"#)
        })
        .unwrap_or_default();
    format!(r#"{family}<w:sz w:val="{}"/>"#, (size * 1.5).round())
}

fn heading_run(style: &Style, level: usize) -> String {
    let (size, weight) = style.heading(level);
    let mut props = font(style.typography.heading_font.as_deref(), size);
    if weight >= 600 {
        props.push_str("<w:b/>");
    }
    props
}

fn styles(style: &Style) -> String {
    let t = &style.typography;
    let normal = font(t.body_font.as_deref(), style.size);
    let code = font(
        t.code_font.as_deref().or(Some("Courier New")),
        t.code_size.unwrap_or(style.size),
    );
    let line = (t.line_height.unwrap_or(1.5) * 240.).round();
    let gap = (t.paragraph_spacing.unwrap_or(8.) * 15.).round();
    let mut styles = format!(
        r#"<w:styles xmlns:w="{W}">
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/>
<w:pPr><w:widowControl/><w:spacing w:after="{gap}" w:line="{line}" w:lineRule="auto"/></w:pPr><w:rPr>{normal}</w:rPr></w:style>
<w:style w:type="character" w:styleId="Code"><w:name w:val="Code"/><w:rPr>{code}</w:rPr></w:style>"#
    );
    for i in 1..=6 {
        let props = heading_run(style, i);
        styles.push_str(&format!(
            r#"<w:style w:type="paragraph" w:styleId="Heading{i}">
<w:name w:val="heading {i}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>
<w:pPr><w:keepNext/><w:keepLines/><w:outlineLvl w:val="{}"/></w:pPr>
<w:rPr>{props}</w:rPr></w:style>"#,
            i - 1
        ));
    }
    styles.push_str("</w:styles>");
    styles
}

#[derive(Default)]
struct Word {
    body: String,
    rels: String,
    lists: String,
    instances: String,
    list_count: usize,
    links: usize,
    anchors: HashMap<String, usize>,
    heading: usize,
    headings: [String; 6],
}

impl Word {
    fn block(&mut self, node: Node, depth: usize, number: Option<usize>, quote: bool) {
        let tag = node.tag_name().name();
        match tag {
            "blockquote" => {
                for child in node.children() {
                    self.block(child, depth, number, true)
                }
            }
            "ul" | "ol" => {
                self.list_count += 1;
                let id = self.list_count;
                let left = 360 * (depth + 1);
                let start = node.attribute("start").unwrap_or("1");
                let (kind, mark) = if tag == "ol" {
                    ("decimal", "%1.")
                } else {
                    ("bullet", "•")
                };
                self.lists.push_str(&format!(
                    r#"<w:abstractNum w:abstractNumId="{id}"><w:lvl w:ilvl="0">
<w:start w:val="{start}"/><w:numFmt w:val="{kind}"/><w:lvlText w:val="{mark}"/>
<w:pPr><w:ind w:left="{left}" w:hanging="300"/></w:pPr></w:lvl></w:abstractNum>"#
                ));
                self.instances.push_str(&format!(
                    r#"<w:num w:numId="{id}"><w:abstractNumId w:val="{id}"/></w:num>"#
                ));
                for item in node.children() {
                    for (i, block) in item.children().enumerate() {
                        self.block(block, depth + 1, (i == 0).then_some(id), quote);
                    }
                }
            }
            "table" => self.table(node),
            _ => {
                self.body.push_str("<w:p><w:pPr>");
                let level = tag.strip_prefix('h').and_then(|s| s.parse::<usize>().ok());
                if let Some(level) = level {
                    self.body
                        .push_str(&format!(r#"<w:pStyle w:val="Heading{level}"/>"#));
                }
                if let Some(id) = number {
                    self.body.push_str(&format!(
                        r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="{id}"/></w:numPr>"#
                    ));
                }
                if quote || tag == "hr" {
                    let side = if quote { "left" } else { "bottom" };
                    self.body.push_str(&format!(
                        r#"<w:pBdr><w:{side} w:val="single" w:sz="12" w:space="5"/></w:pBdr>"#
                    ));
                }
                if quote || (depth > 0 && number.is_none()) {
                    self.body.push_str(&format!(
                        r#"<w:ind w:left="{}"/>"#,
                        360 * (depth + usize::from(quote))
                    ));
                }
                self.body.push_str("</w:pPr>");
                if node.has_attribute("id") {
                    self.heading += 1;
                    let id = self.heading;
                    self.body.push_str(&format!(r#"<w:bookmarkStart w:id="{id}" w:name="Heading{id}"/><w:bookmarkEnd w:id="{id}"/>"#));
                }
                // TextEdit ignores named styles. Mirror heading metrics on the runs too.
                let props = level
                    .map(|i| self.headings[i - 1].clone())
                    .unwrap_or_default();
                self.inline(node, &props);
                self.body.push_str("</w:p>");
            }
        }
    }

    fn table(&mut self, node: Node) {
        let cols = node
            .descendants()
            .filter(|n| n.has_tag_name("tr"))
            .map(|n| n.children().count())
            .max()
            .unwrap_or(1);
        self.body
            .push_str(r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="pct"/><w:tblBorders>"#);
        for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
            self.body
                .push_str(&format!(r#"<w:{side} w:val="single" w:sz="4"/>"#));
        }
        self.body.push_str("</w:tblBorders></w:tblPr><w:tblGrid>");
        self.body.push_str(&"<w:gridCol/>".repeat(cols));
        self.body.push_str("</w:tblGrid>");
        for row in node.descendants().filter(|n| n.has_tag_name("tr")) {
            self.body.push_str("<w:tr><w:trPr><w:cantSplit/>");
            if row.parent().is_some_and(|n| n.has_tag_name("thead")) {
                self.body.push_str("<w:tblHeader/>")
            }
            self.body.push_str("</w:trPr>");
            for cell in row.children() {
                self.body.push_str("<w:tc><w:p>");
                self.inline(
                    cell,
                    if cell.has_tag_name("th") {
                        "<w:b/>"
                    } else {
                        ""
                    },
                );
                self.body.push_str("</w:p></w:tc>");
            }
            self.body.push_str("</w:tr>");
        }
        self.body.push_str("</w:tbl>");
    }

    fn inline(&mut self, node: Node, props: &str) {
        if node.is_text() {
            // Markdown hard breaks arrive as <br/>. Only preformatted text keeps raw newlines.
            let newline = if node.ancestors().any(|n| n.has_tag_name("pre")) {
                r#"</w:t><w:br/><w:t xml:space="preserve">"#
            } else {
                " "
            };
            let text = escape(node.text().unwrap_or_default()).replace('\n', newline);
            self.body.push_str(&format!(
                r#"<w:r><w:rPr>{props}</w:rPr><w:t xml:space="preserve">{text}</w:t></w:r>"#
            ));
            return;
        }
        let tag = node.tag_name().name();
        let extra = match tag {
            "code" => r#"<w:rStyle w:val="Code"/>"#,
            "em" => "<w:i/>",
            "strong" => "<w:b/>",
            "del" => "<w:strike/>",
            "br" => {
                self.body.push_str("<w:r><w:br/></w:r>");
                return;
            }
            "img" => {
                self.picture(node);
                return;
            }
            "a" => {
                let href = node.attribute("href").unwrap_or_default();
                if let Some(anchor) = href.strip_prefix('#') {
                    let id = self.anchors.get(anchor).copied().unwrap_or_default();
                    self.body
                        .push_str(&format!(r#"<w:hyperlink w:anchor="Heading{id}">"#));
                } else {
                    self.links += 1;
                    let id = self.links;
                    let href = escape(href);
                    self.rels.push_str(&format!(
                        r#"<Relationship Id="link{id}" Type="{R}/hyperlink" Target="{href}" TargetMode="External"/>"#
                    ));
                    self.body
                        .push_str(&format!(r#"<w:hyperlink r:id="link{id}">"#));
                }
                r#"<w:u w:val="single"/>"#
            }
            _ => "",
        };
        let props = format!("{props}{extra}");
        for child in node.children() {
            self.inline(child, &props)
        }
        if tag == "a" {
            self.body.push_str("</w:hyperlink>")
        }
    }

    fn picture(&mut self, node: Node) {
        let id = node.attribute("src").unwrap_or_default();
        let alt = escape(node.attribute("alt").unwrap_or_default());
        let emu = |name: &str| {
            node.attribute(name)
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(1)
                * 9525
        };
        let (w, h) = (emu("width"), emu("height"));
        self.body.push_str(&format!(r#"<w:r><w:drawing><wp:inline>
<wp:extent cx="{w}" cy="{h}"/><wp:docPr id="{id}" name="Image {id}" descr="{alt}"/>
<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic>
<pic:nvPicPr><pic:cNvPr id="{id}" name="Image {id}"/><pic:cNvPicPr/></pic:nvPicPr>
<pic:blipFill><a:blip r:embed="img{id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>
<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>
</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#));
    }
}
