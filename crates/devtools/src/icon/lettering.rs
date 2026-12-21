use tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Transform};
use ttf_parser::{Face, OutlineBuilder};

use crate::{Result, invalid};

pub(super) fn draw(face: &Face<'_>, image: &mut Pixmap, center: (f32, f32), em: f32) -> Result<()> {
    let mut pen = 0.0;
    let mut glyphs = Vec::new();
    for ch in ['A', 'a'] {
        let id = face
            .glyph_index(ch)
            .ok_or_else(|| invalid(format!("字体缺少 {ch}")))?;
        let mut builder = Builder(PathBuilder::new());
        face.outline_glyph(id, &mut builder)
            .ok_or_else(|| invalid(format!("字体缺少 {ch} 的轮廓")))?;
        if let Some(path) = builder
            .0
            .finish()
            .and_then(|path| path.transform(Transform::from_translate(pen, 0.0)))
        {
            glyphs.push(path);
        }
        pen += f32::from(face.glyph_hor_advance(id).unwrap_or_default());
    }
    let scale = em / f32::from(face.units_per_em());
    let bounds = glyphs
        .iter()
        .map(Path::bounds)
        .reduce(|a, b| a.join(&b).unwrap_or(a))
        .ok_or_else(|| invalid("字体轮廓为空"))?;
    let transform = Transform::from_scale(scale, scale).post_translate(
        center.0 - (bounds.left() + bounds.right()) * scale / 2.0,
        center.1 - (bounds.top() + bounds.bottom()) * scale / 2.0,
    );
    let mut paint = Paint::default();
    paint.set_color_rgba8(11, 13, 18, 255);
    for glyph in &glyphs {
        image.fill_path(glyph, &paint, FillRule::Winding, transform, None);
    }
    Ok(())
}

struct Builder(PathBuilder);

impl OutlineBuilder for Builder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, -y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, -y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, -y1, x, -y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, -y1, x2, -y2, x, -y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}
