//! Bilder fuer das Display des Geraets
use crate::config::{Color, Look, expand, home};
use crate::proto::{HEIGHT, Rgb, WIDTH};
use ab_glyph::{Font, FontRef, FontVec, PxScale, ScaleFont};
use image::{GrayImage, Luma, Rgb as Px, RgbImage, Rgba, RgbaImage, imageops};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

static DEJAVU: &[u8] = include_bytes!("../assets/DejaVuSans-Bold.ttf");

pub struct Painter {
    own: Option<FontVec>,
    base: FontRef<'static>,
    size: f32,
}

/// Mischt mit Deckkraft 0.0 bis 1.0 auf einen Kanal
fn blend(under: u8, over: u8, a: f32) -> u8 {
    (under as f32 + (over as f32 - under as f32) * a.clamp(0.0, 1.0)).round() as u8
}

impl Painter {
    pub fn new(font: &str, size: i64) -> Self {
        let own = (!font.is_empty()).then(|| std::fs::read(expand(font)).ok().and_then(|d| FontVec::try_from_vec(d).ok())).flatten();
        if !font.is_empty() && own.is_none() {
            eprintln!("Schrift nicht lesbar: {font}");
        }
        Self { own, base: FontRef::try_from_slice(DEJAVU).expect("eingebaute Schrift"), size: size as f32 }
    }

    /// Zeichnet mittig um (cx, cy). Die Groesse ist wie bei PIL die Geviertgroesse.
    fn text(&self, text: &str, size: f32, cx: f32, cy: f32, mut dot: impl FnMut(i32, i32, f32)) {
        let width = self.width(text, size);
        let scale = |f: &dyn Fn(f32) -> f32| PxScale::from(f(size));
        let base = self.base.as_scaled(scale(&|s| s * self.base.height_unscaled() / self.base.units_per_em().unwrap_or(1000.0)));
        let y = cy + (base.ascent() + base.descent()) / 2.0;
        let mut x = cx - width / 2.0;
        for ch in text.chars() {
            let mut put = |g: Option<ab_glyph::OutlinedGlyph>| {
                if let Some(g) = g {
                    let b = g.px_bounds();
                    g.draw(|gx, gy, c| dot(b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, c));
                }
            };
            match self.own.as_ref().filter(|f| f.glyph_id(ch).0 != 0) {
                Some(f) => {
                    let s = PxScale::from(size * f.height_unscaled() / f.units_per_em().unwrap_or(1000.0));
                    put(f.outline_glyph(f.glyph_id(ch).with_scale_and_position(s, ab_glyph::point(x, y))));
                    x += f.as_scaled(s).h_advance(f.glyph_id(ch));
                }
                None => {
                    let id = base.glyph_id(ch);
                    put(self.base.outline_glyph(id.with_scale_and_position(base.scale(), ab_glyph::point(x, y))));
                    x += base.h_advance(id);
                }
            }
        }
    }

    fn width(&self, text: &str, size: f32) -> f32 {
        text.chars()
            .map(|ch| match self.own.as_ref().filter(|f| f.glyph_id(ch).0 != 0) {
                Some(f) => f.h_advance_unscaled(f.glyph_id(ch)) * size / f.units_per_em().unwrap_or(1000.0),
                None => self.base.h_advance_unscaled(self.base.glyph_id(ch)) * size / self.base.units_per_em().unwrap_or(1000.0),
            })
            .sum()
    }

    /// 110x16 Graustufen, zu lange Texte werden gekuerzt
    pub fn label(&self, look: &Look) -> GrayImage {
        let mut shown = look.label.clone();
        while !shown.is_empty() && self.width(&shown, self.size) > 108.0 {
            let mut chars: Vec<char> = shown.trim_end_matches('…').chars().collect();
            chars.pop();
            shown = chars.into_iter().collect::<String>().trim_end().to_string();
            if !shown.is_empty() {
                shown.push('…');
            }
        }
        let mut img = GrayImage::new(110, 16);
        self.text(&shown, self.size, 55.0, 8.0, |x, y, a| {
            if (0..110).contains(&x) && (0..16).contains(&y) {
                let p = img.get_pixel_mut(x as u32, y as u32);
                *p = Luma([p.0[0].max((a * 255.0).round() as u8)]);
            }
        });
        img
    }

    /// Quadratisches Symbol. icon: 1 bis 3 Zeichen, Datei, Programmname oder app:NAME
    pub fn icon(&self, look: &Look, size: u32) -> RgbaImage {
        if look.icon.is_empty() {
            return RgbaImage::new(size, size);
        }
        let count = look.icon.chars().count();
        let name = look.icon.strip_prefix("app:").unwrap_or(&look.icon);
        if count > 3 {
            if let Some(mut img) = find_icon(name).and_then(|p| load_icon(&p, size)) {
                if look.dim {
                    for p in img.pixels_mut() {
                        let [r, g, b, a] = p.0;
                        let gray = ((r as u32 * 3 + g as u32 * 6 + b as u32) / 10) as u8;
                        p.0 = [gray, gray, gray, (a as u32 * 55 / 100) as u8];
                    }
                }
                return img;
            }
        }
        let first = Path::new(name).file_stem().and_then(|s| s.to_str()).and_then(|s| s.chars().next());
        let chars = if count <= 3 { look.icon.clone() } else { first.map_or("?".into(), |c| c.to_uppercase().to_string()) };
        self.tile(&chars, look.color, size)
    }

    fn tile(&self, chars: &str, color: Color, size: u32) -> RgbaImage {
        const BIG: u32 = 128;
        const R: f32 = 28.0;
        let [r, g, b] = color.0;
        let mut big = RgbaImage::from_fn(BIG, BIG, |x, y| {
            let far = |v: u32| (R - v as f32 - 0.5).max(v as f32 + 0.5 - (BIG as f32 - R)).max(0.0);
            let a = (R - far(x).hypot(far(y)) + 0.5).clamp(0.0, 1.0);
            Rgba([r, g, b, (a * 255.0) as u8])
        });
        let ink = if r as u32 * 3 + g as u32 * 6 + b as u32 > 1100 { 0 } else { 255 };
        let px = [84.0, 60.0, 42.0][chars.chars().count().clamp(1, 3) - 1];
        self.text(chars, px, 64.0, 64.0, |x, y, a| {
            if (0..BIG as i32).contains(&x) && (0..BIG as i32).contains(&y) {
                let p = big.get_pixel_mut(x as u32, y as u32);
                for c in 0..3 {
                    p.0[c] = blend(p.0[c], ink, a);
                }
            }
        });
        imageops::resize(&big, size, size, imageops::FilterType::Lanczos3)
    }
}

/// Farbe, Verlauf "#oben #unten" oder Bilddatei
pub fn background(value: &str) -> RgbImage {
    let (w, h) = (WIDTH as u32, HEIGHT as u32);
    let parts: Vec<&str> = value.split_whitespace().collect();
    if let ([a] | [a, _], Some(Ok(bottom))) = (parts.as_slice(), parts.last().map(|p| p.parse::<Color>())) {
        if let Ok(top) = a.parse::<Color>() {
            return RgbImage::from_fn(w, h, |_, y| Px(std::array::from_fn(|c| blend(top.0[c], bottom.0[c], y as f32 / (h - 1) as f32))));
        }
    }
    match open_image(&expand(value)) {
        Some(img) => img.resize_to_fill(w, h, imageops::FilterType::Lanczos3).to_rgb8(),
        None => {
            eprintln!("Hintergrund nicht lesbar: {value}");
            RgbImage::from_pixel(w, h, Px([8, 16, 28]))
        }
    }
}

fn open_image(path: &Path) -> Option<image::DynamicImage> {
    use image::ImageDecoder;
    let mut dec = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let turn = dec.orientation().ok();
    let mut img = image::DynamicImage::from_decoder(dec).ok()?;
    if let Some(t) = turn {
        img.apply_orientation(t);
    }
    Some(img)
}

/// Bilddatei oder Name aus dem Symbolthema
pub fn find_icon(name: &str) -> Option<PathBuf> {
    let path = expand(name);
    if path.is_absolute() {
        return path.is_file().then_some(path);
    }
    if name.is_empty() || name.contains('/') || name.contains("..") {
        return None;
    }
    let mut tries: Vec<String> = Vec::new();
    for theme in std::iter::once(desktop_theme()).chain(["hicolor", "breeze", "breeze-dark", "Papirus", "Adwaita"]) {
        for size in ["64", "48", "128", "256", "512", "96", "32"] {
            for kind in ["apps", "places", "devices", "categories"] {
                tries.push(format!("{theme}/{size}x{size}/{kind}/{name}.png"));
                tries.push(format!("{theme}/{size}x{size}/{kind}/{name}.svg"));
                tries.push(format!("{theme}/{kind}/{size}/{name}.svg"));
            }
        }
        tries.extend([format!("{theme}/scalable/apps/{name}.svg"), format!("{theme}/apps/scalable/{name}.svg"), format!("{theme}/preferences/32/{name}.svg")]);
    }
    tries.extend([format!("{name}.png"), format!("{name}.svg")]);
    let roots = [
        home().join(".local/share/icons"),
        "/usr/share/icons".into(),
        "/var/lib/flatpak/exports/share/icons".into(),
        home().join(".local/share/flatpak/exports/share/icons"),
    ];
    let pixmaps = ["png", "svg"].map(|e| PathBuf::from(format!("/usr/share/pixmaps/{name}.{e}")));
    roots.iter().flat_map(|r| tries.iter().map(move |t| r.join(t))).chain(pixmaps).find(|p| p.is_file())
}

/// In KDE eingestelltes Symbolthema
fn desktop_theme() -> &'static str {
    static THEME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    THEME.get_or_init(|| {
        let text = std::fs::read_to_string(crate::config::base_dir().join("kdeglobals")).unwrap_or_default();
        let part = text.lines().skip_while(|l| l.trim() != "[Icons]").skip(1).take_while(|l| !l.starts_with('['));
        part.filter_map(|l| l.strip_prefix("Theme=")).map(|t| t.trim().to_string()).find(|t| !t.is_empty() && !t.contains('/')).unwrap_or_else(|| "hicolor".into())
    })
}

fn load_icon(path: &Path, size: u32) -> Option<RgbaImage> {
    let img = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) { load_svg(path)? } else { open_image(path)? };
    let small = img.resize(size, size, imageops::FilterType::Lanczos3).to_rgba8();
    let mut out = RgbaImage::new(size, size);
    imageops::replace(&mut out, &small, ((size - small.width()) / 2) as i64, ((size - small.height()) / 2) as i64);
    Some(out)
}

fn load_svg(path: &Path) -> Option<image::DynamicImage> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(&std::fs::read(path).ok()?, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let zoom = 128.0 / tree.size().width().max(tree.size().height());
    let mut map = tiny_skia::Pixmap::new(128, 128)?;
    let (dx, dy) = ((128.0 - tree.size().width() * zoom) / 2.0, (128.0 - tree.size().height() * zoom) / 2.0);
    resvg::render(&tree, tiny_skia::Transform::from_scale(zoom, zoom).post_translate(dx, dy), &mut map.as_mut());
    let raw = map.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    RgbaImage::from_raw(128, 128, raw).map(Into::into)
}

// ---------------------------------------------------------------- Geraeteformate
type C4 = [u8; 4];

/// Farbauswahl nach dem Median-Cut-Verfahren
fn palette(pixels: impl Iterator<Item = C4>, count: usize) -> Vec<C4> {
    let mut hist: HashMap<C4, u32> = HashMap::new();
    for p in pixels {
        *hist.entry(p).or_default() += 1;
    }
    let mut all: Vec<(C4, u32)> = hist.into_iter().collect();
    all.sort_unstable();
    if all.len() <= count {
        return all.into_iter().map(|p| p.0).collect();
    }
    let spread = |b: &[(C4, u32)]| (0..4).map(|c| (b.iter().map(|p| p.0[c]).max().unwrap() - b.iter().map(|p| p.0[c]).min().unwrap(), c)).max().unwrap();
    let mut boxes = vec![all];
    while boxes.len() < count {
        let weight = |b: &Vec<(C4, u32)>| spread(b).0 as u64 * (b.iter().map(|p| p.1 as u64).sum::<u64>() as f64).sqrt() as u64;
        let (i, _) = boxes.iter().enumerate().filter(|(_, b)| b.len() > 1).max_by_key(|(_, b)| weight(b)).unwrap();
        let mut b = boxes.swap_remove(i);
        let c = spread(&b).1;
        b.sort_unstable_by_key(|p| p.0[c]);
        let half = b.iter().map(|p| p.1 as u64).sum::<u64>() / 2;
        let mut sum = 0;
        let cut = b.iter().position(|p| { sum += p.1 as u64; sum > half }).unwrap_or(0).clamp(1, b.len() - 1);
        boxes.push(b.split_off(cut));
        boxes.push(b);
    }
    boxes.iter().map(|b| {
        let n = b.iter().map(|p| p.1 as u64).sum::<u64>();
        std::array::from_fn(|c| (b.iter().map(|p| p.0[c] as u64 * p.1 as u64).sum::<u64>() / n) as u8)
    }).collect()
}

fn nearest(pal: &[[i32; 3]], want: [i32; 3]) -> usize {
    let dist = |p: &[i32; 3]| { let d = [p[0] - want[0], p[1] - want[1], p[2] - want[2]]; 2 * d[0] * d[0] + 4 * d[1] * d[1] + 3 * d[2] * d[2] };
    (0..pal.len()).min_by_key(|i| dist(&pal[*i])).unwrap_or(0)
}

/// Gegen genau die Farben rastern, die das Display zeigen kann. Sonst bekommen
/// dunkle Verlaeufe gruene und lila Streifen.
pub fn encode_screen(img: &RgbImage) -> Vec<u8> {
    let near = |v: u8, bits: u32| -> [u8; 2] {
        let top = (1u32 << bits) - 1;
        let low = v as u32 * top / 255;
        [low, (low + 1).min(top)].map(|v| (v << (8 - bits) | v >> (2 * bits - 8)) as u8)
    };
    let pixels = || img.pixels().map(|p| [p.0[0], p.0[1], p.0[2], 255]);
    let mut colors: Vec<Rgb> = Vec::with_capacity(512);
    for [r, g, b, _] in palette(pixels(), 32) {
        for i in 0..8 {
            colors.push([near(r, 5)[i & 1], near(g, 6)[i >> 1 & 1], near(b, 5)[i >> 2]]);
        }
    }
    colors.extend(palette(pixels(), 256).iter().map(|[r, g, b, _]| [near(*r, 5)[0], near(*g, 6)[0], near(*b, 5)[0]]));
    let mut seen = std::collections::HashSet::new();
    colors.retain(|c| seen.insert(*c));
    colors.truncate(256);

    let pal: Vec<[i32; 3]> = colors.iter().map(|c| c.map(i32::from)).collect();
    colors.resize(256, colors[0]);
    let mut out: Vec<u8> = colors.iter().flat_map(|[r, g, b]| [*b, *g, *r, 0xFF]).collect();
    // Floyd-Steinberg, Fehler in Sechzehnteln
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut err = vec![[0i32; 3]; w + 2];
    for y in 0..h {
        let mut next = vec![[0i32; 3]; w + 2];
        for x in 0..w {
            let p = img.get_pixel(x as u32, y as u32).0;
            let want: [i32; 3] = std::array::from_fn(|c| (p[c] as i32 + err[x + 1][c] / 16).clamp(0, 255));
            let i = nearest(&pal, want);
            out.push(i as u8);
            for c in 0..3 {
                let e = want[c] - pal[i][c];
                err[x + 2][c] += e * 7;
                next[x][c] += e * 3;
                next[x + 1][c] += e * 5;
                next[x + 2][c] += e;
            }
        }
        err = next;
    }
    out
}

pub fn encode_icon(img: &RgbaImage) -> Vec<u8> {
    let clean = |p: &Rgba<u8>| if p.0[3] < 8 { [0; 4] } else { p.0 };
    let mut pal = palette(img.pixels().map(clean), 256);
    let used = pal.len();
    pal.resize(256, [0; 4]);
    let mut out: Vec<u8> = pal.iter().flat_map(|[r, g, b, a]| [b & 0xF8, g & 0xFC, r & 0xF8, a & 0xF8]).collect();
    out.extend(img.pixels().map(|p| {
        let p = clean(p);
        let dist = |q: &C4| (0..4).map(|c| (q[c] as i32 - p[c] as i32).pow(2)).sum::<i32>();
        (0..used).min_by_key(|i| dist(&pal[*i])).unwrap_or(0) as u8
    }));
    out
}

pub fn encode_label(mask: &GrayImage, [r, g, b]: Rgb) -> Vec<u8> {
    let mut out: Vec<u8> = (0..16u32).flat_map(|i| [b & 0xF8, g & 0xFC, r & 0xF8, (i * 17).min(0xF8) as u8]).collect();
    out.extend(mask.as_raw().chunks_exact(2).map(|p| p[0] & 0xF0 | p[1] >> 4));
    out
}
