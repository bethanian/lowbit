//! Settings, kept as a plain `key = value` file in %APPDATA%\lowbit.
use crate::scenes::{CUSTOM, KERNELS, Look, SCENES};
use std::{env, fs, path::PathBuf};

pub const RATES: [u32; 4] = [15, 24, 30, 60];

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    pub scene: usize,
    pub looks: [Look; 4],
    pub fps: u32,
    pub scale: f32,
    pub cursor: f32,
    pub paused: bool,
    pub battery: bool,
    pub custom: [u32; 3],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            scene: 0,
            looks: std::array::from_fn(|i| SCENES[i].look),
            fps: 30,
            scale: 1.0,
            cursor: 0.6,
            paused: false,
            battery: true,
            custom: [0x101418, 0xE8E4DA, 0xFF5A36],
        }
    }
}

fn path() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join("lowbit").join("lowbit.ini")
}

impl Config {
    pub fn load() -> Self {
        fs::read_to_string(path()).map(|text| Self::parse(&text)).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = path();
        let draft = path.with_extension("tmp");
        let _ = fs::create_dir_all(path.parent().unwrap());
        if fs::write(&draft, self.text()).is_ok() {
            let _ = fs::rename(draft, path);
        }
    }

    pub fn text(&self) -> String {
        let hex = self.custom.map(|c| format!("{c:06X}")).join(" ");
        let mut out = format!(
            "scene = {}\nfps = {}\nscale = {}\ncursor = {}\npaused = {}\nbattery = {}\ncustom = {hex}\n",
            self.scene, self.fps, self.scale, self.cursor, self.paused, self.battery
        );
        for (i, l) in self.looks.iter().enumerate() {
            out +=
                &format!("look{i} = {} {} {} {} {} {} {}\n", l.palette, l.pixel, l.kernel, l.levels, l.amount, l.speed, l.gain);
        }
        out
    }

    /// Anything missing or out of range falls back, so a damaged file can't stop the wallpaper.
    pub fn parse(text: &str) -> Self {
        let mut c = Self::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let (key, value) = (key.trim(), value.trim());
            let n: Vec<f32> = value.split_whitespace().filter_map(|v| v.parse().ok()).filter(|v: &f32| v.is_finite()).collect();
            let first = n.first().copied();
            match key {
                "scene" => c.scene = first.map_or(c.scene, |v| (v as usize).min(SCENES.len() - 1)),
                "fps" => c.fps = first.map(|v| v as u32).filter(|v| RATES.contains(v)).unwrap_or(c.fps),
                "scale" => c.scale = first.map_or(c.scale, |v| v.clamp(0.4, 1.0)),
                "cursor" => c.cursor = first.map_or(c.cursor, |v| v.clamp(0.0, 1.0)),
                "paused" => c.paused = value == "true",
                "battery" => c.battery = value == "true",
                "custom" => {
                    for (slot, v) in c.custom.iter_mut().zip(value.split_whitespace()) {
                        *slot = u32::from_str_radix(v, 16).map_or(*slot, |v| v & 0xFFFFFF);
                    }
                }
                _ => {
                    let look = key.strip_prefix("look").and_then(|i| i.parse().ok()).and_then(|i: usize| c.looks.get_mut(i));
                    if let (Some(look), [palette, pixel, kernel, levels, amount, speed, gain]) =
                        (look, n[..].as_array().copied().unwrap_or([f32::NAN; 7]))
                    {
                        if palette.is_nan() {
                            continue;
                        }
                        *look = Look {
                            palette: (palette as usize).min(CUSTOM),
                            pixel: (pixel as u32).clamp(1, 12),
                            kernel: (kernel as usize).min(KERNELS.len() - 1),
                            levels: (levels as u32).clamp(2, 6),
                            amount: amount.clamp(0.0, 1.0),
                            speed: speed.clamp(0.0, 3.0),
                            gain: gain.clamp(0.4, 2.0),
                        };
                    }
                }
            }
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip() {
        let mut c =
            Config { scene: 2, fps: 60, scale: 0.75, paused: true, custom: [1, 0xABCDEF, 0xFFFFFF], ..Default::default() };
        c.looks[1].palette = CUSTOM;
        c.looks[3].amount = 0.35;
        assert_eq!(Config::parse(&c.text()), c);
    }

    #[test]
    fn shrugs_off_damage() {
        let c =
            Config::parse("scene = 99\nfps = 7\nscale = NaN\nlook0 = 1 2\nlook9 = 1 1 1 1 1 1 1\nlook1 = 50 0 9 0 9 9 9\n???\n=");
        assert_eq!(c.scene, 3);
        assert_eq!(c.fps, 30);
        assert_eq!(c.looks[0], SCENES[0].look);
        assert_eq!((c.looks[1].pixel, c.looks[1].levels, c.looks[1].palette), (1, 2, CUSTOM));
    }
}
