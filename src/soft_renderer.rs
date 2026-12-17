use egui::epaint::{ClippedPrimitive, ImageData, Mesh, Primitive, Vertex};
use egui::{Color32, TextureId, TexturesDelta};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashMap;
use winit::window::Window;

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [u32; 1],
}

#[link(name = "user32")]
extern "system" {
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn StretchDIBits(
        hdc: isize,
        x_dest: i32,
        y_dest: i32,
        dest_width: i32,
        dest_height: i32,
        x_src: i32,
        y_src: i32,
        src_width: i32,
        src_height: i32,
        lp_bits: *const u32,
        lpbmi: *const BitmapInfo,
        i_usage: u32,
        rop: u32,
    ) -> i32;
}

struct Texture {
    width: usize,
    height: usize,
    pixels: Vec<Color32>,
}

pub struct SoftRenderer {
    textures: HashMap<TextureId, Texture>,
    buffer: Vec<u32>,
    width: usize,
    height: usize,
}

impl SoftRenderer {
    pub fn new() -> Self {
        Self {
            textures: HashMap::new(),
            buffer: Vec::new(),
            width: 0,
            height: 0,
        }
    }

    pub fn update_textures(&mut self, delta: &TexturesDelta) {
        for (id, image_delta) in &delta.set {
            let (img_w, img_h, pixels): (usize, usize, Vec<Color32>) = match &image_delta.image {
                ImageData::Color(c) => (c.size[0], c.size[1], c.pixels.clone()),
                ImageData::Font(f) => (f.size[0], f.size[1], f.srgba_pixels(None).collect()),
            };

            if let Some([px, py]) = image_delta.pos {
                if let Some(tex) = self.textures.get_mut(id) {
                    for y in 0..img_h {
                        let dst_y = py + y;
                        if dst_y >= tex.height {
                            continue;
                        }
                        for x in 0..img_w {
                            let dst_x = px + x;
                            if dst_x < tex.width {
                                tex.pixels[dst_y * tex.width + dst_x] = pixels[y * img_w + x];
                            }
                        }
                    }
                    continue;
                }
            }
            self.textures.insert(
                *id,
                Texture {
                    width: img_w,
                    height: img_h,
                    pixels,
                },
            );
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    pub fn render(
        &mut self,
        window: &Window,
        primitives: &[ClippedPrimitive],
        pixels_per_point: f32,
        clear: Color32,
    ) {
        let size = window.inner_size();
        let w = size.width as usize;
        let h = size.height as usize;
        if w == 0 || h == 0 {
            return;
        }
        if self.width != w || self.height != h {
            self.width = w;
            self.height = h;
            self.buffer.resize(w * h, 0);
        }
        let clear_px = ((clear.r() as u32) << 16) | ((clear.g() as u32) << 8) | (clear.b() as u32);
        self.buffer.fill(clear_px);

        for ClippedPrimitive {
            clip_rect,
            primitive,
        } in primitives
        {
            if let Primitive::Mesh(mesh) = primitive {
                let min_x = ((clip_rect.min.x * pixels_per_point).floor() as i32).max(0);
                let min_y = ((clip_rect.min.y * pixels_per_point).floor() as i32).max(0);
                let max_x = ((clip_rect.max.x * pixels_per_point).ceil() as i32).min(w as i32);
                let max_y = ((clip_rect.max.y * pixels_per_point).ceil() as i32).min(h as i32);
                if min_x >= max_x || min_y >= max_y {
                    continue;
                }
                self.draw_mesh(mesh, pixels_per_point, [min_x, min_y, max_x, max_y]);
            }
        }

        self.present_gdi(window);
    }

    fn draw_mesh(&mut self, mesh: &Mesh, ppp: f32, clip: [i32; 4]) {
        let tex = self.textures.get(&mesh.texture_id);
        for tri in mesh.indices.as_chunks::<3>().0 {
            let v0 = &mesh.vertices[tri[0] as usize];
            let v1 = &mesh.vertices[tri[1] as usize];
            let v2 = &mesh.vertices[tri[2] as usize];
            Self::draw_triangle(
                &mut self.buffer,
                self.width,
                tex,
                v0,
                v1,
                v2,
                ppp,
                clip,
            );
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn draw_triangle(
        buf: &mut [u32],
        buf_w: usize,
        tex: Option<&Texture>,
        v0: &Vertex,
        v1: &Vertex,
        v2: &Vertex,
        ppp: f32,
        clip: [i32; 4],
    ) {
        let mut v1 = v1;
        let mut v2 = v2;
        let x0 = v0.pos.x * ppp;
        let y0 = v0.pos.y * ppp;
        let mut x1 = v1.pos.x * ppp;
        let mut y1 = v1.pos.y * ppp;
        let mut x2 = v2.pos.x * ppp;
        let mut y2 = v2.pos.y * ppp;

        let mut area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
        if area.abs() < 1e-4 {
            return;
        }
        if area < 0.0 {
            std::mem::swap(&mut v1, &mut v2);
            std::mem::swap(&mut x1, &mut x2);
            std::mem::swap(&mut y1, &mut y2);
            area = -area;
        }
        let inv_area = 1.0 / area;

        // Top-left edge rule prevents diagonal double-blending on shared quad edges.
        let top_left_0 = (y1 == y2 && x2 > x1) || (y2 < y1);
        let top_left_1 = (y2 == y0 && x0 > x2) || (y0 < y2);
        let top_left_2 = (y0 == y1 && x1 > x0) || (y1 < y0);

        let min_x = (x0.min(x1).min(x2).floor() as i32).max(clip[0]);
        let min_y = (y0.min(y1).min(y2).floor() as i32).max(clip[1]);
        let max_x = (x0.max(x1).max(x2).ceil() as i32).min(clip[2]);
        let max_y = (y0.max(y1).max(y2).ceil() as i32).min(clip[3]);
        if min_x >= max_x || min_y >= max_y {
            return;
        }

        // Fast path for flat-colored un-textured triangles (solid fills, cards, buttons)
        let flat_color = v0.color == v1.color && v1.color == v2.color;
        let use_tex = tex.is_some()
            && !(v0.uv.x == 0.0
                && v0.uv.y == 0.0
                && v1.uv.x == 0.0
                && v1.uv.y == 0.0
                && v2.uv.x == 0.0
                && v2.uv.y == 0.0);

        for py in min_y..max_y {
            let cy = py as f32 + 0.5;
            let row_off = (py as usize) * buf_w;
            for px in min_x..max_x {
                let cx = px as f32 + 0.5;
                let e0 = (x1 - cx) * (y2 - cy) - (y1 - cy) * (x2 - cx);
                let e1 = (x2 - cx) * (y0 - cy) - (y2 - cy) * (x0 - cx);
                let e2 = area - e0 - e1;
                if (e0 < 0.0 || (e0 == 0.0 && !top_left_0))
                    || (e1 < 0.0 || (e1 == 0.0 && !top_left_1))
                    || (e2 < 0.0 || (e2 == 0.0 && !top_left_2))
                {
                    continue;
                }
                let w0 = e0 * inv_area;
                let w1 = e1 * inv_area;
                let w2 = 1.0 - w0 - w1;

                let (mut sr, mut sg, mut sb, mut sa) = if flat_color {
                    (
                        v0.color.r() as u32,
                        v0.color.g() as u32,
                        v0.color.b() as u32,
                        v0.color.a() as u32,
                    )
                } else {
                    let r = (w0 * v0.color.r() as f32 + w1 * v1.color.r() as f32 + w2 * v2.color.r() as f32)
                        .clamp(0.0, 255.0) as u32;
                    let g = (w0 * v0.color.g() as f32 + w1 * v1.color.g() as f32 + w2 * v2.color.g() as f32)
                        .clamp(0.0, 255.0) as u32;
                    let b = (w0 * v0.color.b() as f32 + w1 * v1.color.b() as f32 + w2 * v2.color.b() as f32)
                        .clamp(0.0, 255.0) as u32;
                    let a = (w0 * v0.color.a() as f32 + w1 * v1.color.a() as f32 + w2 * v2.color.a() as f32)
                        .clamp(0.0, 255.0) as u32;
                    (r, g, b, a)
                };

                if use_tex {
                    if let Some(t) = tex {
                        let u = w0 * v0.uv.x + w1 * v1.uv.x + w2 * v2.uv.x;
                        let v = w0 * v0.uv.y + w1 * v1.uv.y + w2 * v2.uv.y;
                        let tp = Self::sample_bilinear(t, u, v);
                        sr = (sr * tp[0] as u32 + 127) / 255;
                        sg = (sg * tp[1] as u32 + 127) / 255;
                        sb = (sb * tp[2] as u32 + 127) / 255;
                        sa = (sa * tp[3] as u32 + 127) / 255;
                    }
                }

                if sa == 0 {
                    continue;
                }
                let idx = row_off + (px as usize);
                if sa == 255 {
                    buf[idx] = (sr << 16) | (sg << 8) | sb;
                } else {
                    let dst = buf[idx];
                    let dr = (dst >> 16) & 0xFF;
                    let dg = (dst >> 8) & 0xFF;
                    let db = dst & 0xFF;
                    let inv_a = 255 - sa;
                    let out_r = (sr + (dr * inv_a + 127) / 255).min(255);
                    let out_g = (sg + (dg * inv_a + 127) / 255).min(255);
                    let out_b = (sb + (db * inv_a + 127) / 255).min(255);
                    buf[idx] = (out_r << 16) | (out_g << 8) | out_b;
                }
            }
        }
    }

    #[inline]
    fn sample_bilinear(tex: &Texture, u: f32, v: f32) -> [u8; 4] {
        if tex.width == 0 || tex.height == 0 {
            return [255, 255, 255, 255];
        }
        let fx = u.clamp(0.0, 1.0) * (tex.width as f32) - 0.5;
        let fy = v.clamp(0.0, 1.0) * (tex.height as f32) - 0.5;
        let x0 = (fx.floor() as isize).clamp(0, tex.width as isize - 1) as usize;
        let y0 = (fy.floor() as isize).clamp(0, tex.height as isize - 1) as usize;
        let x1 = (x0 + 1).min(tex.width - 1);
        let y1 = (y0 + 1).min(tex.height - 1);
        let tx = (fx - fx.floor()).clamp(0.0, 1.0);
        let ty = (fy - fy.floor()).clamp(0.0, 1.0);

        let c00 = tex.pixels[y0 * tex.width + x0];
        let c10 = tex.pixels[y0 * tex.width + x1];
        let c01 = tex.pixels[y1 * tex.width + x0];
        let c11 = tex.pixels[y1 * tex.width + x1];

        let w00 = (1.0 - tx) * (1.0 - ty);
        let w10 = tx * (1.0 - ty);
        let w01 = (1.0 - tx) * ty;
        let w11 = tx * ty;

        let r = (c00.r() as f32 * w00 + c10.r() as f32 * w10 + c01.r() as f32 * w01 + c11.r() as f32 * w11)
            .round() as u8;
        let g = (c00.g() as f32 * w00 + c10.g() as f32 * w10 + c01.g() as f32 * w01 + c11.g() as f32 * w11)
            .round() as u8;
        let b = (c00.b() as f32 * w00 + c10.b() as f32 * w10 + c01.b() as f32 * w01 + c11.b() as f32 * w11)
            .round() as u8;
        let a = (c00.a() as f32 * w00 + c10.a() as f32 * w10 + c01.a() as f32 * w01 + c11.a() as f32 * w11)
            .round() as u8;
        [r, g, b, a]
    }

    fn present_gdi(&self, window: &Window) {
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = win32.hwnd.get();
        let bmi = BitmapInfo {
            bmi_header: BitmapInfoHeader {
                bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                bi_width: self.width as i32,
                bi_height: -(self.height as i32),
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: 0,
                bi_size_image: 0,
                bi_x_pels_per_meter: 0,
                bi_y_pels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            bmi_colors: [0],
        };
        unsafe {
            let hdc = GetDC(hwnd);
            if hdc != 0 {
                StretchDIBits(
                    hdc,
                    0,
                    0,
                    self.width as i32,
                    self.height as i32,
                    0,
                    0,
                    self.width as i32,
                    self.height as i32,
                    self.buffer.as_ptr(),
                    &bmi,
                    0,
                    0x00CC_0020, // SRCCOPY
                );
                ReleaseDC(hwnd, hdc);
            }
        }
    }
}
