use std::f32::consts::TAU;

use image::{GrayImage, Luma, RgbaImage, imageops};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, Point, SpreadMode, Transform,
};
use ttf_parser::Face;

use crate::{Result, invalid};

const SIDE: u32 = 1024;
const MID: f32 = SIDE as f32 / 2.0;
const CHROME: [(f32, [u8; 3]); 5] = [
    (0.0, [251, 252, 255]),
    (0.36, [221, 226, 234]),
    (0.52, [164, 174, 192]),
    (0.72, [230, 234, 241]),
    (1.0, [188, 196, 210]),
];

pub(super) fn master(face: &Face<'_>, simple: bool) -> Result<RgbaImage> {
    let mut image = pixmap()?;
    let (tile, outer_mask) = background(&mut image, simple)?;

    let (rect, radius) = if simple {
        ([190.0, 250.0, 834.0, 774.0], 90.0)
    } else {
        card(
            &mut image,
            [250.0, 236.0, 790.0, 640.0],
            64.0,
            90,
            Transform::from_rotate_at(-7.0, MID, 440.0),
        )?;
        ([212.0, 300.0, 812.0, 724.0], 70.0)
    };
    shadow(&mut image, &tile, rect, radius, &outer_mask)?;
    card(&mut image, rect, radius, 255, Transform::identity())?;
    let (em, y) = if simple {
        (400.0, 512.0)
    } else {
        (330.0, 494.0)
    };
    super::lettering::draw(face, &mut image, (MID, y), em)?;
    if !simple {
        let mut paint = Paint::default();
        paint.set_color_rgba8(11, 13, 18, 70);
        image.fill_path(
            &rounded([300.0, 640.0, 724.0, 660.0], 10.0)?,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    RgbaImage::from_raw(SIDE, SIDE, image.take()).ok_or_else(|| invalid("图标像素尺寸无效"))
}

fn background(image: &mut Pixmap, simple: bool) -> Result<(Path, Mask)> {
    let inset = if simple { 24.0 } else { 40.0 };
    let tile = squircle(inset)?;
    let inner = squircle(inset + 6.0)?;
    let outer_mask = mask(&tile)?;
    let inner_mask = mask(&inner)?;
    let rim: Vec<_> = outer_mask
        .data()
        .iter()
        .zip(inner_mask.data())
        .map(|(a, b)| a.saturating_sub(*b))
        .collect();
    let rim_mask = make_mask(rim)?;
    let base = gradient(
        0.0,
        SIDE as f32,
        &[
            (0.0, [40, 45, 56]),
            (0.55, [19, 22, 29]),
            (1.0, [9, 10, 14]),
        ],
        255,
    )?;
    image.fill_path(&tile, &base, FillRule::Winding, Transform::identity(), None);
    glow(image, &tile)?;
    let rim = Paint {
        shader: LinearGradient::new(
            Point::from_xy(0.0, 0.0),
            Point::from_xy(0.0, SIDE as f32),
            [(0.0, 120), (0.35, 25), (1.0, 10)]
                .into_iter()
                .map(|(t, a)| GradientStop::new(t, Color::from_rgba8(255, 255, 255, a)))
                .collect(),
            SpreadMode::Pad,
            Transform::identity(),
        )
        .ok_or_else(|| invalid("无法创建边缘渐变"))?,
        ..Paint::default()
    };
    image.fill_path(
        &tile,
        &rim,
        FillRule::Winding,
        Transform::identity(),
        Some(&rim_mask),
    );

    Ok((tile, outer_mask))
}

fn pixmap() -> Result<Pixmap> {
    Pixmap::new(SIDE, SIDE).ok_or_else(|| invalid("无法分配图标画布"))
}

fn make_mask(bytes: Vec<u8>) -> Result<Mask> {
    let size = tiny_skia::IntSize::from_wh(SIDE, SIDE).ok_or_else(|| invalid("遮罩尺寸无效"))?;
    Mask::from_vec(bytes, size).ok_or_else(|| invalid("遮罩长度无效"))
}

fn mask(path: &Path) -> Result<Mask> {
    let mut mask = Mask::new(SIDE, SIDE).ok_or_else(|| invalid("无法分配遮罩"))?;
    mask.fill_path(path, FillRule::Winding, true, Transform::identity());
    Ok(mask)
}

fn glow(image: &mut Pixmap, tile: &Path) -> Result<()> {
    let halo = GrayImage::from_fn(SIDE + 1024, SIDE + 1024, |x, y| {
        let (dx, dy) = (x as f32 - 862.0, y as f32 - 512.0);
        Luma([if (dx / 550.0).powi(2) + (dy / 420.0).powi(2) <= 1.0 {
            90
        } else {
            0
        }])
    });
    let blurred = imageops::fast_blur(&halo, 120.0);
    let crop = imageops::crop_imm(&blurred, 512, 512, SIDE, SIDE).to_image();
    let light = make_mask(crop.into_raw())?;
    let mut paint = Paint::default();
    paint.set_color(Color::WHITE);
    image.fill_path(
        tile,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        Some(&light),
    );
    Ok(())
}

fn shadow(
    image: &mut Pixmap,
    tile: &Path,
    mut rect: [f32; 4],
    radius: f32,
    clip: &Mask,
) -> Result<()> {
    rect[1] += 26.0;
    rect[3] += 26.0;
    let outline = mask(&rounded(rect, radius)?)?;
    let alpha = outline
        .data()
        .iter()
        .map(|&x| (u16::from(x) * 170 / 255) as u8)
        .collect();
    let image_mask =
        GrayImage::from_raw(SIDE, SIDE, alpha).ok_or_else(|| invalid("阴影遮罩无效"))?;
    let blurred = imageops::fast_blur(&image_mask, 34.0);
    let clipped = blurred
        .into_raw()
        .into_iter()
        .zip(clip.data())
        .map(|(a, &b)| (u16::from(a) * u16::from(b) / 255) as u8)
        .collect();
    let mut paint = Paint::default();
    paint.set_color(Color::BLACK);
    image.fill_path(
        tile,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        Some(&make_mask(clipped)?),
    );
    Ok(())
}

fn gradient(top: f32, bottom: f32, stops: &[(f32, [u8; 3])], alpha: u8) -> Result<Paint<'static>> {
    let shader = LinearGradient::new(
        Point::from_xy(0.0, top),
        Point::from_xy(0.0, bottom),
        stops
            .iter()
            .map(|&(t, [r, g, b])| GradientStop::new(t, Color::from_rgba8(r, g, b, alpha)))
            .collect(),
        SpreadMode::Pad,
        Transform::identity(),
    )
    .ok_or_else(|| invalid("无法创建图标渐变"))?;
    Ok(Paint {
        shader,
        ..Paint::default()
    })
}

fn card(
    image: &mut Pixmap,
    rect: [f32; 4],
    radius: f32,
    opacity: u8,
    transform: Transform,
) -> Result<()> {
    let path = rounded(rect, radius)?;
    let paint = gradient(rect[1], rect[3], &CHROME, opacity)?;
    if transform == Transform::identity() {
        image.fill_path(&path, &paint, FillRule::Winding, transform, None);
    } else {
        let mut layer = pixmap()?;
        layer.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        let paint = PixmapPaint {
            quality: tiny_skia::FilterQuality::Bicubic,
            ..PixmapPaint::default()
        };
        image.draw_pixmap(0, 0, layer.as_ref(), &paint, transform, None);
    }
    Ok(())
}

fn squircle(inset: f32) -> Result<Path> {
    let radius = MID - inset;
    let mut path = PathBuilder::new();
    for i in 0..512 {
        let (sin, cos) = (i as f32 * TAU / 512.0).sin_cos();
        let magnitude = radius / (cos.abs().powi(5) + sin.abs().powi(5)).powf(0.2);
        let (x, y) = (MID + cos * magnitude, MID + sin * magnitude);
        if i == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path.close();
    path.finish().ok_or_else(|| invalid("超椭圆路径无效"))
}

fn rounded([l, t, r, b]: [f32; 4], radius: f32) -> Result<Path> {
    let mut path = PathBuilder::new();
    let d = radius * 0.552_284_8;
    path.move_to(l + radius, t);
    path.line_to(r - radius, t);
    path.cubic_to(r - radius + d, t, r, t + radius - d, r, t + radius);
    path.line_to(r, b - radius);
    path.cubic_to(r, b - radius + d, r - radius + d, b, r - radius, b);
    path.line_to(l + radius, b);
    path.cubic_to(l + radius - d, b, l, b - radius + d, l, b - radius);
    path.line_to(l, t + radius);
    path.cubic_to(l, t + radius - d, l + radius - d, t, l + radius, t);
    path.close();
    path.finish().ok_or_else(|| invalid("圆角矩形路径无效"))
}
