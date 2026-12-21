use std::io::Cursor;
use std::sync::LazyLock;

use ring::rand::{SecureRandom, SystemRandom};

const WIDTH: usize = 320;
const HEIGHT: usize = 120;
const GLYPHS: &[u8] = b"3456789qwertyuipasdfghjkzxcvbnmQWERTYUIOPASDFGHJKLZXCVBNM";
const ALPHABET: &[u8] =
    b"qwertyuipasdfghjkzxcvbnmQWERTYUIOPASDFGHJKLZXCVBNMQWERTYUIPASDFGHJKZXCVBNMQWERTYUIOPASDFGHJKLZXCVBNM3456789";
const CELL: usize = 112;
const GLYPH_HEIGHT: usize = 96;

// Alpha masks from the pinned upstream captcha.ttf at its original 80px and 53px sizes.
static INK: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let data = include_bytes!("../../../../resources/pear/auth/captcha-glyphs.png");
    let mut reader = png::Decoder::new(Cursor::new(data))
        .read_info()
        .expect("bundled glyph atlas");
    let mut pixels = vec![0; reader.output_buffer_size().expect("atlas dimensions")];
    reader.next_frame(&mut pixels).expect("complete glyph atlas");
    pixels
});

struct Samples(std::array::IntoIter<u8, 192>);

impl Samples {
    fn next(&mut self) -> usize {
        self.0.next().expect("challenge random sample budget") as usize
    }
    fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + (self.next() * (hi - lo + 1) / 256)
    }
    fn color(&mut self, lo: usize, hi: usize) -> [u8; 3] {
        std::array::from_fn(|_| self.range(lo, hi) as u8)
    }
}

fn glyph(image: &mut [[u8; 3]], character: u8, origin: (i32, i32), row: usize, color: [u8; 3]) {
    let index = GLYPHS.iter().position(|&c| c == character).expect("known glyph");
    let stride = CELL * GLYPHS.len();
    for y in 0..GLYPH_HEIGHT {
        for x in 0..CELL {
            let (dx, dy) = (origin.0 + x as i32 - 16, origin.1 + y as i32);
            if !(0..WIDTH as i32).contains(&dx) || !(0..HEIGHT as i32).contains(&dy) {
                continue;
            }
            let alpha = u32::from(INK[(row * GLYPH_HEIGHT + y) * stride + index * CELL + x]);
            let pixel = &mut image[dy as usize * WIDTH + dx as usize];
            for (channel, ink) in pixel.iter_mut().zip(color) {
                *channel = ((u32::from(*channel) * (255 - alpha) + u32::from(ink) * alpha + 127) / 255) as u8;
            }
        }
    }
}

// Pillow BLUR samples the border of a 5×5 square.
fn blur(image: &[[u8; 3]]) -> Vec<[u8; 3]> {
    let mut output = image.to_vec();
    for y in 2..HEIGHT - 2 {
        for x in 2..WIDTH - 2 {
            let mut sums = [8u16; 3];
            for (dy, row) in image[(y - 2) * WIDTH..(y + 3) * WIDTH]
                .as_chunks::<WIDTH>()
                .0
                .iter()
                .enumerate()
            {
                for (dx, p) in row[x - 2..=x + 2].iter().enumerate() {
                    if dx != 0 && dx != 4 && dy != 0 && dy != 4 {
                        continue;
                    }
                    for (sum, value) in sums.iter_mut().zip(p) {
                        *sum += u16::from(*value);
                    }
                }
            }
            output[y * WIDTH + x] = sums.map(|n| (n / 16) as u8);
        }
    }
    output
}

// Pillow ModeFilter(8) uses a radius of four and discards modes with fewer than three samples.
fn mode_filter(image: &[[u8; 3]]) -> Vec<[u8; 3]> {
    let mut output = image.to_vec();
    for y in 0..HEIGHT {
        let ymin = y.saturating_sub(4);
        let ymax = (y + 4).min(HEIGHT - 1);
        for x in 0..WIDTH {
            let mut counts = [[0u8; 256]; 3];
            let mut modes = image[y * WIDTH + x];
            let mut best = [2; 3];
            let xmin = x.saturating_sub(4);
            let xmax = (x + 4).min(WIDTH - 1);
            for row in image[ymin * WIDTH..(ymax + 1) * WIDTH].as_chunks::<WIDTH>().0 {
                for pixel in &row[xmin..=xmax] {
                    for c in 0..3 {
                        let value = pixel[c];
                        let frequency = &mut counts[c][usize::from(value)];
                        *frequency += 1;
                        if *frequency > best[c] || (*frequency == best[c] && best[c] > 2 && value < modes[c]) {
                            best[c] = *frequency;
                            modes[c] = value;
                        }
                    }
                }
            }
            output[y * WIDTH + x] = modes;
        }
    }
    output
}

pub(super) fn generate() -> laravel::Result<(Vec<u8>, String)> {
    let mut bytes = [0; 192];
    SystemRandom::new().fill(&mut bytes).map_err(|_| laravel::abort(500))?;
    let mut r = Samples(bytes.into_iter());
    let mut characters = ALPHABET.to_vec();
    let code: Vec<_> = (0..4)
        .map(|_| {
            let i = r.range(0, characters.len() - 1);
            characters.swap_remove(i)
        })
        .collect();
    let mut image = vec![r.color(200, 255); WIDTH * HEIGHT];
    for _ in 0..5 {
        let color = r.color(150, 200);
        let mut noise = ALPHABET.to_vec();
        for _ in 0..2 {
            let character = noise.swap_remove(r.range(0, noise.len() - 1));
            let point = (r.range(0, WIDTH + 10) as i32 - 10, r.range(0, HEIGHT + 10) as i32 - 10);
            glyph(&mut image, character, point, 1, color);
        }
    }
    for (i, ch) in code.iter().copied().enumerate() {
        let point = (r.range(i * 76, i * 88) as i32, r.range(24, 40) as i32);
        glyph(&mut image, ch, point, 0, r.color(30, 150));
    }
    let image = mode_filter(&blur(&image));
    let mut result = Vec::new();
    {
        let mut png = png::Encoder::new(&mut result, WIDTH as u32, HEIGHT as u32);
        png.set_color(png::ColorType::Rgb);
        png.set_depth(png::BitDepth::Eight);
        let mut writer = png.write_header().map_err(|_| laravel::abort(500))?;
        writer
            .write_image_data(image.as_flattened())
            .map_err(|_| laravel::abort(500))?;
    }
    Ok((
        result,
        String::from_utf8(code).expect("ASCII alphabet").to_ascii_lowercase(),
    ))
}
