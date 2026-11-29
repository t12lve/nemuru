//! Logo en tête de fenêtre, peint en lumière de fin de journée.
//! Pendant le compte, il sert de barre de progression : la lumière dorée gagne
//! les lettres de gauche à droite, le reste attend dans l'ombre.

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use std::sync::Arc;

const LOGO_PNG: &[u8] = include_bytes!("../logonemuru.png");

const AMBER: [f32; 3] = [246.0, 160.0, 70.0];
const GOLD: [f32; 3] = [255.0, 204.0, 112.0];
const ROSE: [f32; 3] = [238.0, 138.0, 122.0];
const PEACH: [f32; 3] = [255.0, 182.0, 138.0];
const PALE: [f32; 3] = [255.0, 236.0, 192.0];
const NIGHT: [f32; 3] = [70.0, 62.0, 58.0];

/// Masque du logo pré-redimensionné : la lumière est appliquée à chaque image.
pub struct Logo {
    width: u32,
    height: u32,
    /// `(luminance_normalisée, alpha)` pour chaque pixel.
    mask: Vec<(f32, u8)>,
    /// Hauteur des lettres, de 0 (haut de l'image) à 1 (bas), sans les étoiles.
    band: (f32, f32),
    /// Largeur des lettres, de 0 (gauche) à 1 (droite), sans l'ombre portée.
    span: (f32, f32),
}

impl Logo {
    pub fn load() -> Option<Self> {
        let rgba = image::load_from_memory(LOGO_PNG)
            .map_err(|err| log::warn!("logo illisible : {err}"))
            .ok()?
            .into_rgba8();
        let (width, height) = rgba.dimensions();
        let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
        for (x, y, pixel) in rgba.enumerate_pixels() {
            if pixel[3] > 0 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
        if right <= left || bottom <= top {
            return None;
        }
        let cropped =
            image::imageops::crop_imm(&rgba, left, top, right - left, bottom - top).to_image();
        let (cw, ch) = cropped.dimensions();
        // Réduction à 360 px de large max : net sur écran HiDPI et ultra rapide à teinter.
        let target_w = cw.min(360);
        let target_h = ((ch as f32) * (target_w as f32 / cw.max(1) as f32))
            .round()
            .max(1.0) as u32;
        let scaled = if target_w < cw {
            image::imageops::resize(
                &cropped,
                target_w,
                target_h,
                image::imageops::FilterType::Triangle,
            )
        } else {
            cropped
        };
        let (w, h) = scaled.dimensions();

        let luma = |p: &image::Rgba<u8>| {
            (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0
        };
        let brightest = scaled
            .pixels()
            .filter(|p| p[3] > 200)
            .map(luma)
            .fold(0.0_f32, f32::max)
            .max(0.01);

        let mut mask = Vec::with_capacity((w * h) as usize);
        let mut glyph = vec![false; (w * h) as usize];
        let mut glyph_rows = Vec::new();
        for y in 0..h {
            let mut lit = 0;
            for x in 0..w {
                let pixel = scaled.get_pixel(x, y);
                let level = (luma(pixel) / brightest).clamp(0.0, 1.0);
                if pixel[3] > 200 && level > 0.5 {
                    lit += 1;
                    glyph[(y * w + x) as usize] = true;
                }
                mask.push((level, pixel[3]));
            }
            if lit as f32 > w as f32 * 0.06 {
                glyph_rows.push(y);
            }
        }
        let (first_row, last_row) = match (glyph_rows.first(), glyph_rows.last()) {
            (Some(&first), Some(&last)) => (first, last),
            _ => (0, h - 1),
        };
        let glyph_cols: Vec<u32> = (0..w)
            .filter(|&x| (first_row..=last_row).any(|y| glyph[(y * w + x) as usize]))
            .collect();
        let span = match (glyph_cols.first(), glyph_cols.last()) {
            (Some(&first), Some(&last)) => {
                (first as f32 / w as f32, (last + 1) as f32 / w as f32)
            }
            _ => (0.0, 1.0),
        };
        let band = (first_row as f32 / h as f32, (last_row + 1) as f32 / h as f32);

        Some(Self {
            width: w,
            height: h,
            mask,
            band,
            span,
        })
    }

    pub fn aspect(&self) -> f32 {
        self.height as f32 / self.width.max(1) as f32
    }

    /// Produit une texture BGRA prête pour le GPU (`gpui::RenderImage`).
    pub fn render_image(&self, time: f32, progress: f32, hover: f32) -> Arc<RenderImage> {
        let w = self.width;
        let h = self.height;
        let line = fill_line(progress, self.span);
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        let inv_w = 1.0 / (w.saturating_sub(1).max(1) as f32);
        let inv_h = 1.0 / (h.saturating_sub(1).max(1) as f32);

        for y in 0..h {
            let v = y as f32 * inv_h;
            let row_off = (y * w) as usize;
            for x in 0..w {
                let (level, alpha) = self.mask[row_off + x as usize];
                if alpha == 0 {
                    continue;
                }
                let u = x as f32 * inv_w;
                let c = color_at(u, v, time, line, progress, self.band, hover);
                let idx = (row_off + x as usize) * 4;
                // Format BGRA attendu par GPUI (RenderImage).
                bytes[idx] = (c[2] as f32 * level).round().clamp(0.0, 255.0) as u8;
                bytes[idx + 1] = (c[1] as f32 * level).round().clamp(0.0, 255.0) as u8;
                bytes[idx + 2] = (c[0] as f32 * level).round().clamp(0.0, 255.0) as u8;
                bytes[idx + 3] = alpha;
            }
        }

        let img = RgbaImage::from_raw(w, h, bytes).expect("buffer dimensions match");
        Arc::new(RenderImage::new(vec![Frame::new(img)]))
    }
}

const FEATHER: f32 = 0.012;

/// Abscisse de la limite : éclairé à gauche, dans l'ombre à droite.
fn fill_line(progress: f32, span: (f32, f32)) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    let (start, end) = (span.0 - FEATHER, span.1 + FEATHER);
    start + progress * (end - start)
}

fn color_at(
    u: f32,
    v: f32,
    time: f32,
    line: f32,
    progress: f32,
    band: (f32, f32),
    hover: f32,
) -> [u8; 3] {
    // Au-dessus des lettres : les étoiles, qui scintillent doucement.
    if v < band.0 - 0.05 {
        let twinkle = 0.78 + 0.22 * (time * 1.9 + u * 23.0).sin();
        return rgb_u8(scale(mix(PALE, GOLD, 0.25), twinkle + hover * 0.1));
    }
    let lit = 1.0 - smoothstep(line - FEATHER, line + FEATHER, u);
    let day = mix(golden_hour(u, v, time, band), PALE, hover * 0.18);
    let mut color = mix(NIGHT, day, lit);
    // Pendant le compte, un liseré clair marque le front de la lumière.
    if progress > 0.0 && progress < 1.0 {
        let rim = (-((u - line) / 0.014).powi(2)).exp();
        color = mix(color, PALE, rim * 0.6);
    }
    rgb_u8(color)
}

/// Dégradé chaud qui glisse lentement de gauche à droite, avec un reflet qui passe.
fn golden_hour(u: f32, v: f32, time: f32, band: (f32, f32)) -> [f32; 3] {
    const STOPS: [[f32; 3]; 4] = [AMBER, GOLD, PEACH, ROSE];
    let drift = (u * 0.9 - time * 0.05).rem_euclid(1.0) * STOPS.len() as f32;
    let index = drift.floor() as usize % STOPS.len();
    let next = (index + 1) % STOPS.len();
    let t = drift.fract();
    let mut color = mix(STOPS[index], STOPS[next], t * t * (3.0 - 2.0 * t));

    // Le haut des lettres prend la lumière du ciel.
    let height = ((v - band.0) / (band.1 - band.0).max(0.01)).clamp(0.0, 1.0);
    color = mix(color, PALE, (1.0 - height) * 0.35);

    // Un reflet traverse le mot toutes les dix secondes environ.
    let sweep = (time * 0.1).rem_euclid(1.0) * 1.8 - 0.4;
    let distance = u + (v - 0.5) * 0.3 - sweep;
    let sheen = (-(distance / 0.07).powi(2)).exp();
    mix(color, [255.0, 246.0, 222.0], sheen * 0.5)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn scale(c: [f32; 3], k: f32) -> [f32; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
}

fn rgb_u8(c: [f32; 3]) -> [u8; 3] {
    let channel = |x: f32| x.round().clamp(0.0, 255.0) as u8;
    [channel(c[0]), channel(c[1]), channel(c[2])]
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::{color_at, fill_line};

    const BAND: (f32, f32) = (0.35, 0.92);
    const SPAN: (f32, f32) = (0.02, 0.96);

    fn letter_at(u: f32, progress: f32) -> [u8; 3] {
        color_at(u, 0.64, 3.0, fill_line(progress, SPAN), progress, BAND, 0.0)
    }

    #[test]
    fn empty_at_start_and_full_at_the_end() {
        assert!(
            fill_line(0.0, SPAN) < SPAN.0,
            "début : la limite est avant le N"
        );
        assert!(
            fill_line(1.0, SPAN) > SPAN.1,
            "fin : la limite est après le dernier u"
        );
        for u in [SPAN.0, 0.5, SPAN.1 - 0.01] {
            assert!(letter_at(u, 0.0)[0] < 90, "u={u}");
            assert!(letter_at(u, 1.0)[0] > 200, "u={u}");
        }
    }

    #[test]
    fn light_fills_from_left_to_right() {
        let line = fill_line(0.5, SPAN);
        let left = letter_at(line - 0.1, 0.5);
        let right = letter_at(line + 0.1, 0.5);
        assert!(left[0] > 200 && right[0] < 90, "{left:?} / {right:?}");
    }

    #[test]
    fn lit_letters_stay_warm_at_every_moment() {
        for step in 0..60 {
            let time = step as f32 * 0.7;
            for u in [0.0, 0.2, 0.45, 0.7, 1.0] {
                let c = color_at(u, 0.7, time, fill_line(1.0, SPAN), 1.0, BAND, 0.0);
                assert!(c[0] >= c[1] && c[1] >= c[2], "t={time} u={u} {c:?}");
            }
        }
    }
}
