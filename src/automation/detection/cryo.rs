use std::f32::consts::TAU;

use super::capture::CapturedImage;

pub(crate) struct CryoRegions {
    bottom: [i32; 4],
    hud_left: i32,
    hud_width: i32,
    height: i32,
}

impl CryoRegions {
    pub(crate) fn for_client((x, y, width, height): (i32, i32, i32, i32)) -> Option<Self> {
        if width < 400 || height < 300 {
            return None;
        }
        // Extend the side view on wide displays while keeping the HUD centered.
        let hud_width = width.min(height * 16 / 9);
        let hud_left = x + (width - hud_width) / 2;
        let bottom = [
            hud_left + hud_width / 4,
            y + height * 82 / 100,
            hud_width / 2,
            height * 17 / 100,
        ];
        Some(Self {
            bottom,
            hud_left,
            hud_width,
            height,
        })
    }

    pub(crate) fn calibration_region(&self) -> [i32; 4] {
        self.bottom
    }

    pub(crate) fn fallback_region(&self) -> [i32; 4] {
        let size = self.icon_region_size();
        [
            self.hud_left + self.hud_width * 434 / 1000 - size / 2,
            self.bottom[1] + self.height * 77 / 1000 - size / 2,
            size,
            size,
        ]
    }

    fn icon_region_size(&self) -> i32 {
        (self.height * 46 / 1000).max(12)
    }

    pub(crate) fn calibrated_region(&self, image: &CapturedImage) -> Option<[i32; 4]> {
        let (w, h) = dimensions(image)?;
        let min_length = (self.hud_width * 5 / 100) as usize;
        let min_x = (self.hud_width * 12 / 100) as usize;
        let max_x = (self.hud_width * 26 / 100) as usize;
        // Prefer the bottommost continuous green strip so energy bars above it don't win.
        for y in (0..h).rev() {
            let line = &image.bgra[y * w * 4..(y + 1) * w * 4];
            let mut run = 0;
            for (x, pixel) in line.chunks_exact(4).enumerate() {
                let (b, g, r) = (
                    i32::from(pixel[0]),
                    i32::from(pixel[1]),
                    i32::from(pixel[2]),
                );
                if g < 80 || g - r < 25 || g - b < 16 {
                    run = 0;
                    continue;
                }
                run += 1;
                if run == min_length {
                    let start = x + 1 - run;
                    if (min_x..=max_x).contains(&start) {
                        let size = self.icon_region_size();
                        let icon_x = self.bottom[0] + start as i32 - self.hud_width * 22 / 1000;
                        let icon_y = self.bottom[1] + y as i32;
                        return Some([icon_x - size / 2, icon_y - size / 2, size, size]);
                    }
                }
            }
        }
        None
    }
}

fn dimensions(image: &CapturedImage) -> Option<(usize, usize)> {
    let w = image.width as usize;
    let h = image.height as usize;
    (w > 0 && h > 0 && w.checked_mul(h)?.checked_mul(4)? == image.bgra.len()).then_some((w, h))
}

// Light blue pixels in HSV (H ≈140–240°, S ≈6–39%, V ≥70%).
fn ice_color(pixel: &[u8]) -> bool {
    let (b, g, r) = (
        i32::from(pixel[0]),
        i32::from(pixel[1]),
        i32::from(pixel[2]),
    );
    let max = b.max(g).max(r);
    let chroma = max - b.min(g).min(r);
    max >= 180
        && (15 * max..=100 * max).contains(&(chroma * 255))
        && if g >= b {
            3 * (b - r) >= chroma
        } else {
            g >= r
        }
}

pub(crate) fn has_ice_icon(image: &CapturedImage, client_height: i32) -> bool {
    let Some((w, h)) = dimensions(image) else {
        return false;
    };
    let min_side = (client_height * 6 / 1000).max(6) as usize;
    let max_side = (client_height * 34 / 1000).max(12) as usize;
    let mut pending: Vec<bool> = image.bgra.chunks_exact(4).map(ice_color).collect();
    let mut component = Vec::new();
    for seed in 0..pending.len() {
        if !pending[seed] {
            continue;
        }
        pending[seed] = false;
        component.clear();
        component.push(seed);
        let (mut x0, mut x1, mut y0, mut y1) = (seed % w, seed % w, seed / w, seed / w);
        let mut read = 0;
        while read < component.len() {
            let index = component[read];
            read += 1;
            let (x, y) = (index % w, index / w);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let at = ny * w + nx;
                    if pending[at] {
                        pending[at] = false;
                        component.push(at);
                    }
                }
            }
        }
        let width = x1 - x0 + 1;
        let height = y1 - y0 + 1;
        let (short, long) = (width.min(height), width.max(height));
        let fill = component.len() as f32 / (width * height) as f32;
        if short >= min_side
            && long <= max_side
            && short * 3 >= long * 2
            && (0.12..=0.70).contains(&fill)
            && has_six_rays(
                &component,
                w,
                ((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0),
            )
        {
            return true;
        }
    }
    false
}

fn has_six_rays(component: &[usize], stride: usize, (cx, cy): (f32, f32)) -> bool {
    // Compare the outer radius in each direction, allowing the snowflake to rotate.
    let mut radii = [0.0_f32; 36];
    for &index in component {
        let dx = (index % stride) as f32 - cx;
        let dy = (index / stride) as f32 - cy;
        let sector = (dy.atan2(dx).rem_euclid(TAU) * (36.0 / TAU)).round() as usize % 36;
        radii[sector] = radii[sector].max(dx.hypot(dy));
    }
    let extent = |index: usize| {
        radii[(index + 35) % 36]
            .max(radii[index % 36])
            .max(radii[(index + 1) % 36])
    };
    (0..6).any(|phase| {
        let peaks: [f32; 6] = std::array::from_fn(|i| extent(phase + i * 6));
        let highest = peaks.iter().copied().fold(0.0, f32::max);
        if peaks.iter().any(|&peak| peak < 0.67 * highest) {
            return false;
        }
        let valleys: [f32; 6] = std::array::from_fn(|i| extent(phase + i * 6 + 3));
        let gaps = (0..6)
            .filter(|&i| valleys[i] <= 0.84 * peaks[i].min(peaks[(i + 1) % 6]))
            .count();
        let depth = peaks.iter().sum::<f32>() - valleys.iter().sum::<f32>();
        gaps >= 4 && depth >= peaks.iter().sum::<f32>() * 0.16
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: u32, h: u32, mut pixel: impl FnMut(u32, u32) -> [u8; 4]) -> CapturedImage {
        let mut bgra = Vec::new();
        for y in 0..h {
            for x in 0..w {
                bgra.extend(pixel(x, y));
            }
        }
        CapturedImage {
            width: w,
            height: h,
            bgra,
        }
    }

    #[test]
    fn rotated_six_ray_icons_survive_scale_and_color_filter() {
        for (size, client_height) in [(20, 720), (28, 1080), (56, 2160)] {
            for angle in [0.0, 0.19, 0.49, 0.83] {
                let icon = frame(size, size, |x, y| {
                    let origin = (size - 1) as f32 / 2.0;
                    let (dx, dy) = (x as f32 - origin, y as f32 - origin);
                    let radius = origin - 1.0;
                    let lit = (0..6).any(|i| {
                        let arm = angle + TAU * (i as f32 / 6.0);
                        let (sin, cos) = arm.sin_cos();
                        let along = dx * cos + dy * sin;
                        let across = (dx * sin - dy * cos).abs();
                        (0.0..=radius).contains(&along)
                            && (across <= radius * 0.105
                                || (across + along - radius * 0.71).abs() < radius * 0.12
                                    && (radius * 0.44..radius * 0.76).contains(&along))
                    });
                    if lit {
                        [242, 216, 174, 255]
                    } else {
                        [40, 28, 20, 255]
                    }
                });
                assert!(
                    has_ice_icon(&icon, client_height),
                    "size={size}, angle={angle}"
                );
            }
        }
    }

    #[test]
    fn blue_circles_crosses_and_green_hud_do_not_count_as_ice() {
        for shape in 0..4 {
            let image = frame(40, 40, |x, y| {
                let (dx, dy) = (x.abs_diff(20), y.abs_diff(20));
                let lit = match shape {
                    0 => (80..=110).contains(&(dx * dx + dy * dy)),
                    1 => (dx <= 1 && dy <= 10) || (dy <= 1 && dx <= 10),
                    2 => dx * dx + dy * dy < 42,
                    _ => dy <= 2,
                };
                if lit && shape == 3 {
                    [50, 190, 45, 255]
                } else if lit {
                    [244, 221, 181, 255]
                } else {
                    [24, 42, 48, 255]
                }
            });
            assert!(!has_ice_icon(&image, 1080), "shape={shape}");
        }
    }

    #[test]
    fn health_bar_calibration_and_fallback_follow_game_window() {
        let regions = CryoRegions::for_client((-1950, 70, 2560, 1080)).unwrap();
        let [x, y, w, h] = regions.calibration_region();
        let frame = frame(w as u32, h as u32, |px, py| {
            if (350..630).contains(&px) && ((128..135).contains(&py) || (60..75).contains(&py)) {
                [45, 160, 34, 255]
            } else {
                [30, 30, 30, 255]
            }
        });
        let [cx, cy, size, _] = regions.calibrated_region(&frame).unwrap();
        assert_eq!(cx + size / 2, x + 350 - 42);
        assert_eq!(cy + size / 2, y + 134);
        assert!(regions.fallback_region()[0] > -1950);
    }
}
