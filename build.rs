#[path = "src/icon.rs"]
mod icon;
use std::{env, fs, path::PathBuf};

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    let file = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("gate.ico");
    let sizes = [16u32, 32, 48, 64, 128];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data = vec![];
    for size in sizes {
        let start = data.len();
        let stride = size as usize * 4;
        let mask_stride = size.div_ceil(32) * 4;
        for value in [
            40,
            size,
            2 * size,
            0x00200001,
            0,
            size * size * 4,
            0,
            0,
            0,
            0,
        ] {
            data.extend(value.to_le_bytes());
        }
        let rgba = icon::rgba(size);
        for row in rgba.chunks_exact(stride).rev() {
            for p in row.as_chunks::<4>().0 {
                data.extend([p[2], p[1], p[0], p[3]]);
            }
        }
        data.resize(data.len() + (mask_stride * size) as usize, 0);
        ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend(((data.len() - start) as u32).to_le_bytes());
        ico.extend(((6 + 16 * sizes.len() + start) as u32).to_le_bytes());
    }
    ico.extend(data);
    fs::write(&file, ico)?;
    winresource::WindowsResource::new()
        .set("FileDescription", "TG Gate")
        .set("ProductName", "TG Gate")
        .set("OriginalFilename", "tg-gate.exe")
        .set_icon(&file.to_string_lossy().replace('\\', "/"))
        .compile()
}
