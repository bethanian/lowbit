//! The resident process: one thread, one device, one tray icon. It sleeps in the
//! kernel between frames and does not wake at all while nothing of it can be seen.
use crate::{
    config::Config,
    desktop,
    gpu::{Canvas, Gpu, Shot, Stopwatch},
    scenes::SCENES,
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct2D::Common::*, Direct3D11::*, DirectComposition::*, Dxgi::Common::*, Dxgi::*},
        System::{LibraryLoader::*, Power::*, RemoteDesktop::*, Threading::*},
        UI::{Accessibility::*, Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};
use windows_numerics::Matrix3x2;

pub const HOST: PCWSTR = w!("lowbit.host");
pub const RELOAD: u32 = WM_APP + 1;
/// Replies `frames << 1 | running`, so a benchmark can check what it is measuring.
pub const STATUS: u32 = WM_APP + 2;
/// GUID_CONSOLE_DISPLAY_STATE
const DISPLAY_STATE: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
const TRAY: u32 = WM_APP + 3;
const CHECK: usize = 1;
const PAUSE: usize = 100;
const STUDIO: usize = 101;
const QUIT: usize = 102;

#[derive(Clone, Copy, PartialEq)]
enum Event {
    Check,
    Reload,
    Rebuild,
    Locked(bool),
    Display(bool),
    Power,
    Menu,
    Studio,
    Quit,
}

thread_local! {
    // The window procedure only takes notes; the loop acts on them. Nothing re-enters.
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}
static STATE: AtomicU32 = AtomicU32::new(0);
static TASKBAR: AtomicU32 = AtomicU32::new(0);

fn note(event: Event) {
    EVENTS.with_borrow_mut(|q| {
        if !q.contains(&event) {
            q.push_back(event)
        }
    });
}

extern "system" fn controller(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_TIMER => note(Event::Check),
        RELOAD => note(Event::Reload),
        STATUS => return LRESULT(STATE.load(Relaxed) as isize),
        TRAY => match l.0 as u32 {
            WM_LBUTTONUP => note(Event::Studio),
            WM_RBUTTONUP => note(Event::Menu),
            _ => {}
        },
        WM_DISPLAYCHANGE | WM_DPICHANGED => note(Event::Rebuild),
        WM_WTSSESSION_CHANGE => match w.0 as u32 {
            WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT => note(Event::Locked(true)),
            WTS_SESSION_UNLOCK | WTS_CONSOLE_CONNECT => note(Event::Locked(false)),
            _ => {}
        },
        WM_POWERBROADCAST => {
            if w.0 as u32 == PBT_POWERSETTINGCHANGE {
                let setting = unsafe { &*(l.0 as *const POWERBROADCAST_SETTING) };
                note(Event::Display(setting.Data[0] != 0));
            } else {
                note(Event::Power);
            }
            return LRESULT(1);
        }
        WM_CLOSE | WM_ENDSESSION => note(Event::Quit),
        m if m == TASKBAR.load(Relaxed) && m != 0 => note(Event::Rebuild),
        _ => return unsafe { DefWindowProcW(hwnd, message, w, l) },
    }
    LRESULT(0)
}

extern "system" fn surface(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        // Explorer took us down with it. TaskbarCreated normally follows; this is the backstop.
        WM_DESTROY => {
            note(Event::Check);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, w, l) },
    }
}

extern "system" fn shifted(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    note(Event::Check);
}

/// One monitor. The swapchain holds art pixels; DWM enlarges it with a nearest-neighbour
/// transform while composing the desktop, which it was going to do anyway.
struct Surface {
    hwnd: HWND,
    rect: RECT,
    pixel: u32,
    swap: IDXGISwapChain1,
    target: ID3D11RenderTargetView,
    canvas: Canvas,
    clip: Option<RECT>,
    _tree: (IDCompositionTarget, IDCompositionVisual),
}

impl Surface {
    fn new(gpu: &Gpu, composer: &IDCompositionDevice, slot: &desktop::Slot, rect: RECT, pixel: u32, scale: f32) -> Result<Self> {
        unsafe {
            let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
            let mut at = [POINT { x: rect.left, y: rect.top }];
            windows::Win32::Graphics::Gdi::MapWindowPoints(None, Some(slot.parent), &mut at);
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
                w!("lowbit.surface"),
                w!("lowbit"),
                WS_CHILD | WS_DISABLED,
                at[0].x,
                at[0].y,
                w,
                h,
                Some(slot.parent),
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?;
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            let art = [(w as u32).div_ceil(pixel), (h as u32).div_ceil(pixel)];
            let factory: IDXGIFactory2 = gpu.device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: art[0],
                Height: art[1],
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForComposition(&gpu.device, &desc, None)?;
            let target = gpu.target(&swap.GetBuffer(0)?)?;
            let tree = composer.CreateTargetForHwnd(hwnd, true)?;
            let visual = composer.CreateVisual()?;
            visual.SetContent(&swap)?;
            visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR)?;
            visual.SetTransform2(&Matrix3x2 { M11: pixel as f32, M22: pixel as f32, ..Default::default() })?;
            visual.SetClip2(&D2D_RECT_F { left: 0.0, top: 0.0, right: art[0] as f32, bottom: art[1] as f32 })?;
            tree.SetRoot(&visual)?;
            composer.Commit()?;
            Ok(Self { hwnd, rect, pixel, swap, target, canvas: gpu.canvas(art, scale)?, clip: None, _tree: (tree, visual) })
        }
    }

    fn show(&self, slot: &desktop::Slot) {
        let after = slot.above.unwrap_or(HWND_TOP);
        unsafe {
            _ = SetWindowPos(self.hwnd, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe { _ = DestroyWindow(self.hwnd) };
    }
}

struct Host {
    config: Config,
    controller: HWND,
    surfaces: Vec<Surface>,
    composer: IDCompositionDevice,
    watch: Stopwatch,
    gpu: Gpu,
    clock: [f64; 4],
    cursor: [f32; 2],
    last: Instant,
    frames: u32,
    /// Adaptive multiplier on the tone buffer, driven by measured GPU time.
    relief: f32,
    locked: bool,
    dark: bool,
    saving: bool,
    /// Benchmarks only: carry on while covered.
    awake: bool,
}

impl Host {
    fn scale(&self) -> f32 {
        (self.config.scale * self.relief).max(0.3)
    }

    fn build(&mut self) {
        self.surfaces.clear();
        let Some(slot) = desktop::slot() else { return };
        let pixel = self.config.looks[self.config.scene].pixel;
        for rect in desktop::monitors() {
            if let Ok(s) = Surface::new(&self.gpu, &self.composer, &slot, rect, pixel, self.scale()) {
                self.surfaces.push(s);
            }
        }
        self.still();
        self.surfaces.iter().for_each(|s| s.show(&slot));
    }

    /// Draws one whole frame even if covered or paused, so a reveal never shows a gap.
    fn still(&mut self) {
        self.uncover();
        self.last = Instant::now();
        self.frame();
        self.check();
    }

    fn uncover(&mut self) {
        for s in &mut self.surfaces {
            s.clip = Some(RECT { left: 0, top: 0, right: s.canvas.art[0] as i32, bottom: s.canvas.art[1] as i32 });
        }
    }

    /// Works out what can be seen, and repairs the surfaces if Explorer dropped them.
    fn check(&mut self) {
        let gone = self.surfaces.is_empty() || self.surfaces.iter().any(|s| unsafe { !IsWindow(Some(s.hwnd)).as_bool() });
        if gone && unsafe { FindWindowW(w!("Progman"), None).is_ok() } {
            self.surfaces.clear();
            return note(Event::Rebuild);
        }
        if self.awake {
            return self.uncover();
        }
        let monitors: Vec<RECT> = self.surfaces.iter().map(|s| s.rect).collect();
        for (s, seen) in self.surfaces.iter_mut().zip(desktop::visible(&monitors)) {
            let p = s.pixel as i32;
            s.clip = seen.map(|r| RECT {
                left: (r.left - s.rect.left) / p,
                top: (r.top - s.rect.top) / p,
                right: ((r.right - s.rect.left + p - 1) / p).min(s.canvas.art[0] as i32),
                bottom: ((r.bottom - s.rect.top + p - 1) / p).min(s.canvas.art[1] as i32),
            });
        }
    }

    fn asleep(&self) -> bool {
        self.locked || self.dark
    }

    fn running(&self) -> bool {
        !self.asleep() && !self.saving && !self.config.paused && self.surfaces.iter().any(|s| s.clip.is_some())
    }

    fn frame(&mut self) {
        let look = self.config.looks[self.config.scene];
        let dt = self.last.elapsed().as_secs_f64().min(0.25);
        self.last = Instant::now();
        let clock = &mut self.clock[self.config.scene];
        // Ten hours keeps f32 time precise to about 2 ms; then the piece begins again.
        *clock = (*clock + dt * look.speed as f64) % 36_000.0;
        let time = *clock as f32;

        if let Some(ms) = self.watch.take(&self.gpu) {
            self.adapt(ms);
        }
        let ease = 1.0 - (-dt as f32 * 2.5).exp();
        let mut at = POINT::default();
        if self.config.cursor > 0.0 {
            unsafe { _ = GetCursorPos(&mut at) };
        }
        let sampled = self.frames % 32 == 0;
        for i in 0..self.surfaces.len() {
            let s = &self.surfaces[i];
            let Some(clip) = s.clip else { continue };
            if i == 0 {
                let place = |v: i32, a: i32, b: i32| ((v - a) as f32 / (b - a) as f32 * 2.0 - 1.0).clamp(-1.0, 1.0);
                let aim = [place(at.x, s.rect.left, s.rect.right), -place(at.y, s.rect.top, s.rect.bottom)];
                for (c, a) in self.cursor.iter_mut().zip(aim) {
                    *c += (a * self.config.cursor - *c) * ease;
                }
            }
            let shot = Shot { scene: self.config.scene, look: &look, custom: self.config.custom, time, cursor: self.cursor };
            let gpu = &self.gpu;
            let draw = || gpu.draw(&s.canvas, &s.target, &shot, clip);
            if sampled && i == 0 {
                self.watch.time(gpu, draw)
            } else {
                draw()
            }
            let mut dirty = clip;
            let present = DXGI_PRESENT_PARAMETERS { DirtyRectsCount: 1, pDirtyRects: &mut dirty, ..Default::default() };
            if unsafe { s.swap.Present1(0, DXGI_PRESENT(0), &present) }.is_err() {
                return self.revive();
            }
        }
        self.frames = self.frames.wrapping_add(1);
    }

    /// Trades tone-buffer resolution for time. The dither runs at full art resolution
    /// regardless, which is what hides the upsample.
    fn adapt(&mut self, ms: f32) {
        let budget = (1000.0 / self.config.fps as f32 * 0.25).min(6.0);
        let relief = if ms > budget {
            self.relief * 0.8
        } else if ms * 1.7 < budget * 0.7 {
            self.relief * 1.25
        } else {
            self.relief
        }
        .clamp(0.4, 1.0);
        if (relief - self.relief).abs() > 0.01 {
            self.relief = relief;
            let scale = self.scale();
            for s in &mut self.surfaces {
                if let Ok(c) = self.gpu.canvas(s.canvas.art, scale) {
                    s.canvas = c;
                }
            }
        }
    }

    /// The device was lost: driver update, GPU reset or adapter change.
    fn revive(&mut self) {
        self.surfaces.clear();
        if let Ok(gpu) = Gpu::new()
            && let Ok(composer) = compose(&gpu)
            && let Ok(watch) = Stopwatch::new(&gpu)
        {
            (self.gpu, self.composer, self.watch) = (gpu, composer, watch);
        }
        // An empty surface list makes the next visibility check rebuild.
    }

    fn reload(&mut self) {
        let old = std::mem::replace(&mut self.config, Config::load());
        let pixel = |c: &Config| c.looks[c.scene].pixel;
        if pixel(&old) != pixel(&self.config) || old.scale != self.config.scale {
            self.build();
        }
        self.power();
        self.still();
    }

    fn power(&mut self) {
        let mut status = SYSTEM_POWER_STATUS::default();
        unsafe { _ = GetSystemPowerStatus(&mut status) };
        self.saving = self.config.battery && status.SystemStatusFlag == 1;
    }

    fn tray(&self, action: NOTIFY_ICON_MESSAGE) {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.controller,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            ..Default::default()
        };
        for (slot, c) in data.szTip.iter_mut().zip("lowbit.".encode_utf16()) {
            *slot = c;
        }
        unsafe {
            data.hIcon = GetModuleHandleW(None).and_then(|m| LoadIconW(Some(m.into()), PCWSTR(1 as _))).unwrap_or_default();
            _ = Shell_NotifyIconW(action, &data);
        }
    }

    fn menu(&mut self) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let add = |id: usize, on: bool, text: &str| {
                let flags = MF_STRING | if on { MF_CHECKED } else { MF_UNCHECKED };
                _ = AppendMenuW(menu, flags, id, &HSTRING::from(text));
            };
            for (i, scene) in SCENES.iter().enumerate() {
                add(i + 1, i == self.config.scene, scene.name);
            }
            _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            add(PAUSE, self.config.paused, "Pause");
            add(STUDIO, false, "Settings");
            _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            add(QUIT, false, "Quit");
            let mut at = POINT::default();
            _ = GetCursorPos(&mut at);
            _ = SetForegroundWindow(self.controller);
            let pick =
                TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, None, self.controller, None);
            _ = DestroyMenu(menu);
            match pick.0 as usize {
                0 => {}
                PAUSE => self.change(|c| c.paused = !c.paused),
                STUDIO => note(Event::Studio),
                QUIT => note(Event::Quit),
                scene => self.change(|c| c.scene = scene - 1),
            }
        }
    }

    fn change(&mut self, edit: impl FnOnce(&mut Config)) {
        let mut next = self.config.clone();
        edit(&mut next);
        next.save();
        self.reload();
    }
}

fn compose(gpu: &Gpu) -> Result<IDCompositionDevice> {
    unsafe { DCompositionCreateDevice(&gpu.device.cast::<IDXGIDevice>()?) }
}

/// The host's window, if one is already running.
pub fn find() -> Option<HWND> {
    unsafe { FindWindowW(HOST, None).ok() }
}

pub fn open_studio() {
    if let Ok(exe) = std::env::current_exe() {
        _ = std::process::Command::new(exe).arg("--settings").spawn();
    }
}

pub fn run(awake: bool) -> Result<()> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        for (name, proc) in [(HOST, controller as extern "system" fn(_, _, _, _) -> _), (w!("lowbit.surface"), surface)] {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module.into(),
                lpszClassName: name,
                ..Default::default()
            });
        }
        TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
        // Never shown, but top level: that is what receives broadcasts.
        let window =
            CreateWindowExW(WS_EX_TOOLWINDOW, HOST, w!("lowbit"), WS_POPUP, 0, 0, 0, 0, None, None, Some(module.into()), None)?;

        // Ask the scheduler for efficiency cores and low clocks; a wallpaper has no deadline.
        let eco = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        };
        _ = SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &eco as *const _ as _, size_of_val(&eco) as u32);

        let gpu = Gpu::new()?;
        let mut host = Host {
            config: Config::load(),
            controller: window,
            surfaces: Vec::new(),
            composer: compose(&gpu)?,
            watch: Stopwatch::new(&gpu)?,
            gpu,
            clock: [47.0; 4],
            cursor: [0.0; 2],
            last: Instant::now(),
            frames: 0,
            relief: 1.0,
            locked: false,
            dark: false,
            saving: false,
            awake,
        };
        host.tray(NIM_ADD);
        host.power();
        _ = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
        let _display = RegisterPowerSettingNotification(HANDLE(window.0), &DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        let hook =
            |from, to| SetWinEventHook(from, to, None, Some(shifted), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let hooks = [
            hook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            hook(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            hook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        ];
        host.build();

        let timer = CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
            .or_else(|_| CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0))?;
        let (mut awake, mut asleep) = (false, true);
        let mut due = Instant::now();
        loop {
            // Windows opening, closing or snapping raise no single event, so look now and then.
            if host.asleep() != asleep {
                asleep = host.asleep();
                if asleep {
                    _ = KillTimer(Some(window), CHECK);
                } else {
                    SetCoalescableTimer(Some(window), CHECK, 500, None, 250);
                }
            }
            let running = host.running();
            if running != awake {
                awake = running;
                due = Instant::now();
                host.last = due;
                if running {
                    arm(timer, 0);
                } else {
                    host.gpu.ctx.ClearState();
                    host.gpu.restore();
                    host.gpu.ctx.Flush();
                    if let Ok(d) = host.gpu.device.cast::<IDXGIDevice3>() {
                        d.Trim();
                    }
                }
            }
            STATE.store(host.frames << 1 | running as u32, Relaxed);

            let handles = [timer];
            let wait = MsgWaitForMultipleObjectsEx(running.then_some(&handles[..]), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if running && wait == WAIT_OBJECT_0 {
                host.frame();
                let step = std::time::Duration::from_nanos(1_000_000_000 / host.config.fps as u64);
                due += step;
                let now = Instant::now();
                if due < now {
                    due = now + step;
                }
                arm(timer, (due - now).as_nanos() as i64 / 100);
            }
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            while let Some(event) = EVENTS.with_borrow_mut(|q| q.pop_front()) {
                match event {
                    Event::Check => host.check(),
                    Event::Reload => host.reload(),
                    Event::Rebuild => {
                        host.tray(NIM_ADD);
                        host.build();
                    }
                    Event::Locked(on) => host.locked = on,
                    Event::Display(on) => host.dark = !on,
                    Event::Power => host.power(),
                    Event::Menu => host.menu(),
                    Event::Studio => open_studio(),
                    Event::Quit => {
                        hooks.into_iter().for_each(|h| _ = UnhookWinEvent(h));
                        host.tray(NIM_DELETE);
                        host.surfaces.clear();
                        desktop::restore();
                        return Ok(());
                    }
                }
            }
        }
    }
}

fn arm(timer: HANDLE, ticks: i64) {
    // Negative means relative, in 100 ns units.
    unsafe { _ = SetWaitableTimer(timer, &(-ticks.max(1)), 0, None, None, false) };
}
