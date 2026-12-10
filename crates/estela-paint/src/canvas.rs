//! A pixel buffer: the thing we paint into, and dump as a PPM to look at.

use crate::color::Color;
use estela_layout::geometry::Rect;

/// A grid of pixels, row by row, top to bottom.
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pixels: Vec<u32>,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Canvas {
        Canvas::filled(width, height, Color::WHITE)
    }

    pub fn filled(width: u32, height: u32, color: Color) -> Canvas {
        Canvas {
            width,
            height,
            pixels: vec![color.as_u32(); (width * height) as usize],
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<Color> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(Color::from_u32(self.pixels[(y * self.width + x) as usize]))
    }

    pub fn set_pixel(&mut self, x: u32, y: u32, color: Color) {
        if x < self.width && y < self.height {
            self.pixels[(y * self.width + x) as usize] = color.as_u32();
        }
    }

    /// Fill a rectangle, clipped to the canvas. Rects outside are ignored.
    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let x0 = rect.x.floor() as i32;
        let y0 = rect.y.floor() as i32;
        let x1 = (rect.x + rect.width).ceil() as i32;
        let y1 = (rect.y + rect.height).ceil() as i32;
        let x0 = x0.clamp(0, self.width as i32);
        let y0 = y0.clamp(0, self.height as i32);
        let x1 = x1.clamp(0, self.width as i32);
        let y1 = y1.clamp(0, self.height as i32);
        for y in y0..y1 {
            for x in x0..x1 {
                self.set_pixel(x as u32, y as u32, color);
            }
        }
    }

    /// Fill a rectangle from raw numbers, clipped to the canvas.
    pub fn fill_xy(&mut self, x: f32, y: f32, width: f32, height: f32, color: Color) {
        self.fill_rect(Rect::new(x, y, width, height), color);
    }

    /// Copy another canvas onto this one at (dx, dy), clipped to the edges
    /// of both. Pixels that fall outside are skipped.
    pub fn blit(&mut self, src: &Canvas, dx: i32, dy: i32) {
        for y in 0..src.height as i32 {
            for x in 0..src.width as i32 {
                let tx = dx + x;
                let ty = dy + y;
                if tx < 0 || ty < 0 || tx >= self.width as i32 || ty >= self.height as i32 {
                    continue;
                }
                let color = src.pixels[(y * src.width as i32 + x) as usize];
                self.pixels[(ty * self.width as i32 + tx) as usize] = color;
            }
        }
    }

    /// The raw buffer, for handing to a window.
    pub fn buffer(&self) -> &[u32] {
        &self.pixels
    }

    /// P6 PPM bytes: header plus raw RGB. Any image viewer opens it.
    pub fn to_ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        for pixel in &self.pixels {
            let color = Color::from_u32(*pixel);
            out.extend_from_slice(&[color.r, color.g, color.b]);
        }
        out
    }

    pub fn write_ppm(&self, path: &str) -> std::io::Result<()> {
        std::fs::write(path, self.to_ppm())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_canvas_is_white() {
        let canvas = Canvas::new(4, 3);
        assert_eq!(canvas.pixel(0, 0), Some(Color::WHITE));
        assert_eq!(canvas.pixel(3, 2), Some(Color::WHITE));
        assert_eq!(canvas.pixel(4, 0), None);
    }

    #[test]
    fn fill_rect_paints_only_its_area() {
        let mut canvas = Canvas::new(10, 10);
        canvas.fill_rect(Rect::new(2.0, 2.0, 3.0, 3.0), Color::BLACK);
        assert_eq!(canvas.pixel(2, 2), Some(Color::BLACK));
        assert_eq!(canvas.pixel(4, 4), Some(Color::BLACK));
        assert_eq!(canvas.pixel(5, 5), Some(Color::WHITE));
        assert_eq!(canvas.pixel(1, 2), Some(Color::WHITE));
    }

    #[test]
    fn fill_rect_clips_at_the_edges() {
        let mut canvas = Canvas::new(5, 5);
        canvas.fill_rect(Rect::new(-2.0, -2.0, 5.0, 5.0), Color::BLACK);
        assert_eq!(canvas.pixel(0, 0), Some(Color::BLACK));
        assert_eq!(canvas.pixel(2, 2), Some(Color::BLACK));
        assert_eq!(canvas.pixel(3, 3), Some(Color::WHITE));
        canvas.fill_rect(Rect::new(10.0, 10.0, 5.0, 5.0), Color::BLACK);
        assert_eq!(canvas.pixel(4, 4), Some(Color::WHITE));
    }

    #[test]
    fn blit_copies_pixels_at_an_offset() {
        let mut dst = Canvas::new(4, 4);
        let src = Canvas::filled(2, 2, Color::BLACK);
        dst.blit(&src, 1, 1);
        assert_eq!(dst.pixel(0, 0), Some(Color::WHITE));
        assert_eq!(dst.pixel(1, 1), Some(Color::BLACK));
        assert_eq!(dst.pixel(2, 2), Some(Color::BLACK));
        assert_eq!(dst.pixel(3, 3), Some(Color::WHITE));
    }

    #[test]
    fn blit_clips_at_the_edges() {
        let mut dst = Canvas::new(3, 3);
        let src = Canvas::filled(2, 2, Color::BLACK);
        dst.blit(&src, 2, 2);
        assert_eq!(dst.pixel(2, 2), Some(Color::BLACK));
        assert_eq!(dst.pixel(0, 0), Some(Color::WHITE));
        dst.blit(&src, -1, -1);
        assert_eq!(dst.pixel(0, 0), Some(Color::BLACK));
    }

    #[test]
    fn ppm_has_the_right_header_and_size() {
        let canvas = Canvas::filled(2, 1, Color::rgb(1, 2, 3));
        let ppm = canvas.to_ppm();
        assert!(ppm.starts_with(b"P6\n2 1\n255\n"));
        assert_eq!(ppm.len(), "P6\n2 1\n255\n".len() + 6);
        assert_eq!(&ppm[ppm.len() - 3..], &[1, 2, 3]);
    }
}
