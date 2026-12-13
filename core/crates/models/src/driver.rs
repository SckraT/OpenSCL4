//! The driver variants selected from a checked identity response.

/// A driver selected from a checked identity response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelDriver {
    /// Soundcore Q20i (A3004).
    A3004,
    /// Soundcore Q11i (A3005).
    A3005,
    /// Soundcore Life Q35 (A3027).
    A3027,
    /// Soundcore Q30 / Life Q30 (A3028).
    A3028,
    /// Soundcore Life Tune (A3029).
    A3029,
    /// Soundcore Life Tune Pro (A3030).
    A3030,
    /// Soundcore Vortex (A3031).
    A3031,
    /// Soundcore Life 2 Neo (A3033).
    A3033,
    /// Soundcore Space One (A3035).
    A3035,
    /// Soundcore Space Q45 (A3040).
    A3040,
    /// Soundcore Space One Pro.
    A3062,
    /// Soundcore Motion+ (A3116).
    A3116,
    /// Soundcore C30i (A3330).
    A3330,
    /// Soundcore AeroClip (A3388).
    A3388,
    /// Soundcore V20i (A3876).
    A3876,
    /// Soundcore Liberty 2 Pro.
    A3909,
    /// Soundcore Life Dot 2S.
    A3926,
    /// Soundcore Liberty 2 Pro+.
    A3930,
    /// Soundcore Life Dot 2 NC (A3931).
    A3931,
    /// Soundcore Life Note 3 (A3933).
    A3933,
    /// Soundcore Life A2 NC (A3935).
    A3935,
    /// Soundcore Life P3 (A3939).
    A3939,
    /// Soundcore Space A40.
    A3936,
    /// Soundcore Life P2 Mini.
    A3944,
    /// Soundcore Life Note 3S.
    A3945,
    /// Soundcore Liberty 4 NC.
    A3947,
    /// Soundcore A20i.
    A3948,
    /// Soundcore P20i, P25i and R50i.
    A3949,
    /// Soundcore Liberty Air 2 Pro.
    A3951,
    /// Soundcore Liberty 3 Pro.
    A3952,
    /// Soundcore Liberty 4.
    A3953,
    /// Soundcore Liberty 4 Pro.
    A3954,
    /// Soundcore P40i.
    A3955,
    /// Soundcore Liberty 5.
    A3957,
    /// Soundcore P30i.
    A3959,
    /// Soundcore Sport X20.
    A3968,
    /// Soundcore C50i (D1101).
    D1101,
    /// Soundcore P31i (D1202).
    D1202,
    /// Soundcore R60i NC (D1202C).
    D1202C,
    /// Soundcore Sleep A30 (D1301).
    D1301,
}
