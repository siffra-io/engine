//! Excel's cell looks as Grid's (step 5): font, fill, border, alignment
//! and number format, in the part keys the app reads (`apps/web/src/engine/
//! host/looks.ts`). What Grid has an exact form for comes across; what it
//! hasn't is named, so the report can list it.

use calamine::{
    Border, BorderStyle, Color, FillPattern, Font, FontStyle, FontWeight, HorizontalAlignment,
    Style, TextRotation, UnderlineStyle, VerticalAlignment,
};

use crate::wire::Value;

/// A look as the engine stores it (R60): font, fill, border, alignment and
/// protection parts, and a number format code.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub parts: [Option<Vec<(String, Value)>>; 5],
    pub format: Option<String>,
}

impl Look {
    pub fn is_empty(&self) -> bool {
        self.parts.iter().all(Option::is_none) && self.format.is_none()
    }
}

/// One Excel style as Grid's: the look, what had no exact form and was
/// left out, and what came across only close to Excel's.
#[derive(Clone, Debug, Default)]
pub struct Converted {
    pub look: Look,
    pub dropped: Vec<&'static str>,
    pub close: Vec<&'static str>,
    /// Whether Excel's style sets anything at all.
    pub styled: bool,
}

/// Board S3's sizes, in px, as the app stores them.
const SMALL: f64 = 11.0;
const LARGE: f64 = 16.0;

fn hex(c: &Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c.red, c.green, c.blue)
}

fn black(c: &Color) -> bool {
    c.red == 0 && c.green == 0 && c.blue == 0
}

fn yes() -> Value {
    Value::Boolean(true)
}

/// One Excel style as Grid's. `base` is the workbook's own font (its first
/// style's): a larger size is Large, a smaller one Small, and another font
/// shows in Grid's own.
pub fn convert(style: &Style, base: Option<&Font>) -> Converted {
    let mut out = Converted::default();
    let mut font = Vec::new();
    if let Some(f) = &style.font {
        if f.weight == FontWeight::Bold {
            font.push(("bold".into(), yes()));
        }
        if f.style == FontStyle::Italic {
            font.push(("italic".into(), yes()));
        }
        match f.underline {
            UnderlineStyle::None => {}
            UnderlineStyle::Single => font.push(("underline".into(), yes())),
            _ => {
                font.push(("underline".into(), yes()));
                out.close.push("double or accounting underline (single)");
            }
        }
        if f.strikethrough {
            font.push(("strike".into(), yes()));
        }
        if let (Some(name), Some(base)) = (&f.name, base)
            && base
                .name
                .as_ref()
                .is_some_and(|b| !b.eq_ignore_ascii_case(name))
        {
            out.close.push("another font (shown in Grid's own)");
        }
        if let (Some(size), Some(base)) = (f.size, base.and_then(|b| b.size))
            && (size - base).abs() > 0.01
        {
            font.push((
                "size".into(),
                Value::Number(if size > base { LARGE } else { SMALL }),
            ));
            out.close.push("font size (Small or Large)");
        }
        if let Some(c) = &f.color
            && !black(c)
        {
            font.push(("color".into(), Value::Text(hex(c))));
        }
    }
    let mut fill = Vec::new();
    if let Some(f) = &style.fill {
        match f.pattern {
            FillPattern::None => {}
            FillPattern::Solid => {
                if let Some(c) = f.foreground_color.as_ref().or(f.background_color.as_ref()) {
                    fill.push(("color".into(), Value::Text(hex(c))));
                }
            }
            _ => out.dropped.push("patterned fill"),
        }
    }
    let mut border = Vec::new();
    if let Some(b) = &style.borders {
        for (side, line) in [
            ("top", &b.top),
            ("right", &b.right),
            ("bottom", &b.bottom),
            ("left", &b.left),
        ] {
            side_of(side, line, &mut border, &mut out);
        }
        if b.diagonal_down.style != BorderStyle::None || b.diagonal_up.style != BorderStyle::None {
            out.dropped.push("diagonal border");
        }
    }
    let mut alignment = Vec::new();
    if let Some(a) = &style.alignment {
        match a.horizontal {
            HorizontalAlignment::Left => {
                alignment.push(("horizontal".into(), Value::Text("left".into())))
            }
            HorizontalAlignment::Center => {
                alignment.push(("horizontal".into(), Value::Text("center".into())));
            }
            HorizontalAlignment::Right => {
                alignment.push(("horizontal".into(), Value::Text("right".into())))
            }
            HorizontalAlignment::CenterContinuous => {
                alignment.push(("horizontal".into(), Value::Text("center".into())));
                out.close.push("centred across cells (centred in its cell)");
            }
            HorizontalAlignment::Justify | HorizontalAlignment::Distributed => {
                out.dropped.push("justified text");
            }
            HorizontalAlignment::Fill => out.dropped.push("fill alignment (repeat to fit)"),
            _ => {}
        }
        if a.vertical == VerticalAlignment::Top {
            alignment.push(("vertical".into(), Value::Text("top".into())));
        }
        if matches!(
            a.vertical,
            VerticalAlignment::Justify | VerticalAlignment::Distributed
        ) {
            out.dropped.push("justified text");
        }
        if let Some(n) = a.indent.filter(|&n| n > 0) {
            alignment.push(("indent".into(), Value::Number(f64::from(n.min(4)))));
            if n > 4 {
                out.close.push("indent over 4 (4)");
            }
        }
        if a.wrap_text {
            alignment.push(("overflow".into(), Value::Text("wrap".into())));
        }
        if a.text_rotation != TextRotation::None {
            out.dropped.push("rotated text");
        }
        if a.shrink_to_fit {
            out.dropped.push("shrink to fit");
        }
    }
    let format = style
        .number_format
        .as_ref()
        .map(|f| f.format_code.clone())
        .filter(|code| !code.is_empty() && !code.eq_ignore_ascii_case("General"));
    let part = |v: Vec<(String, Value)>| (!v.is_empty()).then_some(v);
    out.look = Look {
        parts: [part(font), part(fill), part(border), part(alignment), None],
        format,
    };
    out.styled = !out.look.is_empty() || !out.dropped.is_empty() || !out.close.is_empty();
    out
}

/// One side of a cell's border: plain for thin, strong for medium or thick,
/// double, or dashed for the dashed and dotted kinds.
fn side_of(
    side: &'static str,
    line: &Border,
    out: &mut Vec<(String, Value)>,
    seen: &mut Converted,
) {
    let (strong, kind) = match line.style {
        BorderStyle::None => return,
        BorderStyle::Thin => (false, None),
        BorderStyle::Medium | BorderStyle::Thick => (true, None),
        BorderStyle::Double => (false, Some("double")),
        BorderStyle::Dashed => (false, Some("dashed")),
        BorderStyle::MediumDashed => (true, Some("dashed")),
        BorderStyle::Hair => {
            seen.close.push("hairline border (thin)");
            (false, None)
        }
        BorderStyle::Dotted | BorderStyle::DashDot | BorderStyle::DashDotDot => {
            seen.close.push("dotted border (dashed)");
            (false, Some("dashed"))
        }
        _ => {
            seen.close.push("dotted border (dashed)");
            (true, Some("dashed"))
        }
    };
    out.push((side.to_string(), yes()));
    if strong {
        out.push((format!("{side}Weight"), Value::Text("strong".into())));
    }
    if let Some(kind) = kind {
        out.push((format!("{side}Line"), Value::Text(kind.into())));
    }
    if let Some(c) = &line.color
        && !black(c)
    {
        out.push((format!("{side}Color"), Value::Text(hex(c))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_style_sets_nothing() {
        let c = convert(&Style::default(), None);
        assert!(!c.styled);
        assert!(c.look.is_empty());
    }
}
