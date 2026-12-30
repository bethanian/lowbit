//! Offline modes used for captures and benchmarks; the wallpaper never enters here.
use crate::{
    gpu::{Gpu, Shot, Stopwatch},
    scenes::{Look, SCENES},
};
use std::io::Write;
use windows::{
    Win32::{Foundation::RECT, Graphics::Direct3D11::*, Graphics::Dxgi::Common::*},
    core::*,
};

struct Options {
    scene: usize,
    size: [u32; 2],
    look: Look,
    scale: f32,
    time: f32,
}

fn options(args: &[String]) -> Options {
    let find = |key: &str| args.iter().position(|a| a == key).and_then(|i| args.get(i + 1));
    let number = |key: &str| find(key).and_then(|v| v.parse::<f32>().ok());
    let scene = number("--scene").unwrap_or(0.0) as usize % SCENES.len();
    let mut look = SCENES[scene].look;
    look.pixel = number("--pixel").map_or(look.pixel, |v| (v as u32).clamp(1, 16));
    look.palette = number("--palette").map_or(look.palette, |v| v as usize % 9);
    look.kernel = number("--kernel").map_or(look.kernel, |v| v as usize % 6);
    look.levels = number("--levels").map_or(look.levels, |v| (v as u32).clamp(2, 6));
    let size = find("--size")
        .and_then(|s| s.split_once('x'))
        .and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]))
        .unwrap_or([2560, 1440]);
    Options { scene, size, look, scale: number("--scale").unwrap_or(1.0), time: number("--time").unwrap_or(30.0) }
}

/// `--render out.bmp`, or `--render - --frames n --fps f` for raw BGRA on stdout.
pub fn render(args: &[String]) -> Result<()> {
    let o = options(args);
    let find = |key: &str| args.iter().position(|a| a == key).and_then(|i| args.get(i + 1));
    let frames: u32 = find("--frames").and_then(|v| v.parse().ok()).unwrap_or(1);
    let fps: f32 = find("--fps").and_then(|v| v.parse().ok()).unwrap_or(30.0);
    let path = args.get(1).map(String::as_str).unwrap_or("lowbit.bmp");
    let gpu = Gpu::new()?;
    let art = o.size.map(|v| v.div_ceil(o.look.pixel));
    let canvas = gpu.canvas(art, o.scale)?;
    let texture = gpu.texture(art[0], art[1], DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET)?;
    let target = gpu.target(&texture)?;
    let clip = RECT { left: 0, top: 0, right: art[0] as i32, bottom: art[1] as i32 };
    for i in 0..frames {
        let shot = Shot { scene: o.scene, look: &o.look, custom: [0; 3], time: o.time + i as f32 / fps, cursor: [0.0; 2] };
        gpu.draw(&canvas, &target, &shot, clip);
        let (w, h, bytes) = gpu.read(&texture)?;
        let written = if path == "-" { std::io::stdout().write_all(&bytes) } else { std::fs::write(path, bitmap(w, h, &bytes)) };
        written.map_err(|e| Error::new(HRESULT(-1), e.to_string()))?;
    }
    Ok(())
}

fn bitmap(w: u32, h: u32, bytes: &[u8]) -> Vec<u8> {
    let mut file = Vec::from(*b"BM");
    for v in [54 + bytes.len() as u32, 0, 54, 40, w, (h as i32).wrapping_neg() as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        file.extend(v.to_le_bytes());
    }
    file.extend(bytes);
    file
}

pub fn save(gpu: &Gpu, texture: &ID3D11Texture2D, path: &str) -> Result<()> {
    let (w, h, bytes) = gpu.read(texture)?;
    std::fs::write(path, bitmap(w, h, &bytes)).map_err(|e| Error::new(HRESULT(-1), e.to_string()))
}

/// `--bench`: GPU milliseconds per frame for every scene, back to back, median of 200.
pub fn bench(args: &[String]) -> Result<()> {
    let base = options(args);
    let gpu = Gpu::new()?;
    println!("output {}x{}, tone scale {}", base.size[0], base.size[1], base.scale);
    for (index, scene) in SCENES.iter().enumerate() {
        for pixel in [2u32, 3, 4] {
            let look = Look { pixel, ..scene.look };
            let art = base.size.map(|v| v.div_ceil(pixel));
            let canvas = gpu.canvas(art, base.scale)?;
            let texture = gpu.texture(art[0], art[1], DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET)?;
            let target = gpu.target(&texture)?;
            let clip = RECT { left: 0, top: 0, right: art[0] as i32, bottom: art[1] as i32 };
            let mut watch = Stopwatch::new(&gpu)?;
            let mut times = Vec::new();
            for i in 0..260 {
                let shot = Shot { scene: index, look: &look, custom: [0; 3], time: i as f32 * 0.7, cursor: [0.0; 2] };
                watch.time(&gpu, || gpu.draw(&canvas, &target, &shot, clip));
                unsafe { gpu.ctx.Flush() };
                let start = std::time::Instant::now();
                let ms = loop {
                    if let Some(ms) = watch.take(&gpu) {
                        break Some(ms);
                    }
                    if start.elapsed().as_millis() > 200 {
                        break None;
                    }
                    std::hint::spin_loop();
                };
                if i >= 60 {
                    times.extend(ms);
                }
            }
            times.sort_by(f32::total_cmp);
            if times.is_empty() {
                println!("{:<11} {pixel}px  no timing available", scene.name);
                continue;
            }
            println!(
                "{:<11} {pixel}px  {:>4}x{:<4}  median {:.3} ms  p99 {:.3} ms",
                scene.name,
                art[0],
                art[1],
                times[times.len() / 2],
                times[times.len() * 99 / 100]
            );
        }
    }
    Ok(())
}
