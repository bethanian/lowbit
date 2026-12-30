# lowbit.

A miniature generative art engine that lives on the Windows desktop, behind your icons. Four pieces, drawn live and reduced to a handful of colours by dithering. The whole program is one 544 KB executable.

![A wanderer with a lantern descends an endless stairwell](docs/wanderer.gif)

## The pieces

**Descent.** An isometric well with no bottom, and someone walking down it. His feet are solved onto the real treads, and the lantern swings a quarter beat behind him.

**Aphelion.** A black hole. Light paths are integrated through curved space for every art pixel, so the far side of the disc bends up over the top by itself.

![Aphelion](docs/aphelion.gif)

**Night Line.** A train that never arrives. Four mountain ranges, a viaduct and two rows of pines scroll past at their own speeds.

![Night Line](docs/nightline.gif)

**Medusa.** Moon jellies built from procedural geometry and drawn with an engraver's hatch. A wave runs from each pulse of the bell down through the tentacles.

![Medusa](docs/medusa.gif)

Each piece keeps its own palette, dither pattern (Bayer, blue noise, halftone, engraved, glyphs), pixel size, tone count, exposure and speed. The settings window wears the palette of whatever is playing.

![Settings](docs/settings.png)

## Run it

Download `lowbit.exe` from [Releases](../../releases) and open it. The wallpaper starts and the settings window opens; close the window and the wallpaper stays. The tray icon switches pieces, pauses and quits.

The executable is not code-signed, so SmartScreen may ask first. Nothing is installed. Settings live in `%APPDATA%\lowbit\lowbit.ini`, and "Start with Windows" adds one value to your user Run key.

| Command | |
| --- | --- |
| `lowbit` | Start, or open settings if already running |
| `lowbit --quiet` | Start without the settings window |
| `lowbit --settings` | Settings only |
| `lowbit --quit` | Stop the running wallpaper |

## How it stays small

**The swapchain is the size of the art, not the screen.** At the default 2 px grain a 1440p desktop is a 1280×720 surface. DirectComposition enlarges it with a nearest-neighbour transform while DWM composes the desktop, so there is no upscaling pass and no full-size buffer.

**Two passes.** A tone pass writes brightness, accent and a lattice offset into an RGBA8 target. A second pass thresholds it and looks up palette colours. There are no vertex buffers, and the only texture asset is a 4 KB blue-noise tile baked at build time by void-and-cluster.

**The dither travels with the world.** Ordered dithering usually shimmers when the camera moves, because the pattern stays glued to the screen. Here cameras and parallax layers move in whole art pixels, and each layer tells the dither pass how far it has gone, so the grain stays attached to the stone and the hills.

**Dithering hides an upsample.** The tone pass can run below art resolution while the threshold runs at full art resolution. GPU timestamps are sampled every 32 frames, and the tone buffer shrinks only if a frame goes over budget.

**It draws only what can be seen.** Opaque windows are subtracted from each monitor. What remains becomes the scissor and the present's dirty rectangle. If nothing remains, or the session is locked, or the display is off, the frame timer is not armed at all. While covered, one coalesced visibility check remains, twice a second.

**Settings is a separate process.** Closing it returns all of its memory.

Shaders compile to bytecode during the build, so a broken shader is a build error and the program never loads a compiler.

```
src/host.rs       resident process: frame loop, tray, power and session events
src/desktop.rs    finding Explorer's wallpaper layer, visibility
src/gpu.rs        device, passes, GPU timing
src/studio.rs     settings window (Direct2D over the same renderer)
shaders/          one file per piece, plus Dither.hlsl
build.rs          shader compilation and blue noise
```

## Measurements

Intel i5-12400, RTX 3070 (driver 610.74), 16 GB, Windows 11 build 26300, one 2560×1440 display. 30 fps, 2 px grain, 9 seconds per piece, on a desktop in ordinary use. CPU is a share of all 12 threads.

| | GPU per frame (median) | GPU | CPU | Private memory | VRAM |
| --- | --- | --- | --- | --- | --- |
| Aphelion | 0.251 ms | ≈0.75% * | <0.1% | 56 MB | 21 MB |
| Descent | 0.639 ms | 1.95% | 0.16% | 55 MB | 21 MB |
| Night Line | 0.356 ms | 0.76% | 0.11% | 55 MB | 21 MB |
| Medusa | 0.045 ms | 0.23% | <0.1% | 56 MB | 21 MB |
| Paused | none | 0 | 0 | 55 MB | 21 MB |

\* Windows' per-process counter reported 0.02 to 0.4% for Aphelion, which disagrees with GPU timestamps. The figure shown is frame time × 30.

These cover lowbit's own process. DWM's cost of composing the desktop is not included, and GPU percentages depend on the clocks the driver picks. Wallpaper Engine was not installed on the test machine, so **no comparison was made and none is claimed**.

```powershell
powershell -ExecutionPolicy Bypass -File tools\Benchmark.ps1   # the table above
powershell -ExecutionPolicy Bypass -File tools\Stability.ps1   # recovery and leak checks
target\release\lowbit.exe --bench | Out-String                 # GPU time at 2, 3 and 4 px
```

The stability script destroys the wallpaper window, replays Explorer's restart broadcast, locks and unlocks, and forces 100 display changes. The last run recovered every time, used 0 ms of CPU over 10 locked seconds, and ended at the same memory it started with.

## Build

Needs a current [Rust](https://rustup.rs) with the MSVC toolchain (built and tested with 1.96), and the Windows SDK (both come with the Visual Studio Build Tools C++ workload).

```
cargo build --release
cargo test
```

## Requirements and limits

- Windows 11, or Windows 10 1903 and later, with a Direct3D 11 GPU. Only Windows 11 has been tested.
- Several monitors each get their own surface, but this has only been run on one.
- An actual Explorer restart, laptops, HDR displays and integrated GPUs are untested.
- Windows offers no official wallpaper API. lowbit uses the same undocumented Progman message other live wallpapers rely on, and a future Windows build could change it.
- The settings window works with a mouse, plus arrow keys, Space and Esc. It does not support screen readers yet.
- After ten hours of visible playback a piece starts over from its beginning, to keep its clock precise.

## Thanks

[windows-rs](https://github.com/microsoft/windows-rs) and [winresource](https://github.com/BenjaminRi/winresource). Robert Ulichney for void-and-cluster, Bryce Bayer for the matrix, and Inigo Quilez for writing down how distance fields work.

## License

Not chosen yet. Until a license file appears here, all rights are reserved.
