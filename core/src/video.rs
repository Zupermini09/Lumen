//! What the server says about a picture, for the player that is going to show it.

/// How the colours in a video are encoded; decides how the renderer maps them to the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transfer {
    #[default]
    Sdr,
    /// HDR10, HDR10+ and the Dolby Vision profiles with an HDR10 base layer.
    Pq,
    Hlg,
}

/// What is known about the picture before opening it (from the server's stream list).
#[derive(Clone, Copy, Debug, Default)]
pub struct VideoHint {
    pub width: u32,
    pub height: u32,
    pub ten_bit: bool,
    pub transfer: Transfer,
    pub bt2020: bool,
}
