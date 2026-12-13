//! The factory equalizer preset tables of the legacy soundcore registrations.
//!
//! Every table here is a copy of the table the legacy driver registers for the
//! models named next to it (`lib/src/devices/soundcore/**`); the modular core
//! publishes the same names and curves so a client that reads only the
//! confirmed state can offer the release window's presets. Nothing is
//! inferred: `openscq30-lib` keeps a test that compares every table below with
//! the legacy registration entry for entry, and the model families share a
//! table only when the legacy registrations share one.
//!
//! The A3116 and A3949 tables live in their model modules, and the A3909 table
//! is rebuilt from the legacy preset identifiers there. The A3909 names come
//! from [`LEGACY_PRESET_NAMES`], the shared words of the common table.

use crate::{EQUALIZER_BANDS, ModelDriver};

/// One factory preset of a model's own equalizer table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FactoryPreset {
    /// Preset identifier on the wire.
    pub id: u16,
    /// Preset name in the legacy driver.
    pub name: &'static str,
    /// Shared ten-band curve in tenths of a decibel.
    pub volume_adjustments: [i16; EQUALIZER_BANDS],
}

/// The 22 legacy preset names, in the order their identifiers select them.
///
/// The names are the legacy CLI identifiers of the shared preset table
/// (`lib/src/devices/soundcore/common/modules/equalizer.rs`); the A3949 and
/// A3909 tables repeat the same order.
pub const LEGACY_PRESET_NAMES: [&str; 22] = [
    "SoundcoreSignature",
    "Acoustic",
    "BassBooster",
    "BassReducer",
    "Classical",
    "Podcast",
    "Dance",
    "Deep",
    "Electronic",
    "Flat",
    "HipHop",
    "Jazz",
    "Latin",
    "Lounge",
    "Piano",
    "Pop",
    "RnB",
    "Rock",
    "SmallSpeakers",
    "SpokenWord",
    "TrebleBooster",
    "TrebleReducer",
];

/// The 22-entry legacy factory preset table: `common_settings()`: the A3004, A3027/A3030, A3028/A3029, A3031,
/// A3033, A3926, A3930, A3931/A3935, A3933/A3939, A3945 and A3951.
/// Source: `lib/src/devices/soundcore/common/modules/equalizer.rs`.
pub const COMMON_SETTINGS_PRESETS: [FactoryPreset; 22] = [
    FactoryPreset {
        id: 0,
        name: "SoundcoreSignature",
        volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 1,
        name: "Acoustic",
        volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, -120],
    },
    FactoryPreset {
        id: 2,
        name: "BassBooster",
        volume_adjustments: [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 3,
        name: "BassReducer",
        volume_adjustments: [-40, -30, -10, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 4,
        name: "Classical",
        volume_adjustments: [30, 30, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 5,
        name: "Podcast",
        volume_adjustments: [-30, 20, 40, 40, 30, 20, 0, -20, 0, -120],
    },
    FactoryPreset {
        id: 6,
        name: "Dance",
        volume_adjustments: [20, -30, -10, 10, 20, 20, 10, -30, 0, -120],
    },
    FactoryPreset {
        id: 7,
        name: "Deep",
        volume_adjustments: [20, 10, 30, 30, 20, -20, -40, -50, 0, -120],
    },
    FactoryPreset {
        id: 8,
        name: "Electronic",
        volume_adjustments: [30, 20, -20, 20, 10, 20, 30, 30, 0, -120],
    },
    FactoryPreset {
        id: 9,
        name: "Flat",
        volume_adjustments: [-20, -20, -10, 0, 0, 0, -20, -20, 0, -120],
    },
    FactoryPreset {
        id: 10,
        name: "HipHop",
        volume_adjustments: [20, 30, -10, -10, 20, -10, 20, 30, 0, -120],
    },
    FactoryPreset {
        id: 11,
        name: "Jazz",
        volume_adjustments: [20, 20, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 12,
        name: "Latin",
        volume_adjustments: [0, 0, -20, -20, -20, 0, 30, 50, 0, -120],
    },
    FactoryPreset {
        id: 13,
        name: "Lounge",
        volume_adjustments: [-10, 20, 40, 30, 0, -20, 20, 10, 0, -120],
    },
    FactoryPreset {
        id: 14,
        name: "Piano",
        volume_adjustments: [0, 30, 30, 20, 40, 50, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 15,
        name: "Pop",
        volume_adjustments: [-10, 10, 30, 30, 10, -10, -20, -30, 0, -120],
    },
    FactoryPreset {
        id: 16,
        name: "RnB",
        volume_adjustments: [60, 20, -20, -20, 20, 30, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 17,
        name: "Rock",
        volume_adjustments: [30, 20, -10, -10, 10, 30, 30, 30, 0, -120],
    },
    FactoryPreset {
        id: 18,
        name: "SmallSpeakers",
        volume_adjustments: [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
    },
    FactoryPreset {
        id: 19,
        name: "SpokenWord",
        volume_adjustments: [-30, -20, 10, 20, 20, 10, 0, -30, 0, -120],
    },
    FactoryPreset {
        id: 20,
        name: "TrebleBooster",
        volume_adjustments: [-20, -20, -20, -10, 10, 20, 20, 40, 0, -120],
    },
    FactoryPreset {
        id: 21,
        name: "TrebleReducer",
        volume_adjustments: [0, 0, 0, -20, -30, -40, -40, -60, 0, -120],
    },
];

/// The 22-entry legacy factory preset table: `common_settings_type_2()`: the A3388, A3936, A3947, A3948, A3953,
/// A3954, A3955, A3957, A3959, A3968, D1202 and D1202C. The two common
/// tables differ in the Rock curve (bands 6 and 7), so they stay apart.
/// Source: `lib/src/devices/soundcore/common/modules/equalizer.rs`.
pub const COMMON_SETTINGS_TYPE_2_PRESETS: [FactoryPreset; 22] = [
    FactoryPreset {
        id: 0,
        name: "SoundcoreSignature",
        volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 1,
        name: "Acoustic",
        volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, -120],
    },
    FactoryPreset {
        id: 2,
        name: "BassBooster",
        volume_adjustments: [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 3,
        name: "BassReducer",
        volume_adjustments: [-40, -30, -10, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 4,
        name: "Classical",
        volume_adjustments: [30, 30, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 5,
        name: "Podcast",
        volume_adjustments: [-30, 20, 40, 40, 30, 20, 0, -20, 0, -120],
    },
    FactoryPreset {
        id: 6,
        name: "Dance",
        volume_adjustments: [20, -30, -10, 10, 20, 20, 10, -30, 0, -120],
    },
    FactoryPreset {
        id: 7,
        name: "Deep",
        volume_adjustments: [20, 10, 30, 30, 20, -20, -40, -50, 0, -120],
    },
    FactoryPreset {
        id: 8,
        name: "Electronic",
        volume_adjustments: [30, 20, -20, 20, 10, 20, 30, 30, 0, -120],
    },
    FactoryPreset {
        id: 9,
        name: "Flat",
        volume_adjustments: [-20, -20, -10, 0, 0, 0, -20, -20, 0, -120],
    },
    FactoryPreset {
        id: 10,
        name: "HipHop",
        volume_adjustments: [20, 30, -10, -10, 20, -10, 20, 30, 0, -120],
    },
    FactoryPreset {
        id: 11,
        name: "Jazz",
        volume_adjustments: [20, 20, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 12,
        name: "Latin",
        volume_adjustments: [0, 0, -20, -20, -20, 0, 30, 50, 0, -120],
    },
    FactoryPreset {
        id: 13,
        name: "Lounge",
        volume_adjustments: [-10, 20, 40, 30, 0, -20, 20, 10, 0, -120],
    },
    FactoryPreset {
        id: 14,
        name: "Piano",
        volume_adjustments: [0, 30, 30, 20, 40, 50, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 15,
        name: "Pop",
        volume_adjustments: [-10, 10, 30, 30, 10, -10, -20, -30, 0, -120],
    },
    FactoryPreset {
        id: 16,
        name: "RnB",
        volume_adjustments: [60, 20, -20, -20, 20, 30, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 17,
        name: "Rock",
        volume_adjustments: [30, 20, -10, -10, 10, 30, 40, 50, 0, -120],
    },
    FactoryPreset {
        id: 18,
        name: "SmallSpeakers",
        volume_adjustments: [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
    },
    FactoryPreset {
        id: 19,
        name: "SpokenWord",
        volume_adjustments: [-30, -20, 10, 20, 20, 10, 0, -30, 0, -120],
    },
    FactoryPreset {
        id: 20,
        name: "TrebleBooster",
        volume_adjustments: [-20, -20, -20, -10, 10, 20, 20, 40, 0, -120],
    },
    FactoryPreset {
        id: 21,
        name: "TrebleReducer",
        volume_adjustments: [0, 0, 0, -20, -30, -40, -40, -60, 0, -120],
    },
];

/// The 22-entry legacy factory preset table: The Q11i, Life A2 NC and C50i table: the common presets without
/// the standard BassBooster and with the model's own `0x7e7e` BassBooster at
/// the end. Source: `lib/src/devices/soundcore/a3005.rs`, whose module the
/// A3035 and A3062 registrations copy entry for entry.
pub const A3005_PRESETS: [FactoryPreset; 22] = [
    FactoryPreset {
        id: 0,
        name: "SoundcoreSignature",
        volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 1,
        name: "Acoustic",
        volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, -120],
    },
    FactoryPreset {
        id: 3,
        name: "BassReducer",
        volume_adjustments: [-40, -30, -10, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 4,
        name: "Classical",
        volume_adjustments: [30, 30, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 5,
        name: "Podcast",
        volume_adjustments: [-30, 20, 40, 40, 30, 20, 0, -20, 0, -120],
    },
    FactoryPreset {
        id: 6,
        name: "Dance",
        volume_adjustments: [20, -30, -10, 10, 20, 20, 10, -30, 0, -120],
    },
    FactoryPreset {
        id: 7,
        name: "Deep",
        volume_adjustments: [20, 10, 30, 30, 20, -20, -40, -50, 0, -120],
    },
    FactoryPreset {
        id: 8,
        name: "Electronic",
        volume_adjustments: [30, 20, -20, 20, 10, 20, 30, 30, 0, -120],
    },
    FactoryPreset {
        id: 9,
        name: "Flat",
        volume_adjustments: [-20, -20, -10, 0, 0, 0, -20, -20, 0, -120],
    },
    FactoryPreset {
        id: 10,
        name: "HipHop",
        volume_adjustments: [20, 30, -10, -10, 20, -10, 20, 30, 0, -120],
    },
    FactoryPreset {
        id: 11,
        name: "Jazz",
        volume_adjustments: [20, 20, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 12,
        name: "Latin",
        volume_adjustments: [0, 0, -20, -20, -20, 0, 30, 50, 0, -120],
    },
    FactoryPreset {
        id: 13,
        name: "Lounge",
        volume_adjustments: [-10, 20, 40, 30, 0, -20, 20, 10, 0, -120],
    },
    FactoryPreset {
        id: 14,
        name: "Piano",
        volume_adjustments: [0, 30, 30, 20, 40, 50, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 15,
        name: "Pop",
        volume_adjustments: [-10, 10, 30, 30, 10, -10, -20, -30, 0, -120],
    },
    FactoryPreset {
        id: 16,
        name: "RnB",
        volume_adjustments: [60, 20, -20, -20, 20, 30, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 17,
        name: "Rock",
        volume_adjustments: [30, 20, -10, -10, 10, 30, 40, 50, 0, -120],
    },
    FactoryPreset {
        id: 18,
        name: "SmallSpeakers",
        volume_adjustments: [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
    },
    FactoryPreset {
        id: 19,
        name: "SpokenWord",
        volume_adjustments: [-30, -20, 10, 20, 20, 10, 0, -30, 0, -120],
    },
    FactoryPreset {
        id: 20,
        name: "TrebleBooster",
        volume_adjustments: [-20, -20, -20, -10, 10, 20, 20, 40, 0, -120],
    },
    FactoryPreset {
        id: 21,
        name: "TrebleReducer",
        volume_adjustments: [0, 0, 0, -20, -30, -40, -40, -60, 0, -120],
    },
    FactoryPreset {
        id: 32382,
        name: "BassBooster",
        volume_adjustments: [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
    },
];

/// The 21-entry legacy factory preset table: The Space A40 table: the A3005 entries without the extra BassBooster,
/// so 21 presets. Source:
/// `lib/src/devices/soundcore/a3040/modules/equalizer.rs`.
pub const A3040_PRESETS: [FactoryPreset; 21] = [
    FactoryPreset {
        id: 0,
        name: "SoundcoreSignature",
        volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 1,
        name: "Acoustic",
        volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, -120],
    },
    FactoryPreset {
        id: 3,
        name: "BassReducer",
        volume_adjustments: [-40, -30, -10, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 4,
        name: "Classical",
        volume_adjustments: [30, 30, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 5,
        name: "Podcast",
        volume_adjustments: [-30, 20, 40, 40, 30, 20, 0, -20, 0, -120],
    },
    FactoryPreset {
        id: 6,
        name: "Dance",
        volume_adjustments: [20, -30, -10, 10, 20, 20, 10, -30, 0, -120],
    },
    FactoryPreset {
        id: 7,
        name: "Deep",
        volume_adjustments: [20, 10, 30, 30, 20, -20, -40, -50, 0, -120],
    },
    FactoryPreset {
        id: 8,
        name: "Electronic",
        volume_adjustments: [30, 20, -20, 20, 10, 20, 30, 30, 0, -120],
    },
    FactoryPreset {
        id: 9,
        name: "Flat",
        volume_adjustments: [-20, -20, -10, 0, 0, 0, -20, -20, 0, -120],
    },
    FactoryPreset {
        id: 10,
        name: "HipHop",
        volume_adjustments: [20, 30, -10, -10, 20, -10, 20, 30, 0, -120],
    },
    FactoryPreset {
        id: 11,
        name: "Jazz",
        volume_adjustments: [20, 20, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 12,
        name: "Latin",
        volume_adjustments: [0, 0, -20, -20, -20, 0, 30, 50, 0, -120],
    },
    FactoryPreset {
        id: 13,
        name: "Lounge",
        volume_adjustments: [-10, 20, 40, 30, 0, -20, 20, 10, 0, -120],
    },
    FactoryPreset {
        id: 14,
        name: "Piano",
        volume_adjustments: [0, 30, 30, 20, 40, 50, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 15,
        name: "Pop",
        volume_adjustments: [-10, 10, 30, 30, 10, -10, -20, -30, 0, -120],
    },
    FactoryPreset {
        id: 16,
        name: "RnB",
        volume_adjustments: [60, 20, -20, -20, 20, 30, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 17,
        name: "Rock",
        volume_adjustments: [30, 20, -10, -10, 10, 30, 40, 50, 0, -120],
    },
    FactoryPreset {
        id: 18,
        name: "SmallSpeakers",
        volume_adjustments: [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
    },
    FactoryPreset {
        id: 19,
        name: "SpokenWord",
        volume_adjustments: [-30, -20, 10, 20, 20, 10, 0, -30, 0, -120],
    },
    FactoryPreset {
        id: 20,
        name: "TrebleBooster",
        volume_adjustments: [-20, -20, -20, -10, 10, 20, 20, 40, 0, -120],
    },
    FactoryPreset {
        id: 21,
        name: "TrebleReducer",
        volume_adjustments: [0, 0, 0, -20, -30, -40, -40, -60, 0, -120],
    },
];

/// The 1-entry legacy factory preset table: The C30i table: one confirmed factory preset.
/// Source: `lib/src/devices/soundcore/a3330.rs`.
pub const A3330_PRESETS: [FactoryPreset; 1] = [FactoryPreset {
    id: 0,
    name: "SoundcoreSignature",
    volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
}];

/// The 22-entry legacy factory preset table: The A3876 table: the common names with the model's own Balanced,
/// SpokenWord/Podcast and VolumeBooster entries. Source:
/// `lib/src/devices/soundcore/a3876.rs`.
pub const A3876_PRESETS: [FactoryPreset; 22] = [
    FactoryPreset {
        id: 0,
        name: "SoundcoreSignature",
        volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 1,
        name: "Balanced",
        volume_adjustments: [53, -21, -9, -16, 12, -39, -32, 2, 0, -120],
    },
    FactoryPreset {
        id: 2,
        name: "BassBooster",
        volume_adjustments: [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 4,
        name: "Classical",
        volume_adjustments: [30, 30, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 5,
        name: "SpokenWord",
        volume_adjustments: [-30, 20, 40, 40, 30, 20, 0, -20, 0, -120],
    },
    FactoryPreset {
        id: 6,
        name: "Dance",
        volume_adjustments: [20, -30, -10, 10, 20, 20, 10, -30, 0, -120],
    },
    FactoryPreset {
        id: 7,
        name: "Deep",
        volume_adjustments: [20, 10, 30, 30, 20, -20, -40, -50, 0, -120],
    },
    FactoryPreset {
        id: 8,
        name: "Electronic",
        volume_adjustments: [30, 20, -20, 20, 10, 20, 30, 30, 0, -120],
    },
    FactoryPreset {
        id: 9,
        name: "Flat",
        volume_adjustments: [-20, -20, -10, 0, 0, 0, -20, -20, 0, -120],
    },
    FactoryPreset {
        id: 10,
        name: "HipHop",
        volume_adjustments: [20, 30, -10, -10, 20, -10, 20, 30, 0, -120],
    },
    FactoryPreset {
        id: 11,
        name: "Jazz",
        volume_adjustments: [20, 20, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 12,
        name: "Latin",
        volume_adjustments: [0, 0, -20, -20, -20, 0, 30, 50, 0, -120],
    },
    FactoryPreset {
        id: 13,
        name: "Lounge",
        volume_adjustments: [-10, 20, 40, 30, 0, -20, 20, 10, 0, -120],
    },
    FactoryPreset {
        id: 14,
        name: "Piano",
        volume_adjustments: [0, 30, 30, 20, 40, 50, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 15,
        name: "Pop",
        volume_adjustments: [-10, 10, 30, 30, 10, -10, -20, -30, 0, -120],
    },
    FactoryPreset {
        id: 16,
        name: "RnB",
        volume_adjustments: [60, 20, -20, -20, 20, 30, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 17,
        name: "Rock",
        volume_adjustments: [30, 20, -10, -10, 10, 30, 40, 50, 0, -120],
    },
    FactoryPreset {
        id: 18,
        name: "SmallSpeakers",
        volume_adjustments: [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
    },
    FactoryPreset {
        id: 19,
        name: "Podcast",
        volume_adjustments: [-30, -20, 10, 20, 20, 10, 0, -30, 0, -120],
    },
    FactoryPreset {
        id: 20,
        name: "TrebleBooster",
        volume_adjustments: [0, 0, -20, 0, -10, -50, 50, 10, 0, -120],
    },
    FactoryPreset {
        id: 21,
        name: "TrebleReducer",
        volume_adjustments: [0, 0, 0, -20, -30, -40, -40, -60, 0, -120],
    },
    FactoryPreset {
        id: 30,
        name: "VolumeBooster",
        volume_adjustments: [20, 30, 40, 50, 60, 60, 50, 40, 0, -120],
    },
];

/// The 22-entry legacy factory preset table: The A3944 table: the common presets with the model's own BassBooster
/// and Rock curves. Source: `lib/src/devices/soundcore/a3944.rs`.
pub const A3944_PRESETS: [FactoryPreset; 22] = [
    FactoryPreset {
        id: 0,
        name: "SoundcoreSignature",
        volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 1,
        name: "Acoustic",
        volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, -120],
    },
    FactoryPreset {
        id: 2,
        name: "BassBooster",
        volume_adjustments: [50, 50, 30, 10, 10, 20, -10, -20, 0, -120],
    },
    FactoryPreset {
        id: 3,
        name: "BassReducer",
        volume_adjustments: [-40, -30, -10, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 4,
        name: "Classical",
        volume_adjustments: [30, 30, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 5,
        name: "Podcast",
        volume_adjustments: [-30, 20, 40, 40, 30, 20, 0, -20, 0, -120],
    },
    FactoryPreset {
        id: 6,
        name: "Dance",
        volume_adjustments: [20, -30, -10, 10, 20, 20, 10, -30, 0, -120],
    },
    FactoryPreset {
        id: 7,
        name: "Deep",
        volume_adjustments: [20, 10, 30, 30, 20, -20, -40, -50, 0, -120],
    },
    FactoryPreset {
        id: 8,
        name: "Electronic",
        volume_adjustments: [30, 20, -20, 20, 10, 20, 30, 30, 0, -120],
    },
    FactoryPreset {
        id: 9,
        name: "Flat",
        volume_adjustments: [-20, -20, -10, 0, 0, 0, -20, -20, 0, -120],
    },
    FactoryPreset {
        id: 10,
        name: "HipHop",
        volume_adjustments: [20, 30, -10, -10, 20, -10, 20, 30, 0, -120],
    },
    FactoryPreset {
        id: 11,
        name: "Jazz",
        volume_adjustments: [20, 20, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 12,
        name: "Latin",
        volume_adjustments: [0, 0, -20, -20, -20, 0, 30, 50, 0, -120],
    },
    FactoryPreset {
        id: 13,
        name: "Lounge",
        volume_adjustments: [-10, 20, 40, 30, 0, -20, 20, 10, 0, -120],
    },
    FactoryPreset {
        id: 14,
        name: "Piano",
        volume_adjustments: [0, 30, 30, 20, 40, 50, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 15,
        name: "Pop",
        volume_adjustments: [-10, 10, 30, 30, 10, -10, -20, -30, 0, -120],
    },
    FactoryPreset {
        id: 16,
        name: "RnB",
        volume_adjustments: [60, 20, -20, -20, 20, 30, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 17,
        name: "Rock",
        volume_adjustments: [30, 20, -10, -10, 10, 30, 40, 50, 0, -120],
    },
    FactoryPreset {
        id: 18,
        name: "SmallSpeakers",
        volume_adjustments: [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
    },
    FactoryPreset {
        id: 19,
        name: "SpokenWord",
        volume_adjustments: [-30, -20, 10, 20, 20, 10, 0, -30, 0, -120],
    },
    FactoryPreset {
        id: 20,
        name: "TrebleBooster",
        volume_adjustments: [-20, -20, -20, -10, 10, 20, 20, 40, 0, -120],
    },
    FactoryPreset {
        id: 21,
        name: "TrebleReducer",
        volume_adjustments: [0, 0, 0, -20, -30, -40, -40, -60, 0, -120],
    },
];

/// The 22-entry legacy factory preset table: The Liberty 3 Pro table: the model's own curves for most common
/// names. Source: `lib/src/devices/soundcore/a3952.rs`.
pub const A3952_PRESETS: [FactoryPreset; 22] = [
    FactoryPreset {
        id: 0,
        name: "SoundcoreSignature",
        volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 1,
        name: "Acoustic",
        volume_adjustments: [30, -10, 0, 0, 20, 10, 10, -10, 0, -120],
    },
    FactoryPreset {
        id: 2,
        name: "BassBooster",
        volume_adjustments: [50, 30, 10, 0, 0, -10, -10, -10, 0, -120],
    },
    FactoryPreset {
        id: 3,
        name: "BassReducer",
        volume_adjustments: [-40, -30, -10, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 4,
        name: "Classical",
        volume_adjustments: [30, 20, -30, -30, -10, 0, 10, 20, 0, -120],
    },
    FactoryPreset {
        id: 5,
        name: "Podcast",
        volume_adjustments: [-40, 10, 30, 0, -40, -40, -30, -60, 0, -120],
    },
    FactoryPreset {
        id: 6,
        name: "Dance",
        volume_adjustments: [20, -30, -10, 10, 20, 20, 10, -30, 0, -120],
    },
    FactoryPreset {
        id: 7,
        name: "Deep",
        volume_adjustments: [20, 10, 30, 30, 20, -20, -40, -50, 0, -120],
    },
    FactoryPreset {
        id: 8,
        name: "Electronic",
        volume_adjustments: [30, 10, -30, 10, 0, 0, 10, 10, 0, -120],
    },
    FactoryPreset {
        id: 9,
        name: "Flat",
        volume_adjustments: [-20, -20, -10, 0, 0, 0, -20, -20, 0, -120],
    },
    FactoryPreset {
        id: 10,
        name: "HipHop",
        volume_adjustments: [20, 30, -10, -10, 20, -10, 20, 30, 0, -120],
    },
    FactoryPreset {
        id: 11,
        name: "Jazz",
        volume_adjustments: [10, 20, -20, -20, 0, 0, 10, 20, 0, -120],
    },
    FactoryPreset {
        id: 12,
        name: "Latin",
        volume_adjustments: [-10, 0, -20, -20, -20, -20, 10, 30, 0, -120],
    },
    FactoryPreset {
        id: 13,
        name: "Lounge",
        volume_adjustments: [-20, 20, 40, 30, 0, -30, 10, 0, 0, -120],
    },
    FactoryPreset {
        id: 14,
        name: "Piano",
        volume_adjustments: [0, 0, 0, -30, -10, -40, -30, -60, 0, -120],
    },
    FactoryPreset {
        id: 15,
        name: "Pop",
        volume_adjustments: [-10, 10, 30, 30, 10, -10, -20, -30, 0, -120],
    },
    FactoryPreset {
        id: 16,
        name: "RnB",
        volume_adjustments: [40, 0, -40, -40, 0, 0, 0, 10, 0, -120],
    },
    FactoryPreset {
        id: 17,
        name: "Rock",
        volume_adjustments: [20, 0, -30, -30, -10, 0, 10, 20, 0, -120],
    },
    FactoryPreset {
        id: 18,
        name: "SmallSpeakers",
        volume_adjustments: [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
    },
    FactoryPreset {
        id: 19,
        name: "SpokenWord",
        volume_adjustments: [-10, -20, 10, 20, -40, -30, -50, -60, 0, -120],
    },
    FactoryPreset {
        id: 20,
        name: "TrebleBooster",
        volume_adjustments: [-20, -20, -20, -10, 10, 20, 20, 40, 0, -120],
    },
    FactoryPreset {
        id: 21,
        name: "TrebleReducer",
        volume_adjustments: [0, 0, 0, -20, -30, -60, -40, -60, 0, -120],
    },
];

/// The 6-entry legacy factory preset table: The D1101 table: six confirmed factory presets.
/// Source: `lib/src/devices/soundcore/d1101.rs`.
pub const D1101_PRESETS: [FactoryPreset; 6] = [
    FactoryPreset {
        id: 0,
        name: "SoundcoreSignature",
        volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 2,
        name: "BassBooster",
        volume_adjustments: [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
    },
    FactoryPreset {
        id: 4,
        name: "Classical",
        volume_adjustments: [30, 30, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    FactoryPreset {
        id: 5,
        name: "Podcast",
        volume_adjustments: [-30, 20, 40, 40, 30, 20, 0, -20, 0, -120],
    },
    FactoryPreset {
        id: 20,
        name: "TrebleBooster",
        volume_adjustments: [-20, -20, -20, -10, 10, 20, 20, 40, 0, -120],
    },
    FactoryPreset {
        id: 30,
        name: "VolumeBooster",
        volume_adjustments: [20, 30, 40, 50, 60, 60, 50, 40, 0, -120],
    },
];

/// The factory preset table of the model, when its legacy registration has one.
///
/// `None` for the D1301: its registration exposes no factory table, and the
/// parity matrix does not list `presetEqualizerProfile` for it.
pub fn factory_presets(model: ModelDriver) -> Option<&'static [FactoryPreset]> {
    match model {
        ModelDriver::A3004
        | ModelDriver::A3027
        | ModelDriver::A3030
        | ModelDriver::A3028
        | ModelDriver::A3029
        | ModelDriver::A3031
        | ModelDriver::A3033
        | ModelDriver::A3926
        | ModelDriver::A3930
        | ModelDriver::A3931
        | ModelDriver::A3935
        | ModelDriver::A3933
        | ModelDriver::A3939
        | ModelDriver::A3945
        | ModelDriver::A3951 => Some(&COMMON_SETTINGS_PRESETS),
        ModelDriver::A3388
        | ModelDriver::A3936
        | ModelDriver::A3947
        | ModelDriver::A3948
        | ModelDriver::A3953
        | ModelDriver::A3954
        | ModelDriver::A3955
        | ModelDriver::A3957
        | ModelDriver::A3959
        | ModelDriver::A3968
        | ModelDriver::D1202
        | ModelDriver::D1202C => Some(&COMMON_SETTINGS_TYPE_2_PRESETS),
        ModelDriver::A3005 | ModelDriver::A3035 | ModelDriver::A3062 => Some(&A3005_PRESETS),
        ModelDriver::A3040 => Some(&A3040_PRESETS),
        ModelDriver::A3330 => Some(&A3330_PRESETS),
        ModelDriver::A3876 => Some(&A3876_PRESETS),
        ModelDriver::A3944 => Some(&A3944_PRESETS),
        ModelDriver::A3952 => Some(&A3952_PRESETS),
        ModelDriver::D1101 => Some(&D1101_PRESETS),
        ModelDriver::A3116 => Some(&crate::a3116::PRESETS),
        ModelDriver::A3909 => Some(&crate::a3909::FACTORY_PRESETS),
        ModelDriver::A3949 => Some(&crate::a3949::PRESETS),
        ModelDriver::D1301 => None,
    }
}
