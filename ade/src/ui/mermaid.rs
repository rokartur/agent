//! A Mermaid text as an SVG, for a reply and for a file. The web draws with pele, which has its own sizes: flowcharts get
//! them here, and the other kinds of diagrams keep Mermaid's.

use std::sync::Arc;

use gpui_kit::{TextSystem, font, px};

/// What the renderer says of a text that is no diagram.
pub const UNKNOWN: &str = "No Mermaid diagram type detected";

/// As hex.
#[derive(Clone, PartialEq)]
pub struct Colors {
    pub ground: String,
    pub ink: String,
    /// Of a node, and of what holds nodes.
    pub fill: String,
    pub inner: String,
    pub border: String,
    pub muted: String,
}

/// The drawing of `source`, or why there is none.
pub fn draw(source: &str, colors: &Colors, fonts: &Arc<TextSystem>) -> Result<String, String> {
    let theme = serde_json::json!({
        "theme": "base",
        "securityLevel": "strict",
        // What `sans-serif` is to Chromium, on macOS and elsewhere.
        "fontFamily": "Helvetica, Arial, sans-serif",
        "maxEdges": 2048,
        "flowchart": { "minNodeWidth": 0, "padding": 12, "nodeSpacing": 48, "rankSpacing": 48, "diagramPadding": 8 },
        "themeVariables": {
            "useGradient": false, "radius": 4, "nodeBorder": colors.border,
            "background": colors.ground, "primaryColor": colors.fill, "primaryBorderColor": colors.border, "primaryTextColor": colors.ink,
            "secondaryColor": colors.inner, "tertiaryColor": colors.ground, "lineColor": colors.ink, "textColor": colors.ink, "titleColor": colors.ink,
            "edgeLabelBackground": colors.ground, "clusterBkg": colors.inner, "clusterBorder": colors.border, "noteBkgColor": colors.fill,
            "noteTextColor": colors.ink, "noteBorderColor": colors.border, "signalColor": colors.ink, "labelTextColor": colors.muted
        }
    });
    let flowchart = source.trim_start().starts_with("graph") || source.trim_start().starts_with("flowchart");
    let helvetica = fonts.resolve_font(&font("Helvetica"));
    let fonts = fonts.clone();
    // The renderer guesses widths without a font. It leaves 16 px at either side of a node's label; pele leaves 18, and
    // makes no node narrower than 48.
    let width = move |line: &str, style: &merman::svg::TextStyle| {
        let width = line.chars().map(|char| fonts.advance(helvetica, px(style.font_size as f32), char).ok().map(|size| f64::from(size.width.as_f32()))).sum::<Option<f64>>()?;
        Some(if flowchart { width.max(12.) + 4. } else { width })
    };
    let engine = merman::MermaidEngine::new().with_site_config(merman::SourcePresentationConfig::from_value(theme));
    let mut request = merman::SvgRequest::default().with_prefer_shoal_layout(false).with_environment(merman::SvgEnvironment::default().with_line_width_measurer(width));
    request.pipeline = Some(merman::svg::SvgPipeline::resvg_safe());
    match merman::Renderer::new().with_presentation_engine(engine).render(merman::RenderRequest::svg(source, merman::OperationControl::new(), request)) {
        Ok(merman::RenderOutput::Svg(Some(drawing))) if flowchart => Ok(with_lower_letters(&with_small_arrows(drawing.svg()))),
        Ok(merman::RenderOutput::Svg(Some(drawing))) => Ok(drawing.svg().to_string()),
        Ok(_) | Err(merman::RenderError::NoDiagram) => Err(UNKNOWN.into()),
        Err(error) => Err(error.to_string()),
    }
}

/// `svg` with pele's arrow heads at the edges of a flowchart: smaller, and reaching the node, 4 px past the line's end.
fn with_small_arrows(svg: &str) -> String {
    let mut parts = svg.split("<marker ");
    let mut drawn = parts.next().unwrap_or_default().to_string();
    for part in parts {
        drawn.push_str("<marker ");
        let id = part.split('"').nth(1).unwrap_or_default();
        let path = match id {
            _ if id.ends_with("pointEnd-margin") => "M0,0L8,3.36L0,6.72z",
            _ if id.ends_with("pointStart-margin") => "M8,0L0,3.36L8,6.72z",
            _ => {
                drawn.push_str(part);
                continue;
            }
        };
        let rest = part.split_once("</marker>").map_or("", |(_, rest)| rest);
        drawn.push_str(&format!(
            r#"id="{id}" class="marker" viewBox="0 0 8 6.72" refX="4" refY="3.36" markerUnits="userSpaceOnUse" markerWidth="8" markerHeight="6.72" orient="auto"><path d="{path}" style="stroke-width:0"/></marker>{rest}"#
        ));
    }
    drawn
}

/// `svg` with its letters as low as pele's, which stand 0.35 em under the middle of a line. A renderer that centers them
/// by the font's height puts Helvetica's a pixel above that.
fn with_lower_letters(svg: &str) -> String {
    svg.replace(r#" dominant-baseline="central" alignment-baseline="central""#, r#" dy="0.35em""#)
        .replace("dominant-baseline:central;alignment-baseline:central;", "")
}

/// Colors for a test.
#[cfg(test)]
pub fn greys() -> Colors {
    let [ground, ink, fill, inner, border, muted] = ["#ffffff", "#111111", "#eeeeee", "#dddddd", "#cccccc", "#666666"].map(String::from);
    Colors { ground, ink, fill, inner, border, muted }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn a_flowchart_has_the_sizes_of_the_web(cx: &mut gpui_kit::TestAppContext) {
        let fonts = cx.update(|cx| cx.text_system().clone());
        let colors = greys();
        let drawing = draw("graph TD; A-->B; B<-->C", &colors, &fonts).unwrap();
        assert!(drawing.contains(r#"height="48" rx="4" ry="4""#), "{drawing}");
        // Both heads are pele's, and each line still names one that is there.
        for (end, path) in [("pointEnd-margin", "M0,0L8,3.36L0,6.72z"), ("pointStart-margin", "M8,0L0,3.36L8,6.72z")] {
            let id = drawing.split(end).next().unwrap().rsplit('"').next().unwrap();
            assert!(drawing.contains(&format!(r##"url(#{id}{end})"##)) && drawing.contains(path), "{drawing}");
        }
        assert!(drawing.contains(r#"dy="0.35em""#) && !drawing.contains("alignment-baseline"), "{drawing}");
        assert_eq!(draw("not a diagram", &colors, &fonts).err().as_deref(), Some(UNKNOWN));
    }
}
