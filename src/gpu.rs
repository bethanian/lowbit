//! Two passes, no vertex buffers: a tone pass at scene resolution, then a dither
//! pass that writes palette colours straight into a target one art pixel per texel.
use crate::scenes::{CUSTOM, Look, PALETTES};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*},
    },
    core::*,
};

macro_rules! blob {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $name))
    };
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct Constants {
    size: [f32; 2],
    art: [f32; 2],
    time: f32,
    aspect: f32,
    cursor: [f32; 2],
    kernel: f32,
    amount: f32,
    levels: f32,
    gain: f32,
    ramp: [[f32; 4]; 8],
    accent: [f32; 4],
}

pub struct Shot<'a> {
    pub scene: usize,
    pub look: &'a Look,
    pub custom: [u32; 3],
    pub time: f32,
    pub cursor: [f32; 2],
}

/// The low-resolution tone buffer behind one output.
pub struct Canvas {
    pub art: [u32; 2],
    pub size: [u32; 2],
    rtv: ID3D11RenderTargetView,
    srv: ID3D11ShaderResourceView,
}

pub struct Gpu {
    pub device: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    screen: ID3D11VertexShader,
    dither: ID3D11PixelShader,
    scenes: [ID3D11PixelShader; 4],
    bell: (ID3D11VertexShader, ID3D11PixelShader),
    thread: (ID3D11VertexShader, ID3D11PixelShader),
    additive: ID3D11BlendState,
    raster: ID3D11RasterizerState,
    constants: ID3D11Buffer,
    sampler: Option<ID3D11SamplerState>,
    noise: Option<ID3D11ShaderResourceView>,
}

fn channel(c: u32) -> [f32; 3] {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}

/// The palette's three anchors spread over `levels` steps.
pub fn ramp(ink: u32, mid: u32, paper: u32, levels: u32) -> [[f32; 4]; 8] {
    let (a, b, c) = (channel(ink), channel(mid), channel(paper));
    std::array::from_fn(|i| {
        let t = (i as f32 / (levels - 1) as f32).min(1.0) * 2.0;
        let mix = |k: usize| if t < 1.0 { a[k] + (b[k] - a[k]) * t } else { b[k] + (c[k] - b[k]) * (t - 1.0) };
        [mix(0), mix(1), mix(2), 1.0]
    })
}

pub fn colours(palette: usize, custom: [u32; 3]) -> [u32; 4] {
    if palette < CUSTOM {
        let p = &PALETTES[palette];
        return [p.ink, p.mid, p.paper, p.accent];
    }
    let mid = (0..3).fold(0, |m, k| {
        let s = 16 - 8 * k;
        m | ((custom[0] >> s & 255) * 11 + (custom[1] >> s & 255) * 9) / 20 << s
    });
    [custom[0], mid, custom[1], custom[2]]
}

impl Gpu {
    pub fn new() -> Result<Self> {
        unsafe {
            let (mut device, mut ctx) = (None, None);
            // One thread, one context: keep the driver from spawning its own workers.
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT
                | D3D11_CREATE_DEVICE_SINGLETHREADED
                | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
            for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                if D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    flags,
                    Some(&[D3D_FEATURE_LEVEL_11_0]),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut ctx),
                )
                .is_ok()
                {
                    break;
                }
            }
            let device: ID3D11Device = device.ok_or(Error::from(E_FAIL))?;
            let ctx = ctx.ok_or(Error::from(E_FAIL))?;
            let vs = |code: &[u8]| -> Result<ID3D11VertexShader> {
                let mut s = None;
                device.CreateVertexShader(code, None, Some(&mut s))?;
                Ok(s.unwrap())
            };
            let ps = |code: &[u8]| -> Result<ID3D11PixelShader> {
                let mut s = None;
                device.CreatePixelShader(code, None, Some(&mut s))?;
                Ok(s.unwrap())
            };

            let mut constants = None;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Constants>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut constants),
            )?;
            let mut sampler = None;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            let mut additive = None;
            let mut blend = D3D11_BLEND_DESC::default();
            blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_ONE,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ZERO,
                DestBlendAlpha: D3D11_BLEND_ONE,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: (D3D11_COLOR_WRITE_ENABLE_RED.0 | D3D11_COLOR_WRITE_ENABLE_GREEN.0) as u8,
            };
            device.CreateBlendState(&blend, Some(&mut additive))?;
            let mut raster = None;
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    ScissorEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut raster),
            )?;

            let noise = blob!("BlueNoise.bin");
            let mut tile = None;
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: 64,
                    Height: 64,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    ..Default::default()
                },
                Some(&D3D11_SUBRESOURCE_DATA { pSysMem: noise.as_ptr() as _, SysMemPitch: 64, SysMemSlicePitch: 0 }),
                Some(&mut tile),
            )?;
            let mut noise_view = None;
            device.CreateShaderResourceView(tile.as_ref().unwrap(), None, Some(&mut noise_view))?;

            let gpu = Self {
                screen: vs(blob!("Screen.cso"))?,
                dither: ps(blob!("Dither.cso"))?,
                scenes: [
                    ps(blob!("Aphelion.cso"))?,
                    ps(blob!("Descent.cso"))?,
                    ps(blob!("NightLine.cso"))?,
                    ps(blob!("Medusa.cso"))?,
                ],
                bell: (vs(blob!("MedusaBellVs.cso"))?, ps(blob!("MedusaBellPs.cso"))?),
                thread: (vs(blob!("MedusaThreadVs.cso"))?, ps(blob!("MedusaThreadPs.cso"))?),
                additive: additive.unwrap(),
                raster: raster.unwrap(),
                constants: constants.unwrap(),
                sampler,
                noise: noise_view,
                device,
                ctx,
            };
            gpu.restore();
            Ok(gpu)
        }
    }

    /// Binds the state every pass shares. Needed again after ClearState.
    pub fn restore(&self) {
        let constants = [Some(self.constants.clone())];
        unsafe {
            self.ctx.VSSetConstantBuffers(0, Some(&constants));
            self.ctx.PSSetConstantBuffers(0, Some(&constants));
            self.ctx.PSSetSamplers(0, Some(&[self.sampler.clone()]));
            self.ctx.PSSetShaderResources(1, Some(&[self.noise.clone()]));
            self.ctx.RSSetState(&self.raster);
        }
    }

    pub fn texture(&self, w: u32, h: u32, format: DXGI_FORMAT, bind: D3D11_BIND_FLAG) -> Result<ID3D11Texture2D> {
        let mut texture = None;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind.0 as u32,
            ..Default::default()
        };
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut texture))? };
        Ok(texture.unwrap())
    }

    pub fn target(&self, texture: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
        let mut view = None;
        unsafe { self.device.CreateRenderTargetView(texture, None, Some(&mut view))? };
        Ok(view.unwrap())
    }

    pub fn canvas(&self, art: [u32; 2], scale: f32) -> Result<Canvas> {
        let size = art.map(|v| ((v as f32 * scale).round() as u32).max(16));
        let bind = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        let texture = self.texture(size[0], size[1], DXGI_FORMAT_R8G8B8A8_UNORM, bind)?;
        let mut srv = None;
        unsafe { self.device.CreateShaderResourceView(&texture, None, Some(&mut srv))? };
        Ok(Canvas { art, size, rtv: self.target(&texture)?, srv: srv.unwrap() })
    }

    /// Draws one frame. `clip` is the visible part of the output in art pixels.
    pub fn draw(&self, canvas: &Canvas, out: &ID3D11RenderTargetView, shot: &Shot, clip: RECT) {
        let look = shot.look;
        let [ink, mid, paper, accent] = colours(look.palette, shot.custom);
        let accent = channel(accent);
        let constants = Constants {
            size: canvas.size.map(|v| v as f32),
            art: canvas.art.map(|v| v as f32),
            time: shot.time,
            aspect: canvas.art[0] as f32 / canvas.art[1] as f32,
            cursor: shot.cursor,
            kernel: look.kernel as f32,
            amount: look.amount,
            levels: look.levels as f32,
            gain: look.gain,
            ramp: ramp(ink, mid, paper, look.levels),
            accent: [accent[0], accent[1], accent[2], 1.0],
        };
        let sx = canvas.size[0] as f32 / canvas.art[0] as f32;
        let sy = canvas.size[1] as f32 / canvas.art[1] as f32;
        let scene_clip = RECT {
            left: ((clip.left as f32 * sx) as i32 - 8).max(0),
            top: ((clip.top as f32 * sy) as i32 - 8).max(0),
            right: (clip.right as f32 * sx) as i32 + 8,
            bottom: (clip.bottom as f32 * sy) as i32 + 8,
        };
        let c = &self.ctx;
        unsafe {
            c.UpdateSubresource(&self.constants, 0, None, &constants as *const _ as _, 0, 0);
            c.PSSetShaderResources(0, Some(&[None]));
            self.bind(&canvas.rtv, canvas.size, scene_clip);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.screen, None);
            c.PSSetShader(&self.scenes[shot.scene], None);
            c.Draw(3, 0);
            if shot.scene == 3 {
                c.OMSetBlendState(&self.additive, None, u32::MAX);
                c.VSSetShader(&self.bell.0, None);
                c.PSSetShader(&self.bell.1, None);
                c.DrawInstanced(96 * 28 * 6, 6, 0, 0);
                c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
                c.VSSetShader(&self.thread.0, None);
                c.PSSetShader(&self.thread.1, None);
                c.DrawInstanced(2 * 41, 72 * 6, 0, 0);
                c.OMSetBlendState(None, None, u32::MAX);
                c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                c.VSSetShader(&self.screen, None);
            }
            self.bind(out, canvas.art, clip);
            c.PSSetShaderResources(0, Some(&[Some(canvas.srv.clone())]));
            c.PSSetShader(&self.dither, None);
            c.Draw(3, 0);
        }
    }

    fn bind(&self, target: &ID3D11RenderTargetView, size: [u32; 2], clip: RECT) {
        let view = D3D11_VIEWPORT { Width: size[0] as f32, Height: size[1] as f32, MaxDepth: 1.0, ..Default::default() };
        unsafe {
            self.ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            self.ctx.RSSetViewports(Some(&[view]));
            self.ctx.RSSetScissorRects(Some(&[clip]));
        }
    }

    /// Copies a BGRA texture back to the CPU. Tooling only.
    pub fn read(&self, texture: &ID3D11Texture2D) -> Result<(u32, u32, Vec<u8>)> {
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            self.device.CreateTexture2D(&desc, None, Some(&mut staging))?;
            let staging = staging.unwrap();
            self.ctx.CopyResource(&staging, texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let mut bytes = Vec::with_capacity((desc.Width * desc.Height * 4) as usize);
            for y in 0..desc.Height {
                let row = (map.pData as *const u8).add((y * map.RowPitch) as usize);
                bytes.extend_from_slice(std::slice::from_raw_parts(row, desc.Width as usize * 4));
            }
            self.ctx.Unmap(&staging, 0);
            Ok((desc.Width, desc.Height, bytes))
        }
    }
}

/// GPU time of a bracketed span, polled without ever stalling.
pub struct Stopwatch {
    disjoint: ID3D11Query,
    start: ID3D11Query,
    end: ID3D11Query,
    waiting: bool,
}

impl Stopwatch {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        let query = |kind| {
            let mut q = None;
            unsafe { gpu.device.CreateQuery(&D3D11_QUERY_DESC { Query: kind, MiscFlags: 0 }, Some(&mut q))? };
            Ok::<_, Error>(q.unwrap())
        };
        Ok(Self {
            disjoint: query(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
            start: query(D3D11_QUERY_TIMESTAMP)?,
            end: query(D3D11_QUERY_TIMESTAMP)?,
            waiting: false,
        })
    }

    pub fn time(&mut self, gpu: &Gpu, work: impl FnOnce()) {
        if self.waiting {
            return work();
        }
        unsafe {
            gpu.ctx.Begin(&self.disjoint);
            gpu.ctx.End(&self.start);
            work();
            gpu.ctx.End(&self.end);
            gpu.ctx.End(&self.disjoint);
        }
        self.waiting = true;
    }

    /// Milliseconds, once the GPU has reported back.
    pub fn take(&mut self, gpu: &Gpu) -> Option<f32> {
        if !self.waiting {
            return None;
        }
        unsafe {
            // GetData reports S_FALSE as Ok, so a zero frequency means "not yet".
            let mut span = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
            let (mut a, mut b) = (0u64, 0u64);
            gpu.ctx.GetData(&self.disjoint, Some(&mut span as *mut _ as _), size_of_val(&span) as u32, 0).ok()?;
            if span.Frequency == 0 {
                return None;
            }
            gpu.ctx.GetData(&self.start, Some(&mut a as *mut _ as _), 8, 0).ok()?;
            gpu.ctx.GetData(&self.end, Some(&mut b as *mut _ as _), 8, 0).ok()?;
            self.waiting = false;
            (!span.Disjoint.as_bool() && b > a).then(|| ((b - a) as f64 / span.Frequency as f64 * 1000.0) as f32)
        }
    }
}
