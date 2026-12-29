//! Factory equalizer presets from the legacy Soundcore registrations.
//!
//! Families share a preset only when its wire ID, name and all ten gains match.
//! Each table lists its own order, including gaps and non-sequential IDs.
//! The A3116 and A3909 have dedicated tables. The A3949 driver exposes the
//! type-2 table and only accepts a preset with its exact factory curve.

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
/// (`lib/src/devices/soundcore/common/modules/equalizer.rs`); the `A3909` and
/// `A3949` tables repeat the same order.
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

const fn preset(
    id: u16,
    name: &'static str,
    volume_adjustments: [i16; EQUALIZER_BANDS],
) -> FactoryPreset {
    FactoryPreset {
        id,
        name,
        volume_adjustments,
    }
}

const SOUNDCORE_SIGNATURE: FactoryPreset =
    preset(0, "SoundcoreSignature", [0, 0, 0, 0, 0, 0, 0, 0, 0, -120]);
const ACOUSTIC: FactoryPreset = preset(1, "Acoustic", [40, 10, 20, 20, 40, 40, 40, 20, 0, -120]);
const BASS_BOOSTER: FactoryPreset = preset(2, "BassBooster", [40, 30, 10, 0, 0, 0, 0, 0, 0, -120]);
const BASS_REDUCER: FactoryPreset =
    preset(3, "BassReducer", [-40, -30, -10, 0, 0, 0, 0, 0, 0, -120]);
const CLASSICAL: FactoryPreset = preset(4, "Classical", [30, 30, -20, -20, 0, 20, 30, 40, 0, -120]);
const PODCAST: FactoryPreset = preset(5, "Podcast", [-30, 20, 40, 40, 30, 20, 0, -20, 0, -120]);
const DANCE: FactoryPreset = preset(6, "Dance", [20, -30, -10, 10, 20, 20, 10, -30, 0, -120]);
const DEEP: FactoryPreset = preset(7, "Deep", [20, 10, 30, 30, 20, -20, -40, -50, 0, -120]);
const ELECTRONIC: FactoryPreset =
    preset(8, "Electronic", [30, 20, -20, 20, 10, 20, 30, 30, 0, -120]);
const FLAT: FactoryPreset = preset(9, "Flat", [-20, -20, -10, 0, 0, 0, -20, -20, 0, -120]);
const HIP_HOP: FactoryPreset = preset(10, "HipHop", [20, 30, -10, -10, 20, -10, 20, 30, 0, -120]);
const JAZZ: FactoryPreset = preset(11, "Jazz", [20, 20, -20, -20, 0, 20, 30, 40, 0, -120]);
const LATIN: FactoryPreset = preset(12, "Latin", [0, 0, -20, -20, -20, 0, 30, 50, 0, -120]);
const LOUNGE: FactoryPreset = preset(13, "Lounge", [-10, 20, 40, 30, 0, -20, 20, 10, 0, -120]);
const PIANO: FactoryPreset = preset(14, "Piano", [0, 30, 30, 20, 40, 50, 30, 40, 0, -120]);
const POP: FactoryPreset = preset(15, "Pop", [-10, 10, 30, 30, 10, -10, -20, -30, 0, -120]);
const RNB: FactoryPreset = preset(16, "RnB", [60, 20, -20, -20, 20, 30, 30, 40, 0, -120]);
const ROCK_COMMON: FactoryPreset = preset(17, "Rock", [30, 20, -10, -10, 10, 30, 30, 30, 0, -120]);
const SMALL_SPEAKERS: FactoryPreset = preset(
    18,
    "SmallSpeakers",
    [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
);
const SPOKEN_WORD: FactoryPreset = preset(
    19,
    "SpokenWord",
    [-30, -20, 10, 20, 20, 10, 0, -30, 0, -120],
);
const TREBLE_BOOSTER: FactoryPreset = preset(
    20,
    "TrebleBooster",
    [-20, -20, -20, -10, 10, 20, 20, 40, 0, -120],
);
const TREBLE_REDUCER: FactoryPreset = preset(
    21,
    "TrebleReducer",
    [0, 0, 0, -20, -30, -40, -40, -60, 0, -120],
);
const ROCK_TYPE_2: FactoryPreset = preset(17, "Rock", [30, 20, -10, -10, 10, 30, 40, 50, 0, -120]);

const A3005_BASS_BOOSTER: FactoryPreset =
    preset(0x7e7e, "BassBooster", [40, 30, 10, 0, 0, 0, 0, 0, 0, -120]);

const BALANCED: FactoryPreset = preset(1, "Balanced", [53, -21, -9, -16, 12, -39, -32, 2, 0, -120]);

const A3876_SPOKEN_WORD: FactoryPreset =
    preset(5, "SpokenWord", [-30, 20, 40, 40, 30, 20, 0, -20, 0, -120]);
const A3876_PODCAST: FactoryPreset =
    preset(19, "Podcast", [-30, -20, 10, 20, 20, 10, 0, -30, 0, -120]);
const A3876_TREBLE_BOOSTER: FactoryPreset = preset(
    20,
    "TrebleBooster",
    [0, 0, -20, 0, -10, -50, 50, 10, 0, -120],
);

const VOLUME_BOOSTER: FactoryPreset = preset(
    30,
    "VolumeBooster",
    [20, 30, 40, 50, 60, 60, 50, 40, 0, -120],
);

const A3944_BASS_BOOSTER: FactoryPreset = preset(
    2,
    "BassBooster",
    [50, 50, 30, 10, 10, 20, -10, -20, 0, -120],
);

const A3952_ACOUSTIC: FactoryPreset =
    preset(1, "Acoustic", [30, -10, 0, 0, 20, 10, 10, -10, 0, -120]);
const A3952_BASS_BOOSTER: FactoryPreset =
    preset(2, "BassBooster", [50, 30, 10, 0, 0, -10, -10, -10, 0, -120]);
const A3952_CLASSICAL: FactoryPreset =
    preset(4, "Classical", [30, 20, -30, -30, -10, 0, 10, 20, 0, -120]);
const A3952_PODCAST: FactoryPreset =
    preset(5, "Podcast", [-40, 10, 30, 0, -40, -40, -30, -60, 0, -120]);
const A3952_ELECTRONIC: FactoryPreset =
    preset(8, "Electronic", [30, 10, -30, 10, 0, 0, 10, 10, 0, -120]);
const A3952_JAZZ: FactoryPreset = preset(11, "Jazz", [10, 20, -20, -20, 0, 0, 10, 20, 0, -120]);
const A3952_LATIN: FactoryPreset =
    preset(12, "Latin", [-10, 0, -20, -20, -20, -20, 10, 30, 0, -120]);
const A3952_LOUNGE: FactoryPreset = preset(13, "Lounge", [-20, 20, 40, 30, 0, -30, 10, 0, 0, -120]);
const A3952_PIANO: FactoryPreset = preset(14, "Piano", [0, 0, 0, -30, -10, -40, -30, -60, 0, -120]);
const A3952_RNB: FactoryPreset = preset(16, "RnB", [40, 0, -40, -40, 0, 0, 0, 10, 0, -120]);
const A3952_ROCK: FactoryPreset = preset(17, "Rock", [20, 0, -30, -30, -10, 0, 10, 20, 0, -120]);
const A3952_SPOKEN_WORD: FactoryPreset = preset(
    19,
    "SpokenWord",
    [-10, -20, 10, 20, -40, -30, -50, -60, 0, -120],
);
const A3952_TREBLE_REDUCER: FactoryPreset = preset(
    21,
    "TrebleReducer",
    [0, 0, 0, -20, -30, -60, -40, -60, 0, -120],
);

/// The 22-entry legacy factory preset table: `common_settings()`.
///
/// The `A3004`, `A3027`/`A3030`, `A3028`/`A3029`, `A3031`, `A3033`, `A3926`,
/// `A3930`, `A3931`/`A3935`, `A3933`/`A3939`, `A3945` and `A3951` share it.
/// Source: `lib/src/devices/soundcore/common/modules/equalizer.rs`.
pub const COMMON_SETTINGS_PRESETS: [FactoryPreset; 22] = [
    SOUNDCORE_SIGNATURE,
    ACOUSTIC,
    BASS_BOOSTER,
    BASS_REDUCER,
    CLASSICAL,
    PODCAST,
    DANCE,
    DEEP,
    ELECTRONIC,
    FLAT,
    HIP_HOP,
    JAZZ,
    LATIN,
    LOUNGE,
    PIANO,
    POP,
    RNB,
    ROCK_COMMON,
    SMALL_SPEAKERS,
    SPOKEN_WORD,
    TREBLE_BOOSTER,
    TREBLE_REDUCER,
];

/// The 22-entry legacy factory preset table: `common_settings_type_2()`.
///
/// The `A3388`, `A3936`, `A3947`, `A3948`, `A3953`, `A3954`, `A3955`,
/// `A3957`, `A3959`, `A3968`, `D1202` and `D1202C` share it. It differs from
/// the common table in the `Rock` curve (bands 6 and 7).
/// Source: `lib/src/devices/soundcore/common/modules/equalizer.rs`.
pub const COMMON_SETTINGS_TYPE_2_PRESETS: [FactoryPreset; 22] = [
    SOUNDCORE_SIGNATURE,
    ACOUSTIC,
    BASS_BOOSTER,
    BASS_REDUCER,
    CLASSICAL,
    PODCAST,
    DANCE,
    DEEP,
    ELECTRONIC,
    FLAT,
    HIP_HOP,
    JAZZ,
    LATIN,
    LOUNGE,
    PIANO,
    POP,
    RNB,
    ROCK_TYPE_2,
    SMALL_SPEAKERS,
    SPOKEN_WORD,
    TREBLE_BOOSTER,
    TREBLE_REDUCER,
];

/// The 22-entry Q11i, Life A2 NC and C50i table: the common presets without
/// the standard `BassBooster` and with the model's own `0x7e7e` `BassBooster`
/// at the end. Source: `lib/src/devices/soundcore/a3005.rs`, whose module the
/// `A3035` and `A3062` registrations copy entry for entry.
pub const A3005_PRESETS: [FactoryPreset; 22] = [
    SOUNDCORE_SIGNATURE,
    ACOUSTIC,
    BASS_REDUCER,
    CLASSICAL,
    PODCAST,
    DANCE,
    DEEP,
    ELECTRONIC,
    FLAT,
    HIP_HOP,
    JAZZ,
    LATIN,
    LOUNGE,
    PIANO,
    POP,
    RNB,
    ROCK_TYPE_2,
    SMALL_SPEAKERS,
    SPOKEN_WORD,
    TREBLE_BOOSTER,
    TREBLE_REDUCER,
    A3005_BASS_BOOSTER,
];

/// The 21-entry Space A40 table: the `A3005` entries without the extra
/// `BassBooster`. Source:
/// `lib/src/devices/soundcore/a3040/modules/equalizer.rs`.
pub const A3040_PRESETS: [FactoryPreset; 21] = [
    SOUNDCORE_SIGNATURE,
    ACOUSTIC,
    BASS_REDUCER,
    CLASSICAL,
    PODCAST,
    DANCE,
    DEEP,
    ELECTRONIC,
    FLAT,
    HIP_HOP,
    JAZZ,
    LATIN,
    LOUNGE,
    PIANO,
    POP,
    RNB,
    ROCK_TYPE_2,
    SMALL_SPEAKERS,
    SPOKEN_WORD,
    TREBLE_BOOSTER,
    TREBLE_REDUCER,
];

/// The 1-entry C30i table: one confirmed factory preset.
/// Source: `lib/src/devices/soundcore/a3330.rs`.
pub const A3330_PRESETS: [FactoryPreset; 1] = [SOUNDCORE_SIGNATURE];

/// The 22-entry `A3876` table: the common names with the model's own
/// `Balanced`, `SpokenWord`/`Podcast` and `VolumeBooster` entries.
/// Source: `lib/src/devices/soundcore/a3876.rs`.
pub const A3876_PRESETS: [FactoryPreset; 22] = [
    SOUNDCORE_SIGNATURE,
    BALANCED,
    BASS_BOOSTER,
    CLASSICAL,
    A3876_SPOKEN_WORD,
    DANCE,
    DEEP,
    ELECTRONIC,
    FLAT,
    HIP_HOP,
    JAZZ,
    LATIN,
    LOUNGE,
    PIANO,
    POP,
    RNB,
    ROCK_TYPE_2,
    SMALL_SPEAKERS,
    A3876_PODCAST,
    A3876_TREBLE_BOOSTER,
    TREBLE_REDUCER,
    VOLUME_BOOSTER,
];

/// The 22-entry `A3944` table: the common presets with the model's own
/// `BassBooster` and the type-2 `Rock` curve. Source:
/// `lib/src/devices/soundcore/a3944.rs`.
pub const A3944_PRESETS: [FactoryPreset; 22] = [
    SOUNDCORE_SIGNATURE,
    ACOUSTIC,
    A3944_BASS_BOOSTER,
    BASS_REDUCER,
    CLASSICAL,
    PODCAST,
    DANCE,
    DEEP,
    ELECTRONIC,
    FLAT,
    HIP_HOP,
    JAZZ,
    LATIN,
    LOUNGE,
    PIANO,
    POP,
    RNB,
    ROCK_TYPE_2,
    SMALL_SPEAKERS,
    SPOKEN_WORD,
    TREBLE_BOOSTER,
    TREBLE_REDUCER,
];

/// The 22-entry Liberty 3 Pro table: the model's own curves for most common
/// names. Source: `lib/src/devices/soundcore/a3952.rs`.
pub const A3952_PRESETS: [FactoryPreset; 22] = [
    SOUNDCORE_SIGNATURE,
    A3952_ACOUSTIC,
    A3952_BASS_BOOSTER,
    BASS_REDUCER,
    A3952_CLASSICAL,
    A3952_PODCAST,
    DANCE,
    DEEP,
    A3952_ELECTRONIC,
    FLAT,
    HIP_HOP,
    A3952_JAZZ,
    A3952_LATIN,
    A3952_LOUNGE,
    A3952_PIANO,
    POP,
    A3952_RNB,
    A3952_ROCK,
    SMALL_SPEAKERS,
    A3952_SPOKEN_WORD,
    TREBLE_BOOSTER,
    A3952_TREBLE_REDUCER,
];

/// The 6-entry `D1101` table: six confirmed factory presets.
/// Source: `lib/src/devices/soundcore/d1101.rs`.
pub const D1101_PRESETS: [FactoryPreset; 6] = [
    SOUNDCORE_SIGNATURE,
    BASS_BOOSTER,
    CLASSICAL,
    PODCAST,
    TREBLE_BOOSTER,
    VOLUME_BOOSTER,
];

/// The factory preset table of the model, when its legacy registration has one.
///
/// `None` for the `D1301`: its registration exposes no factory table, and the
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
