mod artwork;
mod lettering;

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

use image::{
    ImageEncoder, RgbaImage,
    codecs::{
        ico::{IcoEncoder, IcoFrame},
        png::{CompressionType, FilterType, PngEncoder},
    },
    imageops,
};
use ttf_parser::{Face, Tag};

use crate::{Result, invalid};

const SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];

pub fn generate(font: &Path, out: &Path) -> Result<Vec<PathBuf>> {
    let data = fs::read(font)?;
    let mut face = Face::parse(&data, 0).map_err(|err| invalid(format!("无法解析字体：{err}")))?;
    face.set_variation(Tag::from_bytes(b"wght"), 800.0)
        .ok_or_else(|| invalid("字体缺少 wght 可变轴"))?;
    let normal = artwork::master(&face, false)?;
    let simple = artwork::master(&face, true)?;
    fs::create_dir_all(out)?;
    let mut files = Vec::new();
    let mut frames = Vec::new();
    for (index, size) in SIZES.into_iter().enumerate() {
        let master = if size <= 24 { &simple } else { &normal };
        let mut resized = imageops::resize(master, size, size, imageops::FilterType::Lanczos3);
        for pixel in resized.pixels_mut() {
            let a = u32::from(pixel[3]);
            for channel in &mut pixel.0[..3] {
                *channel = (u32::from(*channel) * 255 + a / 2)
                    .checked_div(a)
                    .unwrap_or(0)
                    .min(255) as u8;
            }
        }
        let mut png = encode(&resized)?;
        if size <= 40 && png.len() > 1000 {
            let palette = color_quant::NeuQuant::new(1, 128, resized.as_raw());
            for pixel in resized.pixels_mut() {
                palette.map_pixel(&mut pixel.0);
            }
            let quantized = encode(&resized)?;
            if quantized.len() < png.len() {
                png = quantized;
            }
        }
        let file = out.join(format!("new-{}.png", index + 1));
        fs::write(&file, &png)?;
        files.push(file);
        frames.push(IcoFrame::with_encoded(
            png,
            size,
            size,
            image::ExtendedColorType::Rgba8,
        )?);
    }
    let ico = out.join("icon.ico");
    IcoEncoder::new(File::create(&ico)?).encode_images(&frames)?;
    files.push(ico);
    Ok(files)
}

fn encode(image: &RgbaImage) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Best, FilterType::Adaptive)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )?;
    Ok(bytes)
}
