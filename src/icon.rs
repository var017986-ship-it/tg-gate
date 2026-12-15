pub fn rgba(size: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        for col in 0..size {
            let mut color = [0u32; 4];
            for dy in 0..4 {
                for dx in 0..4 {
                    let x = (col as f32 + (dx as f32 + 0.5) / 4.) / size as f32;
                    let y = (row as f32 + (dy as f32 + 0.5) / 4.) / size as f32;
                    if ((x - 0.5).abs() - 0.26)
                        .max(0.)
                        .hypot(((y - 0.5).abs() - 0.26).max(0.))
                        > 0.24
                    {
                        continue;
                    }
                    let radius = (x - 0.5).hypot((0.475 - y).max(0.));
                    let arch = (0.193..0.31).contains(&radius) && y < 0.809;
                    let gate = radius < 0.118 && y < 0.81 + (x - 0.5) * 0.45;
                    let rgb = if arch || gate {
                        [9, 31, 37]
                    } else {
                        [
                            117 - (55. * y) as u32,
                            245 - (33. * y) as u32,
                            202 + (16. * y) as u32,
                        ]
                    };
                    for i in 0..3 {
                        color[i] += rgb[i];
                    }
                    color[3] += 1;
                }
            }
            let count = color[3].max(1);
            pixels.extend_from_slice(&[
                (color[0] / count) as u8,
                (color[1] / count) as u8,
                (color[2] / count) as u8,
                (255 * color[3] / 16) as u8,
            ]);
        }
    }
    pixels
}
