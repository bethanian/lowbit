//! The collection: names, default looks and palettes.

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub palette: usize,
    pub pixel: u32,
    pub kernel: usize,
    pub levels: u32,
    pub amount: f32,
    pub speed: f32,
    pub gain: f32,
}

pub struct Scene {
    pub name: &'static str,
    pub look: Look,
}

pub struct Palette {
    pub name: &'static str,
    pub ink: u32,
    pub mid: u32,
    pub paper: u32,
    pub accent: u32,
}

pub const KERNELS: [&str; 6] = ["Bayer 4", "Bayer 8", "Blue noise", "Halftone", "Engraved", "Glyphs"];

const fn scene(name: &'static str, palette: usize, kernel: usize, levels: u32) -> Scene {
    Scene { name, look: Look { palette, pixel: 2, kernel, levels, amount: 1.0, speed: 1.0, gain: 1.0 } }
}

pub const SCENES: [Scene; 4] =
    [scene("Aphelion", 0, 2, 3), scene("Descent", 1, 1, 3), scene("Night Line", 2, 1, 4), scene("Medusa", 3, 4, 3)];

const fn palette(name: &'static str, ink: u32, mid: u32, paper: u32, accent: u32) -> Palette {
    Palette { name, ink, mid, paper, accent }
}

pub const PALETTES: [Palette; 9] = [
    palette("Ember", 0x0C0908, 0x8A4A2C, 0xF6E3C0, 0xFF7A33),
    palette("Bone", 0x15120F, 0x857967, 0xF0E6D0, 0xF0572B),
    palette("Nocturne", 0x100F22, 0x5C5F93, 0xE9DDD8, 0xFFB94A),
    palette("Abyss", 0x04101A, 0x1F6A80, 0xCDF3E6, 0xFF8C86),
    palette("Cyanotype", 0x0C1F47, 0x4E7DB8, 0xF1F0E2, 0xFFC25C),
    palette("Phosphor", 0x050B07, 0x2A7A45, 0xC0FBB4, 0xF7FFC2),
    palette("Pocket", 0x0F2F1A, 0x4C7A2C, 0xB9CC3A, 0xE6EE8C),
    palette("Plum", 0x190A1C, 0x8C3A62, 0xFBD9C0, 0x7FE0D0),
    palette("One Bit", 0x000000, 0x808080, 0xFFFFFF, 0xFFFFFF),
];
/// Palette index that means "the three colours the user mixed".
pub const CUSTOM: usize = PALETTES.len();
