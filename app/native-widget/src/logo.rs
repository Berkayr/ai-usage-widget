//! Provider logos as shapes with a fill, which is all their SVG files contain.

use roxmltree::{Document, Node};
use slint::{Color, ModelRc, VecModel};

use crate::Shape;
use crate::look::parse_color;

/// The size of every logo in its own units.
const BOX: f32 = 24.0;

pub fn shapes(svg: &str, text: Color) -> ModelRc<Shape> {
    let Ok(document) = Document::parse(svg) else { return ModelRc::default() };
    let paths = document.descendants().filter(|node| node.has_tag_name("path"));
    let shapes = paths.filter_map(|path| {
        let fill = path.ancestors().find_map(|node| node.attribute("fill")).unwrap_or("currentColor");
        let gradient = fill.strip_prefix("url(#").and_then(|name| name.strip_suffix(')'));
        let shape = match gradient {
            Some(name) => gradient_shape(document.descendants().find(|node| node.attribute("id") == Some(name))?),
            None => {
                let color = parse_color(fill, text).unwrap_or(text);
                Shape { start: color, middle: color, end: color, ..Shape::default() }
            }
        };
        Some(Shape { commands: path.attribute("d")?.into(), ..shape })
    });
    ModelRc::new(VecModel::from(shapes.collect::<Vec<_>>()))
}

/// Slint and CSS run a gradient through the whole box, SVG between two points.
/// shortcut: linear gradients of up to three colors, enough until a logo has more.
fn gradient_shape(gradient: Node) -> Shape {
    let number = |node: Node, name: &str| node.attribute(name).and_then(|text| text.parse::<f32>().ok()).unwrap_or_default();
    let (x, y) = (number(gradient, "x1"), number(gradient, "y1"));
    let (across, down) = (number(gradient, "x2") - x, number(gradient, "y2") - y);
    let length = across.hypot(down).max(f32::EPSILON);
    let (across, down) = (across / length, down / length);
    let full = BOX * (across.abs() + down.abs());
    let origin = ((x - BOX / 2.0) * across + (y - BOX / 2.0) * down) / full + 0.5;
    let stops: Vec<_> = gradient.children().filter(|node| node.has_tag_name("stop")).collect();
    let stop = |index: usize| {
        let Some(stop) = stops.get(index.min(stops.len().saturating_sub(1))) else { return Default::default() };
        let color = stop.attribute("stop-color").and_then(|text| parse_color(text, Color::default())).unwrap_or_default();
        let opacity = stop.attribute("stop-opacity").and_then(|text| text.parse().ok()).unwrap_or(1.0);
        (color.with_alpha(opacity), origin + number(*stop, "offset") * length / full)
    };
    let ((start, start_at), (middle, middle_at), (end, end_at)) = (stop(0), stop(1), stop(2));
    let angle = across.atan2(-down).to_degrees();
    Shape { angle, start, start_at, middle, middle_at, end, end_at, ..Shape::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    #[test]
    fn every_logo_has_its_shapes() {
        for (id, _, svg) in crate::model::NAMES {
            assert_eq!(shapes(svg, Color::default()).row_count(), svg.matches("<path").count(), "{id}");
        }
    }
}
