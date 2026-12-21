use ttf_parser::{Face, GlyphId, OutlineBuilder};

use crate::error::FontError;

/// Maximum coordinate magnitude permitted in nominal outline space (`loadImported`).
pub const MAX_OUTLINE_COORD: i32 = 14_000;

/// Maximum point count per glyph outline (`loadImported`).
pub const MAX_OUTLINE_POINTS: usize = 8_192;

/// 2D integer point in Y-down nominal or scaled glyph space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// Edge segment within a closed glyph contour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Segment {
    Line(Point),
    Quad { ctrl: Point, end: Point },
}

impl Segment {
    pub fn end_point(self) -> Point {
        match self {
            Self::Line(p) => p,
            Self::Quad { end, .. } => end,
        }
    }
}

/// Single closed contour starting at `start`; final implicit line back to `start` is omitted.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Contour {
    pub start: Point,
    pub segments: Vec<Segment>,
}

/// Axis-aligned bounding box over contour on-curve vertices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BBox {
    pub min_x: i32,
    pub min_y: i32,
    pub max_x: i32,
    pub max_y: i32,
}

/// Neutral glyph outline consumed by SVG preview and future `rage::gfx` CompactFont encoding.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GlyphOutline {
    pub advance: i32,
    pub bbox: Option<BBox>,
    pub contours: Vec<Contour>,
}

impl GlyphOutline {
    pub fn point_count(&self) -> usize {
        self.contours.iter().map(|c| c.segments.len() + 1).sum()
    }
}

/// Rounding matching JavaScript `Math.round` (ties toward +infinity, so `-0.5 -> 0`).
pub(crate) fn js_round(value: f64) -> i32 {
    (value + 0.5).floor() as i32
}

/// Extracts a glyph outline from `face` into Y-down `nominal` space, converting cubics to quads,
/// normalizing winding, and enforcing coordinate/complexity limits.
pub(crate) fn extract_glyph_outline(
    face: &Face<'_>,
    glyph_id: GlyphId,
    nominal: u16,
) -> Result<GlyphOutline, FontError> {
    let scale = f64::from(nominal) / f64::from(face.units_per_em());
    let advance = face
        .glyph_hor_advance(glyph_id)
        .map_or(0, |adv| js_round(f64::from(adv) * scale));

    let mut collector = ContourCollector::new(scale);
    face.outline_glyph(glyph_id, &mut collector);

    let contours = normalize_contours(collector.contours);
    validate_outline_limits(&contours)?;
    let bbox = compute_bbox(&contours);
    Ok(GlyphOutline {
        advance,
        bbox,
        contours,
    })
}

/// Validates coordinate bounds (`[-14000, 14000]`) and point count (`<= 8192`).
pub fn validate_outline_limits(contours: &[Contour]) -> Result<(), FontError> {
    let mut points = 0usize;
    for contour in contours {
        points += contour.segments.len() + 1;
        check_point(contour.start)?;
        for seg in &contour.segments {
            match *seg {
                Segment::Line(end) => check_point(end)?,
                Segment::Quad { ctrl, end } => {
                    check_point(ctrl)?;
                    check_point(end)?;
                }
            }
        }
    }
    if points > MAX_OUTLINE_POINTS {
        return Err(FontError::OutlineComplexityLimit);
    }
    Ok(())
}

/// Computes bounding box across contour on-curve vertices (matching `encodeOutline` / `Qh`).
pub fn compute_bbox(contours: &[Contour]) -> Option<BBox> {
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    let mut any = false;

    for contour in contours {
        any = true;
        include_point(
            contour.start,
            &mut min_x,
            &mut min_y,
            &mut max_x,
            &mut max_y,
        );
        for seg in &contour.segments {
            include_point(
                seg.end_point(),
                &mut min_x,
                &mut min_y,
                &mut max_x,
                &mut max_y,
            );
        }
    }
    any.then_some(BBox {
        min_x,
        min_y,
        max_x,
        max_y,
    })
}

fn include_point(p: Point, min_x: &mut i32, min_y: &mut i32, max_x: &mut i32, max_y: &mut i32) {
    *min_x = (*min_x).min(p.x);
    *min_y = (*min_y).min(p.y);
    *max_x = (*max_x).max(p.x);
    *max_y = (*max_y).max(p.y);
}

fn check_point(p: Point) -> Result<(), FontError> {
    if p.x < -MAX_OUTLINE_COORD
        || p.x > MAX_OUTLINE_COORD
        || p.y < -MAX_OUTLINE_COORD
        || p.y > MAX_OUTLINE_COORD
    {
        return Err(FontError::OutlineCoordinateLimit);
    }
    Ok(())
}

struct ContourCollector {
    scale: f64,
    tol: f64,
    cur: (f64, f64),
    contours: Vec<Contour>,
}

impl ContourCollector {
    fn new(scale: f64) -> Self {
        Self {
            scale,
            tol: 0.5 / scale,
            cur: (0.0, 0.0),
            contours: Vec::new(),
        }
    }

    fn to_point(&self, x: f64, y: f64) -> Point {
        Point {
            x: js_round(x * self.scale),
            y: js_round(-y * self.scale),
        }
    }
}

impl OutlineBuilder for ContourCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        let (xf, yf) = (f64::from(x), f64::from(y));
        let start = self.to_point(xf, yf);
        self.contours.push(Contour {
            start,
            segments: Vec::new(),
        });
        self.cur = (xf, yf);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (xf, yf) = (f64::from(x), f64::from(y));
        let end = self.to_point(xf, yf);
        if let Some(contour) = self.contours.last_mut() {
            contour.segments.push(Segment::Line(end));
        }
        self.cur = (xf, yf);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1f, y1f, xf, yf) = (f64::from(x1), f64::from(y1), f64::from(x), f64::from(y));
        let ctrl = self.to_point(x1f, y1f);
        let end = self.to_point(xf, yf);
        if let Some(contour) = self.contours.last_mut() {
            contour.segments.push(Segment::Quad { ctrl, end });
        }
        self.cur = (xf, yf);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let c1 = (f64::from(x1), f64::from(y1));
        let c2 = (f64::from(x2), f64::from(y2));
        let p3 = (f64::from(x), f64::from(y));
        let mut quads = Vec::new();
        cubic_to_quads(self.cur, c1, c2, p3, self.tol, 0, &mut quads);
        let segs: Vec<Segment> = quads
            .into_iter()
            .map(|(q, e)| Segment::Quad {
                ctrl: self.to_point(q.0, q.1),
                end: self.to_point(e.0, e.1),
            })
            .collect();
        if let Some(contour) = self.contours.last_mut() {
            contour.segments.extend(segs);
        }
        self.cur = p3;
    }

    fn close(&mut self) {}
}

type QuadCurve = ((f64, f64), (f64, f64));

/// Converts a cubic Bezier to quadratic Beziers using midpoint subdivision matching `tools/ttf.mjs`.
pub(crate) fn cubic_to_quads(
    p0: (f64, f64),
    c1: (f64, f64),
    c2: (f64, f64),
    p3: (f64, f64),
    tol: f64,
    depth: u8,
    out: &mut Vec<QuadCurve>,
) {
    let dx = p3.0 - 3.0 * c2.0 + 3.0 * c1.0 - p0.0;
    let dy = p3.1 - 3.0 * c2.1 + 3.0 * c1.1 - p0.1;
    let err = dx.hypot(dy) * 3.0_f64.sqrt() / 36.0;
    if err <= tol || depth > 6 {
        let qx = (3.0 * (c1.0 + c2.0) - p0.0 - p3.0) / 4.0;
        let qy = (3.0 * (c1.1 + c2.1) - p0.1 - p3.1) / 4.0;
        out.push(((qx, qy), p3));
        return;
    }
    let mid = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let a = mid(p0, c1);
    let b = mid(c1, c2);
    let c = mid(c2, p3);
    let d = mid(a, b);
    let e = mid(b, c);
    let f = mid(d, e);
    cubic_to_quads(p0, a, d, f, tol, depth + 1, out);
    cubic_to_quads(f, e, c, p3, tol, depth + 1, out);
}

fn normalize_contours(raw: Vec<Contour>) -> Vec<Contour> {
    let mut clean: Vec<Contour> = raw
        .into_iter()
        .filter_map(|c| {
            let mut segs = Vec::with_capacity(c.segments.len());
            let mut last = c.start;
            for sg in c.segments {
                let end = sg.end_point();
                if matches!(sg, Segment::Line(_)) && end == last {
                    continue;
                }
                segs.push(sg);
                last = end;
            }
            if let Some(Segment::Line(end)) = segs.last()
                && *end == c.start
            {
                segs.pop();
            }
            (!segs.is_empty()).then_some(Contour {
                start: c.start,
                segments: segs,
            })
        })
        .collect();

    if clean.is_empty() {
        return clean;
    }

    let areas: Vec<f64> = clean.iter().map(contour_signed_area).collect();
    let mut big = 0usize;
    for i in 1..areas.len() {
        if areas[i].abs() > areas[big].abs() {
            big = i;
        }
    }
    if areas[big] > 0.0 {
        return clean;
    }

    for contour in &mut clean {
        reverse_contour(contour);
    }
    clean
}

fn contour_signed_area(contour: &Contour) -> f64 {
    let mut pts = Vec::with_capacity(contour.segments.len() + 1);
    pts.push(contour.start);
    for seg in &contour.segments {
        pts.push(seg.end_point());
    }
    let mut area = 0.0;
    for i in 0..pts.len() {
        let p1 = pts[i];
        let p2 = pts[(i + 1) % pts.len()];
        area += f64::from(p1.x) * f64::from(p2.y) - f64::from(p2.x) * f64::from(p1.y);
    }
    area / 2.0
}

fn reverse_contour(contour: &mut Contour) {
    let mut pts = Vec::with_capacity(contour.segments.len() + 1);
    pts.push(contour.start);
    for seg in &contour.segments {
        pts.push(seg.end_point());
    }
    let new_start = *pts.last().unwrap_or(&contour.start);
    let mut reversed = Vec::with_capacity(contour.segments.len());
    for (i, seg) in contour.segments.iter().enumerate().rev() {
        let prev = pts[i];
        reversed.push(match *seg {
            Segment::Line(_) => Segment::Line(prev),
            Segment::Quad { ctrl, .. } => Segment::Quad { ctrl, end: prev },
        });
    }
    contour.start = new_start;
    contour.segments = reversed;
}
