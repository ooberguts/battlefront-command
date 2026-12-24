//! Render the dashboard's compass emblem as multi-size Windows resources.
//! No external assets or network access are needed to build the icon.
use std::{env, fs, path::PathBuf, process::Command};

fn color(x: f64, y: f64) -> [u8; 4] {
    let r = x.hypot(y);
    if r > 0.99 {
        return [0; 4];
    }
    let gold = [255, 190, 85, 255];
    let pale = [255, 234, 182, 255];
    if r > 0.93 {
        return gold;
    }
    let phase = (y.atan2(x) + 0.17).rem_euclid(std::f64::consts::FRAC_PI_3);
    if r > 0.724 && r < 0.812 && phase > 0.14 {
        return gold;
    }
    let a = x.abs();
    if y >= 2.05 * a - 0.685 && y <= 0.50 * a + 0.112 {
        return if x < 0.0 { pale } else { [255, 158, 56, 255] };
    }
    if y > 0.222 + 0.55 * a && y < 0.571 - 1.23 * a {
        return gold;
    }
    [14, 26, (49.0 - 14.0 * y) as u8, 255]
}
fn rgba(n: usize) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..n {
        for x in 0..n {
            let mut sum = [0u32; 4];
            for j in 0..4 {
                for i in 0..4 {
                    let coord = |a: usize| (a as f64 + 0.5) / (2.0 * n as f64) - 1.0;
                    let c = color(coord(x * 4 + i), coord(y * 4 + j));
                    for k in 0..4 {
                        sum[k] += c[k] as u32
                    }
                }
            }
            let count = (sum[3] / 255).max(1);
            for s in &sum[..3] {
                pixels.push((s / count) as u8)
            }
            pixels.push((sum[3] / 16) as u8);
        }
    }
    pixels
}
fn resource(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for word in [
        0xffff,
        kind,
        0xffff,
        id,
        0,
        0,
        if id == 0 { 0 } else { 0x1030 },
        0,
        0,
        0,
        0,
        0,
    ] {
        out.extend(word.to_le_bytes());
    }
    out.extend(data);
    while out.len() % 4 != 0 {
        out.push(0)
    }
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(dir.join("icon.rgba"), rgba(64)).unwrap();
    let sizes = [16usize, 24, 32, 48, 64, 128, 256];
    let mut res = Vec::new();
    resource(&mut res, 0, 0, &[]);
    let mut group = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut ico = group.clone();
    let mut images = Vec::new();
    for (i, n) in sizes.into_iter().enumerate() {
        let pixels = rgba(n);
        let mut dib = Vec::new();
        for value in [
            40,
            n as u32,
            n as u32 * 2,
            0x00200001,
            0,
            (n * n * 4) as u32,
            0,
            0,
            0,
            0,
        ] {
            dib.extend(value.to_le_bytes());
        }
        for row in pixels.chunks_exact(n * 4).rev() {
            for p in row.chunks_exact(4) {
                dib.extend([p[2], p[1], p[0], p[3]])
            }
        }
        dib.resize(dib.len() + n * n.div_ceil(32) * 4, 0);
        let id = i as u16 + 1;
        resource(&mut res, 3, id, &dib);
        for entry in [&mut group, &mut ico] {
            entry.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
            entry.extend((dib.len() as u32).to_le_bytes());
        }
        group.extend(id.to_le_bytes());
        ico.extend(((6 + 16 * sizes.len() + images.len()) as u32).to_le_bytes());
        images.extend(dib);
    }
    ico.extend(images);
    fs::write(dir.join("Battlefront.ico"), ico).unwrap();
    resource(&mut res, 14, 1, &group);
    let file = dir.join("icon.res");
    fs::write(&file, res).unwrap();
    if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "gnu" {
        let object = dir.join("icon.o");
        let status = Command::new(env::var_os("WINDRES").unwrap_or_else(|| "windres".into()))
            .args(["-J", "res", "-O", "coff", "-i"])
            .arg(file)
            .arg("-o")
            .arg(&object)
            .status()
            .expect("Install MinGW windres or set WINDRES");
        assert!(status.success());
        println!("cargo:rustc-link-arg-bins={}", object.display());
    } else {
        println!("cargo:rustc-link-arg-bins={}", file.display());
    }
}
