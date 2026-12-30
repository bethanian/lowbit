//! Compiles every shader to bytecode and bakes the blue-noise tile, so the
//! running program never loads a compiler or reads an asset from disk.
use std::{env, fs, path::Path};
use windows::{
    Win32::Graphics::Direct3D::{Fxc::*, ID3DBlob},
    core::PCSTR,
};

const SHADERS: [(&str, &str); 10] = [
    ("Screen", "vs_5_0"),
    ("Dither", "ps_5_0"),
    ("Aphelion", "ps_5_0"),
    ("Descent", "ps_5_0"),
    ("NightLine", "ps_5_0"),
    ("Medusa", "ps_5_0"),
    ("MedusaBellVs", "vs_5_0"),
    ("MedusaBellPs", "ps_5_0"),
    ("MedusaThreadVs", "vs_5_0"),
    ("MedusaThreadPs", "ps_5_0"),
];

fn main() {
    println!("cargo:rerun-if-changed=shaders");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
    let out = env::var("OUT_DIR").unwrap();
    let common = fs::read_to_string("shaders/Common.hlsl").unwrap();
    let jelly = fs::read_to_string("shaders/Jelly.hlsli").unwrap();
    std::thread::scope(|scope| {
        for (name, profile) in SHADERS {
            let (out, common, jelly) = (&out, &common, &jelly);
            scope.spawn(move || {
                let body = fs::read_to_string(format!("shaders/{name}.hlsl")).unwrap();
                let body = body.replace("#include \"Jelly.hlsli\"", jelly);
                let source = format!("{common}\n#line 1 \"{name}.hlsl\"\n{body}");
                let (code, kept) = (Path::new(out).join(format!("{name}.cso")), Path::new(out).join(format!("{name}.hlsl")));
                if !code.exists() || fs::read_to_string(&kept).ok().as_ref() != Some(&source) {
                    let began = std::time::Instant::now();
                    fs::write(code, compile(name, profile, &source)).unwrap();
                    fs::write(kept, &source).unwrap();
                    println!("{name}: {:?}", began.elapsed());
                }
            });
        }
    });
    let tile = Path::new(&out).join("BlueNoise.bin");
    if !tile.exists() {
        fs::write(tile, blue_noise()).unwrap();
    }

    let mut res = winresource::WindowsResource::new();
    res.set_manifest_file("assets/lowbit.manifest").set_icon("assets/lowbit.ico");
    res.compile().expect("resource compiler (Windows SDK) not found");
}

fn compile(name: &str, profile: &str, source: &str) -> Vec<u8> {
    let profile = format!("{profile}\0");
    let (mut code, mut errors): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
    let bytes =
        |b: &ID3DBlob| unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec() };
    let result = unsafe {
        D3DCompile(
            source.as_ptr() as _,
            source.len(),
            PCSTR::null(),
            None,
            None,
            windows::core::s!("Main"),
            PCSTR(profile.as_ptr()),
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    if result.is_err() {
        panic!("{name}: {}", errors.map(|e| String::from_utf8_lossy(&bytes(&e)).into_owned()).unwrap_or_default());
    }
    bytes(&code.unwrap())
}

/// Ulichney's void-and-cluster on a 64x64 torus.
fn blue_noise() -> Vec<u8> {
    const N: usize = 64;
    const COUNT: usize = N * N;
    let mut kernel = vec![0f32; COUNT];
    for (i, k) in kernel.iter_mut().enumerate() {
        let wrap = |v: usize| v.min(N - v) as f32;
        *k = (-(wrap(i % N).powi(2) + wrap(i / N).powi(2)) / (2.0 * 1.5f32.powi(2))).exp();
    }
    let splat = |energy: &mut [f32], at: usize, sign: f32| {
        for (i, e) in energy.iter_mut().enumerate() {
            let (dx, dy) = ((i % N + N - at % N) % N, (i / N + N - at / N) % N);
            *e += sign * kernel[dy * N + dx];
        }
    };
    let pick = |energy: &[f32], on: &[bool], want: bool| {
        let sign = if want { 1.0 } else { -1.0 };
        (0..COUNT).filter(|&i| on[i] == want).max_by(|&a, &b| (sign * energy[a]).total_cmp(&(sign * energy[b]))).unwrap()
    };
    let (mut on, mut energy, mut seed) = (vec![false; COUNT], vec![0f32; COUNT], 0x2545_F491u32);
    let initial = COUNT / 10;
    let mut placed = 0;
    while placed < initial {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let at = seed as usize % COUNT;
        if !on[at] {
            on[at] = true;
            splat(&mut energy, at, 1.0);
            placed += 1;
        }
    }
    loop {
        let cluster = pick(&energy, &on, true);
        on[cluster] = false;
        splat(&mut energy, cluster, -1.0);
        let void = pick(&energy, &on, false);
        on[void] = true;
        splat(&mut energy, void, 1.0);
        if void == cluster {
            break;
        }
    }
    let mut rank = vec![0usize; COUNT];
    let (mut fewer, mut remaining) = (on.clone(), energy.clone());
    for r in (0..initial).rev() {
        let at = pick(&remaining, &fewer, true);
        fewer[at] = false;
        splat(&mut remaining, at, -1.0);
        rank[at] = r;
    }
    for r in initial..COUNT {
        let at = pick(&energy, &on, false);
        on[at] = true;
        splat(&mut energy, at, 1.0);
        rank[at] = r;
    }
    rank.iter().map(|r| (r * 256 / COUNT) as u8).collect()
}
