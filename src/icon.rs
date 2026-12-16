//! Generates the MailFinder application icon (macOS squircle + envelope & search lens)
//! both for the native window (`egui::IconData`) and `.iconset` PNGs for `MailFinder.app`.

/// Renders an anti-aliased RGBA8 icon of `size x size` pixels.
pub fn render_rgba(size: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (size * size * 4) as usize];
    let n = size as f32;
    for y in 0..size {
        for x in 0..size {
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            // 3x3 supersampling for crisp edges at any resolution.
            for sy in 0..3 {
                for sx in 0..3 {
                    let u = (x as f32 + (sx as f32 + 0.5) / 3.0) / n;
                    let v = (y as f32 + (sy as f32 + 0.5) / 3.0) / n;
                    let c = sample(u, v);
                    r += c[0] * c[3];
                    g += c[1] * c[3];
                    b += c[2] * c[3];
                    a += c[3];
                }
            }
            a /= 9.0;
            let idx = ((y * size + x) * 4) as usize;
            if a > 1e-4 {
                buf[idx] = ((r / 9.0 / a).clamp(0.0, 1.0) * 255.0).round() as u8;
                buf[idx + 1] = ((g / 9.0 / a).clamp(0.0, 1.0) * 255.0).round() as u8;
                buf[idx + 2] = ((b / 9.0 / a).clamp(0.0, 1.0) * 255.0).round() as u8;
                buf[idx + 3] = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
    buf
}

fn sample(u: f32, v: f32) -> [f32; 4] {
    // macOS icon margin (~9.5% inset) and superellipse squircle.
    let cx = (u - 0.5) / 0.405;
    let cy = (v - 0.5) / 0.405;
    let squircle = cx.abs().powf(4.4) + cy.abs().powf(4.4);
    if squircle > 1.0 {
        return [0.0, 0.0, 0.0, 0.0];
    }

    // Royal blue -> deep indigo vertical + radial gradient.
    let t = (v * 0.8 + u * 0.2).clamp(0.0, 1.0);
    let mut r = lerp(0.18, 0.07, t);
    let mut g = lerp(0.47, 0.21, t);
    let mut b = lerp(0.92, 0.58, t);

    // Subtle top sheen.
    let sheen = (1.0 - (v / 0.45).clamp(0.0, 1.0)).powi(2) * 0.10;
    r += sheen;
    g += sheen;
    b += sheen;

    // White envelope card centered slightly upper-left to make room for lens badge.
    let ex = (u - 0.485) / 0.255;
    let ey = (v - 0.475) / 0.182;
    let env_round = rounded_box(ex, ey, 1.0, 1.0, 0.18);
    if env_round <= 0.0 {
        // Soft drop shadow already behind; fill crisp white envelope.
        r = 0.98;
        g = 0.99;
        b = 1.0;

        // Blue envelope V-flap line.
        let flap_y = -0.72 + ex.abs() * 0.92;
        let dist_flap = (ey - flap_y).abs();
        if ey > -0.78 && ex.abs() < 0.95 && dist_flap < 0.115 {
            r = 0.12;
            g = 0.36;
            b = 0.78;
        }
    } else if rounded_box(ex, ey - 0.06, 1.0, 1.0, 0.18) <= 0.0 {
        // Soft shadow under envelope.
        r *= 0.76;
        g *= 0.76;
        b *= 0.80;
    }

    // Magnifying glass badge at bottom-right.
    let lx = u - 0.655;
    let ly = v - 0.635;
    let d_lens = (lx * lx + ly * ly).sqrt();

    // Handle tilted at 45 degrees.
    let hx = (lx - 0.085) * 0.7071 + (ly - 0.085) * 0.7071;
    let hy = -(lx - 0.085) * 0.7071 + (ly - 0.085) * 0.7071;
    if hx > 0.0 && hx < 0.11 && hy.abs() < 0.026 {
        r = 0.14;
        g = 0.82;
        b = 0.56;
    }

    if d_lens < 0.132 {
        if d_lens > 0.092 {
            // Emerald lens ring.
            r = 0.13;
            g = 0.79;
            b = 0.53;
        } else {
            // Deep navy lens interior with bright center dot.
            r = 0.08;
            g = 0.20;
            b = 0.45;
            if d_lens < 0.036 {
                r = 0.35;
                g = 0.94;
                b = 0.70;
            }
        }
    }

    [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0), 1.0]
}

fn rounded_box(x: f32, y: f32, w: f32, h: f32, rad: f32) -> f32 {
    let qx = x.abs() - (w - rad);
    let qy = y.abs() - (h - rad);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - rad
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn window_icon() -> eframe::egui::IconData {
    let size = 128;
    eframe::egui::IconData {
        rgba: render_rgba(size),
        width: size,
        height: size,
    }
}

/// Writes an entire macOS `.iconset` directory ready for `iconutil -c icns`.
pub fn write_iconset(dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let specs = [
        ("icon_16x16.png", 16u32),
        ("icon_16x16@2x.png", 32),
        ("icon_32x32.png", 32),
        ("icon_32x32@2x.png", 64),
        ("icon_128x128.png", 128),
        ("icon_128x128@2x.png", 256),
        ("icon_256x256.png", 256),
        ("icon_256x256@2x.png", 512),
        ("icon_512x512.png", 512),
        ("icon_512x512@2x.png", 1024),
    ];
    for (name, px) in specs {
        let rgba = render_rgba(px);
        image::save_buffer(dir.join(name), &rgba, px, px, image::ColorType::Rgba8).map_err(|e| e.to_string())?;
    }
    Ok(())
}
