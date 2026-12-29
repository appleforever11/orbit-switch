// Shared by the desktop editor and the offline console asset builder.
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;
pub type Color = [u8; 3];
#[derive(Clone, Copy)]
pub struct Palette {
    pub name: &'static str,
    pub dark: Color,
    pub glow: Color,
    pub accent: Color,
}
pub const STYLES: [Palette; 3] = [
    Palette {
        name: "Afterglow",
        dark: [19, 13, 54],
        glow: [151, 73, 246],
        accent: [255, 143, 185],
    },
    Palette {
        name: "Tide",
        dark: [4, 30, 49],
        glow: [10, 145, 193],
        accent: [96, 249, 219],
    },
    Palette {
        name: "Solstice",
        dark: [50, 12, 41],
        glow: [199, 48, 81],
        accent: [255, 190, 91],
    },
];
