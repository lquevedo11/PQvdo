use super::{COLOURS, State, avatar, layout};
use crate::preload_ui::window::{Rgb, THEME, ground};
use std::time::Instant;

pub(super) fn scale(w: i32, h: i32) -> f32 {
    (h as f32 / 1080.).min(w as f32 / 1500.).max(0.25)
}

fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn mix(base: u32, tint: [f32; 3], alpha: f32) -> u32 {
    let channel = |shift: u32, c: f32| {
        let a = ((base >> shift) & 255) as f32;
        ((a + (c - a) * alpha).clamp(0., 255.) as u32) << shift
    };
    channel(16, tint[0]) | channel(8, tint[1]) | channel(0, tint[2])
}
fn tint(c: Rgb) -> [f32; 3] {
    [c.0, c.1, c.2].map(f32::from)
}

pub(super) fn metro_row(w: i32, h: i32, n: usize) -> (i32, i32, i32) {
    let k = scale(w, h);
    let left = w / 22;
    let slots = n as f32
        + if n < fruki_hle::profiles::MOST {
            0.68
        } else {
            0.
        };
    let gap = (365. * k).min((w - 2 * left) as f32 / slots) as i32;
    (left, gap, left + n as i32 * gap + gap / 3)
}

#[test]
fn metro_tiles_fit() {
    for (w, h) in [(1280, 720), (3440, 1440), (1024, 768)] {
        for n in 1..=8 {
            let (left, gap, add) = metro_row(w, h, n);
            assert!(left + gap * n as i32 <= w - left);
            if n < 8 {
                assert!(add + gap * 3 / 10 <= w - left);
            }
        }
    }
}

struct Portrait {
    id: String,
    image: Option<Vec<u8>>,
    focus: f32,
}
pub(super) struct Scene {
    pub launch: Option<f32>,
    start: Instant,
    last: f32,
    size: (usize, usize),
    sky: Vec<u32>,
    faces: Vec<Portrait>,
    pub places: Vec<(i32, i32, i32)>,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            launch: None,
            start: Instant::now(),
            last: 0.,
            size: (0, 0),
            sky: vec![],
            faces: vec![],
            places: vec![],
        }
    }
}
impl Scene {
    pub fn time(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }
    pub fn clear_images(&mut self) {
        self.faces.clear();
    }
    pub fn photo(&self, i: usize) -> bool {
        self.faces[i].image.is_some()
    }
    pub fn focus(&self, i: usize) -> f32 {
        self.faces[i].focus
    }
    pub fn draw(&mut self, pixels: &mut [u32], w: usize, h: usize, s: &State, time: f32) -> f32 {
        let xbox = !s.playstation;
        if self.size != (w, h) {
            self.sky = vec![0; w * h];
            ground(&mut self.sky, w, h, THEME.ink, THEME.night);
            self.size = (w, h);
        }
        let k = scale(w as i32, h as i32);
        if !self
            .faces
            .iter()
            .map(|p| &p.id)
            .eq(s.profiles.iter().map(|p| &p.id))
        {
            self.faces = s
                .profiles
                .iter()
                .enumerate()
                .map(|(i, p)| Portrait {
                    id: p.id.clone(),
                    image: avatar::portrait(&s.data, &p.id),
                    focus: if i == s.selected { 1. } else { 0. },
                })
                .collect();
        }
        let follow = 1. - (-16. * (time - self.last).max(0.)).exp();
        self.last = time;
        let intro = smooth(time / 0.54);
        self.places = layout(w as i32, h as i32, k, self.faces.len(), s.selected);
        if xbox {
            let n = self.faces.len() as i32;
            let (left, spacing, _) = metro_row(w as i32, h as i32, n as usize);
            for (i, place) in self.places.iter_mut().enumerate() {
                let selected = i == s.selected;
                *place = (
                    left + spacing / 2 + i as i32 * spacing,
                    h as i32 * 49 / 100,
                    (spacing as f32 * 0.375 * if selected { 1.4 } else { 1. }) as i32,
                );
            }
        }
        let progress = self
            .launch
            .map_or(0., |start| smooth((time - start) / 0.48));
        let mut shapes = Vec::with_capacity(self.faces.len());
        for (i, face) in self.faces.iter_mut().enumerate() {
            let target = if i == s.selected && !s.add { 1. } else { 0. };
            face.focus += (target - face.focus) * follow;
            let (x, y, outer) = self.places[i];
            let reveal = smooth((time - 0.04 * i as f32) / 0.42);
            let radius = (outer as f32 / (if i == s.selected { 1.4 } else { 1. })
                * (1. + (if xbox { 0.09 } else { 0.4 }) * face.focus)
                * (0.85 + 0.15 * reveal))
                .round()
                .max(1.) as i32;
            let center = y + ((1. - reveal) * 32. * k) as i32;
            let (x, center, radius) = if i == s.selected {
                let lerp = |from: i32, to: f32| {
                    (from as f32 + (to - from as f32) * progress).round() as i32
                };
                (
                    lerp(x, w as f32 * 0.5),
                    lerp(center, h as f32 * 0.43),
                    lerp(radius, 105. * k),
                )
            } else {
                (
                    x,
                    center + (progress * 60. * k) as i32,
                    (radius as f32 * (1. - progress * 2.).max(0.)) as i32,
                )
            };
            self.places[i] = (x, center, radius);
            if radius == 0 {
                continue;
            }
            let rgb = COLOURS[s.profiles[i].colour as usize % COLOURS.len()];
            shapes.push((i, x, center, radius, rgb, face.focus));
        }
        let discs: Vec<Disc<'_>> = shapes
            .into_iter()
            .map(|(i, x, center, radius, rgb, a)| Disc {
                x,
                center,
                radius,
                rgb,
                a,
                image: self.faces[i].image.as_deref(),
            })
            .collect();
        // The picture is painted in bands of rows on several threads: on one, a 4K frame took
        // 35 ms (1440p 16 ms) on an idle PC, and the screen and its sound stuttered while the
        // game loaded beside it.
        let sky = &self.sky;
        let bands = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .clamp(1, 8);
        let rows_each = h.div_ceil(bands).max(1);
        std::thread::scope(|scope| {
            for (band, rows) in pixels.chunks_mut(rows_each * w).enumerate() {
                let discs = &discs;
                scope.spawn(move || {
                    let y0 = band * rows_each;
                    paint_band(rows, y0, w, h, sky, discs, k, time, progress, xbox);
                });
            }
        });
        intro
    }
}

/// A profile's disc as this frame draws it (`Scene::draw`).
struct Disc<'a> {
    x: i32,
    center: i32,
    radius: i32,
    rgb: (u8, u8, u8),
    a: f32,
    image: Option<&'a [u8]>,
}

/// Paints rows `y0..y0 + rows.len() / w` of the frame: the ground, the card behind the chosen one (`cards`) and the discs.
#[allow(clippy::too_many_arguments)]
fn paint_band(
    rows: &mut [u32],
    y0: usize,
    w: usize,
    h: usize,
    sky: &[u32],
    discs: &[Disc<'_>],
    k: f32,
    time: f32,
    progress: f32,
    cards: bool,
) {
    let y1 = y0 + rows.len() / w;
    rows.copy_from_slice(&sky[y0 * w..y1 * w]);
    if cards {
        let (_, gap, _) = metro_row(w as i32, h as i32, discs.len().max(1));
        for disc in discs {
            let opacity = disc.a * (1. - progress * 2.).max(0.);
            if opacity < 0.005 {
                continue;
            }
            let half = gap as f32 * (0.44 + 0.035 * opacity);
            let height = gap as f32 * 0.68;
            let mid = disc.center + gap / 6;
            let (radius, out) = (16. * k, 4. * k);
            let [wide, high] = [half, height].map(|v| (v + out) as i32 + 1);
            let inside = |d: f32| (0.5 - d).clamp(0., 1.);
            for yy in (mid - high).max(y0 as i32)..(mid + high).min(y1 as i32) {
                let qy = ((yy - mid) as f32 + 0.5).abs() - (height - radius);
                for xx in (disc.x - wide).max(0)..(disc.x + wide).min(w as i32) {
                    // How far outside the card the pixel is; round it a ring, with some of the ground between them.
                    let qx = ((xx - disc.x) as f32 + 0.5).abs() - (half - radius);
                    let d = qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - radius;
                    let ring = inside(d - out) - inside(d - out / 2.);
                    let (colour, cover) = if d > out / 4. { (THEME.accent, ring) } else { (THEME.ring, inside(d)) };
                    let p = &mut rows[(yy as usize - y0) * w + xx as usize];
                    *p = mix(*p, tint(colour), opacity * cover);
                }
            }
        }
    }
    for disc in discs {
        let Disc {
            x,
            center,
            radius,
            rgb,
            a,
            image,
        } = *disc;
        let rr = radius as f32;
        let reach = radius + (k * 24.) as i32 + 1;
        {
            for yy in (center - reach).max(y0 as i32)..(center + reach).min(h as i32).min(y1 as i32)
            {
                let dy = (yy - center) as f32;
                for xx in (x - reach).max(0)..(x + reach).min(w as i32) {
                    let dx = (xx - x) as f32;
                    let d = (dx * dx + dy * dy).sqrt();
                    let p = &mut rows[(yy as usize - y0) * w + xx as usize];
                    if d < rr + 0.5 {
                        let light = (0.83 - 0.28 * dy / rr) * (0.76 + a * 0.24);
                        let mut c = [
                            rgb.0 as f32 * light,
                            rgb.1 as f32 * light,
                            rgb.2 as f32 * light,
                        ];
                        if let Some(img) = image {
                            let coord = |z: f32| {
                                (((z / rr + 1.) * 0.5 * avatar::SIDE as f32) as usize)
                                    .min(avatar::SIDE - 1)
                            };
                            let idx = (coord(dy) * avatar::SIDE + coord(dx)) * 4;
                            for j in 0..3 {
                                c[j] += (img[idx + 2 - j] as f32 * (0.8 + 0.2 * a) - c[j])
                                    * img[idx + 3] as f32
                                    / 255.;
                            }
                        }
                        *p = mix(*p, c, (rr + 0.5 - d).min(1.));
                    } else if a > 0.002 && (!cards || progress > 0.) {
                        let t = (d - rr) / k;
                        if progress > 0. && (t - 19.).abs() < 3. {
                            let arc = (dy.atan2(dx) - time * 3.8).rem_euclid(std::f32::consts::TAU);
                            *p = mix(
                                *p,
                                tint(THEME.accent),
                                progress
                                    * (2.6 - (t - 19.).abs()).clamp(0., 1.)
                                    * (arc / 6.2831855).powi(4),
                            );
                        }
                        *p = mix(*p, tint(THEME.accent), a * (2. - (t - 7.).abs()).clamp(0., 1.));
                    }
                }
            }
        }
    }
}
