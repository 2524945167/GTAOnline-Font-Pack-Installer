use serde::Deserialize;

pub type Rgb = [u8; 3];

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cool {
    /// 单个色相范围，单位为度。
    hue: Option<[f64; 2]>,
    /// 多个色相范围，单位为度。
    hues: Option<Vec<[f64; 2]>>,
    #[serde(default)]
    /// 最低饱和度。
    min_sat: f64,
    #[serde(default)]
    /// 浅色判断阈值。
    pale: f64,
    #[serde(default)]
    /// 为真时处理所有色相。
    pub all: bool,
    /// 目标 RGB 颜色。
    #[schemars(extend("x-color" = "rgb"))]
    to: Rgb,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub struct Probe {
    #[serde(rename = "box")]
    /// 探测区域的坐标，顺序为最小 X、最大 X、最小 Y、最大 Y。
    bounds: [f64; 4],
    /// 区域内地图灯的目标 RGB。
    #[schemars(extend("x-color" = "rgb"))]
    pub map: Option<Rgb>,
    /// 区域内远景灯的目标 RGB。
    #[schemars(extend("x-color" = "rgb"))]
    pub lod: Option<Rgb>,
}

impl Probe {
    pub fn contains(&self, [x, y, _]: [f64; 3]) -> bool {
        let [x0, x1, y0, y1] = self.bounds;
        x >= x0 && x <= x1 && y >= y0 && y <= y1
    }
}

impl Cool {
    pub fn warm(&self, rgb: Rgb) -> Option<(Rgb, f64)> {
        let (h, s) = hue(rgb);
        let ranges = self.hues.as_deref().unwrap_or(self.hue.as_slice());
        (s < self.pale
            || (s >= self.min_sat && ranges.iter().any(|&[min, max]| h >= min && h <= max)))
        .then(|| (self.to, luma(rgb) / luma(self.to)))
    }
}

fn hue(rgb: Rgb) -> (f64, f64) {
    let [r, g, b] = rgb.map(f64::from);
    let max = r.max(g).max(b);
    let c = max - r.min(g).min(b);
    if c == 0.0 {
        return (0.0, 0.0);
    }
    let h = if max == r {
        ((g - b) / c) % 6.0
    } else if max == g {
        (b - r) / c + 2.0
    } else {
        (r - g) / c + 4.0
    };
    ((h * 60.0 + 360.0) % 360.0, c / max)
}

pub fn luma(rgb: Rgb) -> f64 {
    let [r, g, b] = rgb.map(f64::from);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn pale(rgb: Rgb) -> bool {
    let (h, s) = hue(rgb);
    s < 0.06 || ((140.0..=260.0).contains(&h) && s < 0.6)
}

pub fn tame(rgb: Rgb) -> bool {
    let (h, s) = hue(rgb);
    s < 0.15 || (15.0..=75.0).contains(&h) || (140.0..=215.0).contains(&h)
}
