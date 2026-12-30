//! The settings window: its own short-lived process, so closing it returns every byte.
//! It wears whatever palette the current piece is using.
use crate::{
    config::{Config, RATES},
    gpu::{Canvas, Gpu, Shot, colours},
    host,
    scenes::{CUSTOM, KERNELS, SCENES},
    startup,
};
use std::{cell::RefCell, time::Instant};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D11::*,
            DirectWrite::*,
            Dwm::*,
            Dxgi::Common::*,
            Dxgi::*,
        },
        System::LibraryLoader::*,
        UI::{Controls::Dialogs::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};

const CLASS: PCWSTR = w!("lowbit.studio");
const WIDTH: f32 = 1200.0;
const HEIGHT: f32 = 648.0;
const STAGE: f32 = 840.0;
const LEFT: f32 = STAGE + 32.0;
const RIGHT: f32 = WIDTH - 32.0;

/// Frame rate, tone scale and art pixel. Lavish dithers at native resolution over a half-size tone buffer.
const PRESETS: [(&str, u32, f32, u32); 3] = [("Quiet", 15, 0.5, 3), ("Balanced", 30, 1.0, 2), ("Lavish", 60, 0.5, 1)];

#[derive(Default)]
struct Input {
    at: [f32; 2],
    down: bool,
    pressed: bool,
    released: bool,
    key: u16,
}

thread_local! {
    static INPUT: RefCell<Input> = RefCell::new(Input::default());
}

extern "system" fn proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
        let at = [(l.0 & 0xFFFF) as i16 as f32 / scale, (l.0 >> 16 & 0xFFFF) as i16 as f32 / scale];
        INPUT.with_borrow_mut(|i| match message {
            WM_MOUSEMOVE => i.at = at,
            WM_LBUTTONDOWN => {
                (i.at, i.down, i.pressed) = (at, true, true);
                _ = SetCapture(hwnd);
            }
            WM_LBUTTONUP => (i.at, i.down, i.released) = (at, false, true),
            WM_KEYDOWN => i.key = w.0 as u16,
            _ => {}
        });
        match message {
            WM_LBUTTONUP => _ = ReleaseCapture(),
            WM_DESTROY => PostQuitMessage(0),
            WM_ERASEBKGND => return LRESULT(1),
            WM_DPICHANGED => {
                let r = &*(l.0 as *const RECT);
                _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            _ => return DefWindowProcW(hwnd, message, w, l),
        }
        LRESULT(0)
    }
}

fn colour(c: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: (c >> 16 & 255) as f32 / 255.0, g: (c >> 8 & 255) as f32 / 255.0, b: (c & 255) as f32 / 255.0, a }
}

fn area(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

/// A live view: the same two passes as the desktop, into a bitmap Direct2D can place.
struct View {
    canvas: Canvas,
    target: ID3D11RenderTargetView,
    bitmap: ID2D1Bitmap1,
}

impl View {
    fn new(gpu: &Gpu, d2d: &ID2D1DeviceContext, w: f32, h: f32, pixel: u32) -> Result<Self> {
        let art = [(w as u32).div_ceil(pixel), (h as u32).div_ceil(pixel)];
        let texture =
            gpu.texture(art[0], art[1], DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE)?;
        let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE };
        let properties = D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let bitmap = unsafe { d2d.CreateBitmapFromDxgiSurface(&texture.cast::<IDXGISurface>()?, Some(&properties))? };
        Ok(Self { canvas: gpu.canvas(art, 1.0)?, target: gpu.target(&texture)?, bitmap })
    }

    fn draw(&self, gpu: &Gpu, config: &Config, scene: usize, time: f32, cursor: [f32; 2]) {
        let [w, h] = self.canvas.art.map(|v| v as i32);
        let shot = Shot { scene, look: &config.looks[scene], custom: config.custom, time, cursor };
        gpu.draw(&self.canvas, &self.target, &shot, RECT { left: 0, top: 0, right: w, bottom: h });
    }
}

struct Ui {
    d2d: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
    text: IDWriteTextFormat,
    title: IDWriteTextFormat,
    ramp: Option<ID2D1Bitmap1>,
    theme: [u32; 4],
    input: Input,
    held: u32,
    next: u32,
    hand: bool,
}

impl Ui {
    fn fill(&self, r: D2D_RECT_F, c: u32, a: f32) {
        unsafe {
            self.brush.SetColor(&colour(c, a));
            self.d2d.FillRectangle(&r, &self.brush);
        }
    }

    fn write(&self, s: &str, r: D2D_RECT_F, c: u32, a: f32, align: DWRITE_TEXT_ALIGNMENT) {
        let s: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            _ = self.text.SetTextAlignment(align);
            self.brush.SetColor(&colour(c, a));
            self.d2d.DrawText(&s, &self.text, &r, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    fn over(&self, r: &D2D_RECT_F) -> bool {
        let [x, y] = self.input.at;
        x >= r.left && x < r.right && y >= r.top && y < r.bottom
    }

    /// Returns (hot, clicked). A click must start and end on the same thing.
    fn press(&mut self, r: D2D_RECT_F) -> (bool, bool) {
        self.next += 1;
        let hot = self.over(&r) && (self.held == 0 || self.held == self.next);
        if hot && self.input.pressed {
            self.held = self.next;
        }
        self.hand |= hot;
        (hot, hot && self.input.released && self.held == self.next)
    }

    fn slider(&mut self, y: f32, label: &str, shown: &str, value: f32) -> Option<f32> {
        let [_, mid, paper, accent] = self.theme;
        let (x, w) = (LEFT + 86.0, RIGHT - LEFT - 86.0 - 52.0);
        let (hot, _) = self.press(area(x - 8.0, y, w + 16.0, 30.0));
        let grabbed = self.held == self.next && self.input.down;
        let bright = if hot || grabbed { 1.0 } else { 0.72 };
        self.write(label, area(LEFT, y, 90.0, 30.0), paper, bright, DWRITE_TEXT_ALIGNMENT_LEADING);
        self.write(shown, area(RIGHT - 60.0, y, 60.0, 30.0), paper, bright, DWRITE_TEXT_ALIGNMENT_TRAILING);
        let at = (value.clamp(0.0, 1.0) * w / 2.0).round() * 2.0;
        self.fill(area(x, y + 15.0, w, 1.0), mid, 0.7);
        if let Some(ramp) = &self.ramp {
            let source = area(0.0, 0.0, at / 2.0, 5.0);
            unsafe {
                self.d2d.DrawBitmap(
                    ramp,
                    Some(&area(x, y + 10.0, at, 10.0)),
                    1.0,
                    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    Some(&source),
                    None,
                );
            }
        }
        self.fill(area(x + at - 1.0, y + 7.0, 3.0, 16.0), accent, 1.0);
        grabbed.then(|| ((self.input.at[0] - x) / w).clamp(0.0, 1.0))
    }

    /// A line of words; the chosen one is underlined in the accent.
    fn choices(&mut self, y: f32, left: f32, options: &[&str], chosen: Option<usize>) -> Option<usize> {
        let [_, _, paper, accent] = self.theme;
        let step = (RIGHT - left) / options.len() as f32;
        let mut pick = None;
        for (i, option) in options.iter().enumerate() {
            let r = area(left + step * i as f32, y, step, 28.0);
            let (hot, clicked) = self.press(r);
            let on = chosen == Some(i);
            self.write(
                option,
                r,
                paper,
                if on {
                    1.0
                } else if hot {
                    0.9
                } else {
                    0.55
                },
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
            if on {
                self.fill(area(r.left, y + 24.0, 18.0, 2.0), accent, 1.0);
            }
            if clicked {
                pick = Some(i);
            }
        }
        pick
    }

    fn toggle(&mut self, y: f32, label: &str, on: bool) -> bool {
        let [_, _, paper, accent] = self.theme;
        let r = area(LEFT, y, RIGHT - LEFT, 26.0);
        let (hot, clicked) = self.press(r);
        self.write(label, r, paper, if hot { 1.0 } else { 0.72 }, DWRITE_TEXT_ALIGNMENT_LEADING);
        self.fill(area(RIGHT - 14.0, y + 6.0, 14.0, 14.0), paper, if on { 1.0 } else { 0.28 });
        self.fill(area(RIGHT - 12.0, y + 8.0, 10.0, 10.0), self.theme[0], 1.0);
        if on {
            self.fill(area(RIGHT - 10.0, y + 10.0, 6.0, 6.0), accent, 1.0);
        }
        clicked
    }

    /// The slider fill: an actual Bayer ramp from nothing to full, in the current paper colour.
    fn retint(&mut self) -> Result<()> {
        const BAYER: [[u32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
        const W: u32 = 128;
        let paper = self.theme[2] | 0xFF00_0000;
        let pixels: Vec<u32> = (0..5 * W)
            .map(|i| if (i % W) * 20 / W + 1 > BAYER[(i / W % 4) as usize][(i % 4) as usize] { paper } else { 0 })
            .collect();
        let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        let properties = D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let size = D2D_SIZE_U { width: W, height: 5 };
        self.ramp = Some(unsafe { self.d2d.CreateBitmap(size, Some(pixels.as_ptr() as _), W * 4, &properties)? });
        Ok(())
    }
}

/// The system colour picker. Colours are 0xRRGGBB here and 0xBBGGRR there.
fn choose(owner: HWND, from: u32) -> Option<u32> {
    let flip = |c: u32| (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF;
    let mut shelf = [COLORREF(0xFFFFFF); 16];
    let mut request = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: COLORREF(flip(from)),
        lpCustColors: shelf.as_mut_ptr(),
        Flags: CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    unsafe { ChooseColorW(&mut request).as_bool().then(|| flip(request.rgbResult.0)) }
}

struct Studio {
    window: HWND,
    config: Config,
    startup: bool,
    recolour: Option<usize>,
}

impl Studio {
    /// Draws and handles every control. Returns false when the user asked to quit lowbit.
    fn panel(&mut self, ui: &mut Ui) -> bool {
        let [_, _, paper, accent] = ui.theme;
        let scene = self.config.scene;
        let mut keep = true;

        unsafe {
            ui.brush.SetColor(&colour(paper, 1.0));
            let word: Vec<u16> = "lowbit".encode_utf16().collect();
            let r = area(LEFT, 18.0, 200.0, 40.0);
            ui.d2d.DrawText(&word, &ui.title, &r, &ui.brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
        ui.fill(area(LEFT + 87.0, 46.0, 5.0, 5.0), accent, 1.0);
        for (i, label) in [if self.config.paused { "Resume" } else { "Pause" }, "Quit"].iter().enumerate() {
            let r = area(RIGHT - 104.0 + 60.0 * i as f32, 26.0, 60.0 - 16.0 * i as f32, 28.0);
            let (hot, clicked) = ui.press(r);
            ui.write(label, r, paper, if hot { 1.0 } else { 0.55 }, DWRITE_TEXT_ALIGNMENT_TRAILING);
            if clicked && i == 0 {
                self.config.paused = !self.config.paused;
            }
            keep &= !(clicked && i == 1);
        }

        // Palettes: each swatch is its own three tones with the accent let in.
        let look = &mut self.config.looks[scene];
        let mut y = 74.0;
        let step = (RIGHT - LEFT + 6.0) / (CUSTOM + 1) as f32;
        for i in 0..=CUSTOM {
            let c = colours(i, self.config.custom);
            let (x, side) = (LEFT + step * i as f32, step - 6.0);
            let (hot, clicked) = ui.press(area(x, y, step, side + 10.0));
            ui.fill(area(x, y, side, side), paper, if hot { 0.6 } else { 0.25 });
            let (x0, y0, s) = (x + 1.0, y + 1.0, side - 2.0);
            ui.fill(area(x0, y0, s, s), c[0], 1.0);
            ui.fill(area(x0, y0 + s * 0.4, s, s * 0.6), c[1], 1.0);
            ui.fill(area(x0, y0 + s * 0.7, s, s * 0.3), c[2], 1.0);
            ui.fill(area(x0 + s * 0.6, y0 + s * 0.12, s * 0.26, s * 0.26), c[3], 1.0);
            if look.palette == i {
                ui.fill(area(x, y + side + 5.0, side, 2.0), accent, 1.0);
            }
            if clicked {
                look.palette = i;
            }
        }
        y += step + 8.0;
        if look.palette == CUSTOM {
            let width = (RIGHT - LEFT) / 3.0;
            for (i, name) in ["Ink", "Paper", "Accent"].iter().enumerate() {
                let r = area(LEFT + width * i as f32, y, width, 26.0);
                let (hot, clicked) = ui.press(r);
                ui.fill(area(r.left, y + 6.0, 14.0, 14.0), paper, if hot { 1.0 } else { 0.4 });
                ui.fill(area(r.left + 1.0, y + 7.0, 12.0, 12.0), self.config.custom[i], 1.0);
                ui.write(
                    name,
                    area(r.left + 22.0, y, width, 26.0),
                    paper,
                    if hot { 1.0 } else { 0.72 },
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                if clicked {
                    self.recolour = Some(i);
                }
            }
        } else {
            let name = crate::scenes::PALETTES[look.palette].name;
            ui.write(name, area(LEFT, y, 200.0, 26.0), paper, 0.72, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
        y += 36.0;

        for row in 0..2 {
            let chosen = (look.kernel / 3 == row).then_some(look.kernel % 3);
            if let Some(i) = ui.choices(y, LEFT, &KERNELS[row * 3..row * 3 + 3], chosen) {
                look.kernel = row * 3 + i;
            }
            y += 30.0;
        }
        y += 8.0;

        let percent = |v: f32| format!("{:.0}%", v * 100.0);
        if let Some(v) = ui.slider(y, "Pixel", &format!("{} px", look.pixel), (look.pixel - 1) as f32 / 9.0) {
            look.pixel = 1 + (v * 9.0).round() as u32;
        }
        if let Some(v) = ui.slider(y + 30.0, "Tones", &look.levels.to_string(), (look.levels - 2) as f32 / 4.0) {
            look.levels = 2 + (v * 4.0).round() as u32;
        }
        if let Some(v) = ui.slider(y + 60.0, "Dither", &percent(look.amount), look.amount) {
            look.amount = (v * 50.0).round() / 50.0;
        }
        if let Some(v) = ui.slider(y + 90.0, "Exposure", &percent(look.gain), (look.gain - 0.4) / 1.6) {
            look.gain = ((0.4 + v * 1.6) * 20.0).round() / 20.0;
        }
        if let Some(v) = ui.slider(y + 120.0, "Speed", &percent(look.speed), look.speed / 3.0) {
            look.speed = (v * 30.0).round() / 10.0;
        }
        if let Some(v) = ui.slider(y + 150.0, "Cursor", &percent(self.config.cursor), self.config.cursor) {
            self.config.cursor = (v * 20.0).round() / 20.0;
        }
        y += 194.0;

        let preset =
            PRESETS.iter().position(|p| (p.1, p.2, p.3) == (self.config.fps, self.config.scale, self.config.looks[scene].pixel));
        if let Some(i) = ui.choices(y, LEFT, &PRESETS.map(|p| p.0), preset) {
            self.config.fps = PRESETS[i].1;
            self.config.scale = PRESETS[i].2;
            self.config.looks.iter_mut().for_each(|l| l.pixel = PRESETS[i].3);
        }
        y += 34.0;
        ui.write("Frames", area(LEFT, y, 80.0, 28.0), paper, 0.72, DWRITE_TEXT_ALIGNMENT_LEADING);
        let rate = RATES.iter().position(|r| *r == self.config.fps);
        if let Some(i) = ui.choices(y, LEFT + 86.0, &["15", "24", "30", "60"], rate) {
            self.config.fps = RATES[i];
        }
        y += 30.0;
        if let Some(v) = ui.slider(y, "Detail", &percent(self.config.scale), (self.config.scale - 0.4) / 0.6) {
            self.config.scale = ((0.4 + v * 0.6) * 20.0).round() / 20.0;
        }
        y += 38.0;
        if ui.toggle(y, "Rest in battery saver", self.config.battery) {
            self.config.battery = !self.config.battery;
        }
        if ui.toggle(y + 26.0, "Start with Windows", self.startup) {
            self.startup = !self.startup;
            startup::set(self.startup);
        }
        let r = area(LEFT, y + 56.0, RIGHT - LEFT, 26.0);
        let look = &mut self.config.looks[scene];
        if *look != SCENES[scene].look {
            let (hot, clicked) = ui.press(r);
            ui.write(
                &format!("Reset {}", SCENES[scene].name),
                r,
                paper,
                if hot { 1.0 } else { 0.55 },
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
            if clicked {
                *look = SCENES[scene].look;
            }
        }
        keep
    }

    fn film(&mut self, ui: &mut Ui, thumbs: &[View]) {
        let [ink, _, paper, accent] = ui.theme;
        let (w, h, y) = (STAGE / 4.0, STAGE / 4.0 * 9.0 / 16.0, STAGE * 9.0 / 16.0 + 2.0);
        for (i, thumb) in thumbs.iter().enumerate() {
            let x = w * i as f32;
            let r = area(x, y, w - if i < 3 { 2.0 } else { 0.0 }, h);
            let (hot, clicked) = ui.press(area(x, y, w, HEIGHT - y));
            let on = i == self.config.scene;
            unsafe {
                ui.d2d.DrawBitmap(&thumb.bitmap, Some(&r), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
            }
            if !on && !hot {
                ui.fill(r, ink, 0.45);
            }
            ui.write(
                SCENES[i].name,
                area(x + 14.0, y + h + 8.0, w, 28.0),
                paper,
                if on || hot { 1.0 } else { 0.55 },
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
            if on {
                ui.fill(area(x + 14.0, y + h + 33.0, 18.0, 2.0), accent, 1.0);
            }
            if clicked {
                self.config.scene = i;
            }
        }
    }
}

/// Opens the window, or raises the one already open. `capture` saves one frame and leaves.
pub fn run(capture: Option<&str>) -> Result<()> {
    unsafe {
        if capture.is_none()
            && let Ok(open) = FindWindowW(CLASS, None)
        {
            _ = ShowWindow(open, SW_RESTORE);
            _ = SetForegroundWindow(open);
            return Ok(());
        }
        let module: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            lpszClassName: CLASS,
            hIcon: LoadIconW(Some(module), PCWSTR(1 as _))?,
            ..Default::default()
        });
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("lowbit"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            100,
            100,
            None,
            None,
            Some(module),
            None,
        )?;
        let size = |window| {
            let dpi = GetDpiForWindow(window);
            let scale = dpi as f32 / 96.0;
            let mut r = RECT { left: 0, top: 0, right: (WIDTH * scale) as i32, bottom: (HEIGHT * scale) as i32 };
            _ = AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), dpi);
            _ = SetWindowPos(window, None, 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            scale
        };
        let mut scale = size(window);
        let dark = 1i32;
        _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);

        let gpu = Gpu::new()?;
        let dxgi: IDXGIDevice = gpu.device.cast()?;
        let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
        let d2d = D2D1CreateFactory::<ID2D1Factory1>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?
            .CreateDevice(&dxgi)?
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let font = |size: f32, weight| -> Result<IDWriteTextFormat> {
            let f = write.CreateTextFormat(
                w!("Bahnschrift"),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            Ok(f)
        };
        let brush = d2d.CreateSolidColorBrush(&colour(0, 1.0), None)?;
        let mut ui = Ui {
            text: font(14.0, DWRITE_FONT_WEIGHT_NORMAL)?,
            title: font(30.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
            brush,
            ramp: None,
            theme: [1; 4],
            input: Input::default(),
            held: 0,
            next: 0,
            hand: false,
            d2d,
        };

        let mut studio = Studio { window, config: Config::load(), startup: startup::enabled(), recolour: None };
        let mut saved = studio.config.clone();
        let (mut clock, mut last, mut changed) = (47.0f32, Instant::now(), Instant::now());
        let mut chain: Option<(IDXGISwapChain1, ID2D1Bitmap1, [i32; 2])> = None;
        let (mut stage, mut thumbs): (Option<(View, u32)>, Vec<View>) = (None, Vec::new());
        let mut count = 0usize;
        if capture.is_none() {
            _ = ShowWindow(window, SW_SHOW);
            _ = SetForegroundWindow(window);
        }

        loop {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    if studio.config != saved {
                        studio.config.save();
                        tell(host::RELOAD);
                    }
                    return Ok(());
                }
                _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            if IsIconic(window).as_bool() {
                _ = WaitMessage();
                last = Instant::now();
                continue;
            }

            let mut client = RECT::default();
            GetClientRect(window, &mut client)?;
            let extent = [client.right.max(1), client.bottom.max(1)];
            if chain.as_ref().is_none_or(|c| c.2 != extent) {
                scale = GetDpiForWindow(window) as f32 / 96.0;
                ui.d2d.SetTarget(None);
                drop(chain.take());
                stage = None;
                let desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: extent[0] as u32,
                    Height: extent[1] as u32,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    ..Default::default()
                };
                // A window keeps one swapchain at a time: make sure the last one is really gone.
                gpu.ctx.ClearState();
                gpu.ctx.Flush();
                gpu.restore();
                let swap = factory.CreateSwapChainForHwnd(&gpu.device, window, &desc, None, None)?;
                let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE };
                let properties = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: format,
                    dpiX: 96.0 * scale,
                    dpiY: 96.0 * scale,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    ..Default::default()
                };
                let bitmap = ui.d2d.CreateBitmapFromDxgiSurface(&swap.GetBuffer::<IDXGISurface>(0)?, Some(&properties))?;
                ui.d2d.SetDpi(96.0 * scale, 96.0 * scale);
                chain = Some((swap, bitmap, extent));
                thumbs = (0..4)
                    .map(|_| {
                        View::new(
                            &gpu,
                            &ui.d2d,
                            STAGE / 4.0 * scale,
                            STAGE / 4.0 * 9.0 / 16.0 * scale,
                            (scale.round() as u32).max(1),
                        )
                    })
                    .collect::<Result<_>>()?;
                count = 0;
            }

            let scene = studio.config.scene;
            INPUT.with_borrow_mut(|i| {
                ui.input = Input { ..*i };
                (i.pressed, i.released, i.key) = (false, false, 0);
            });
            (ui.next, ui.hand) = (0, false);
            match VIRTUAL_KEY(ui.input.key) {
                VK_ESCAPE => _ = DestroyWindow(window),
                VK_LEFT => studio.config.scene = (scene + 3) % 4,
                VK_RIGHT => studio.config.scene = (scene + 1) % 4,
                VK_SPACE => studio.config.paused = !studio.config.paused,
                _ => {}
            }

            let look = studio.config.looks[studio.config.scene];
            // The stage is about half a desktop wide, so half the pixel keeps the picture's grain.
            let pixel = ((look.pixel as f32 * 0.5 * scale).round() as u32).max(1);
            if stage.as_ref().is_none_or(|s| s.1 != pixel) {
                stage = Some((View::new(&gpu, &ui.d2d, STAGE * scale, STAGE * 9.0 / 16.0 * scale, pixel)?, pixel));
            }
            let dt = last.elapsed().as_secs_f32().min(0.2);
            last = Instant::now();
            if !studio.config.paused {
                clock += dt * look.speed;
            }
            let view = &stage.as_ref().unwrap().0;
            let [mx, my] = ui.input.at;
            let cursor = if mx < STAGE && my < STAGE * 9.0 / 16.0 {
                [mx / STAGE * 2.0 - 1.0, 1.0 - my / (STAGE * 9.0 / 16.0) * 2.0].map(|v| v * studio.config.cursor)
            } else {
                [0.0; 2]
            };
            gpu.restore();
            view.draw(&gpu, &studio.config, studio.config.scene, clock, cursor);
            // One thumbnail a frame is plenty.
            for i in 0..4 {
                if count < 1 || count % 4 == i {
                    thumbs[i].draw(&gpu, &studio.config, i, clock, [0.0; 2]);
                }
            }

            let theme = colours(look.palette, studio.config.custom);
            if theme != ui.theme {
                ui.theme = theme;
                ui.retint()?;
                let ink = COLORREF((theme[0] & 0xFF) << 16 | theme[0] & 0xFF00 | theme[0] >> 16);
                for attribute in [DWMWA_CAPTION_COLOR, DWMWA_BORDER_COLOR, DWMWA_TEXT_COLOR] {
                    _ = DwmSetWindowAttribute(window, attribute, &ink as *const _ as _, 4);
                }
            }

            let (swap, back, _) = chain.as_ref().unwrap();
            ui.d2d.SetTarget(back);
            ui.d2d.BeginDraw();
            ui.d2d.Clear(Some(&colour(theme[0], 1.0)));
            let r = area(0.0, 0.0, STAGE, STAGE * 9.0 / 16.0);
            ui.d2d.DrawBitmap(&view.bitmap, Some(&r), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
            studio.film(&mut ui, &thumbs);
            let keep = studio.panel(&mut ui);
            ui.d2d.EndDraw(None, None)?;
            ui.d2d.SetTarget(None);
            if let Some(path) = capture
                && count == 8
            {
                return crate::tools::save(&gpu, &swap.GetBuffer(0)?, path);
            }
            swap.Present(0, DXGI_PRESENT(0)).ok()?;
            count += 1;
            if ui.input.released {
                ui.held = 0;
            }
            SetCursor(Some(LoadCursorW(None, if ui.hand { IDC_HAND } else { IDC_ARROW })?));

            if !keep {
                studio.config.save();
                tell(WM_CLOSE);
                return Ok(());
            }
            if let Some(i) = studio.recolour.take()
                && let Some(c) = choose(studio.window, studio.config.custom[i])
            {
                studio.config.custom[i] = c;
            }
            // Settings land on the desktop as you drag, a few times a second.
            if capture.is_none() && studio.config != saved && changed.elapsed().as_millis() > 90 {
                studio.config.save();
                tell(host::RELOAD);
                saved = studio.config.clone();
                changed = Instant::now();
            }
            let rest = if GetForegroundWindow() == window { 33 } else { 100 };
            let rest = rest - (last.elapsed().as_millis() as u32).min(rest - 1);
            MsgWaitForMultipleObjectsEx(None, rest, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}

fn tell(message: u32) {
    if let Some(host) = host::find() {
        unsafe { _ = PostMessageW(Some(host), message, WPARAM(0), LPARAM(0)) };
    }
}
