//! The virtual transport used by the demonstration devices and the scenario.
//!
//! A saved demonstration device is served by the model's virtual responder
//! instead of a Bluetooth link. The responder replays the measured or legacy
//! reference state for that model and applies the documented write effects, so
//! a session on a demonstration device exercises the same [`SessionHandle`]
//! path as hardware without a radio.

use openscl4_session::{ModelDriver, SessionHandle, SessionRunner};
use openscl4_transport::ConnectTarget;
use openscl4_transport_mock::{
    VirtualA3004, VirtualA3005, VirtualA3027, VirtualA3028, VirtualA3029, VirtualA3030,
    VirtualA3031, VirtualA3033, VirtualA3035, VirtualA3040, VirtualA3062, VirtualA3116,
    VirtualA3330, VirtualA3388, VirtualA3876, VirtualA3909, VirtualA3926, VirtualA3930,
    VirtualA3931, VirtualA3933, VirtualA3935, VirtualA3936, VirtualA3939, VirtualA3944,
    VirtualA3945, VirtualA3947, VirtualA3948, VirtualA3949, VirtualA3951, VirtualA3952,
    VirtualA3953, VirtualA3955, VirtualA3957, VirtualA3959, VirtualA3968, VirtualD1101,
    VirtualD1202, VirtualD1202C, VirtualD1301, VirtualSoundcoreDevice,
};

/// Starts a virtual session for the selected model.
pub fn start(model: ModelDriver, target: ConnectTarget) -> SessionHandle {
    match model {
        ModelDriver::A3004 => SessionRunner::start(VirtualA3004, target),
        ModelDriver::A3005 => SessionRunner::start(VirtualA3005, target),
        ModelDriver::A3027 => SessionRunner::start(VirtualA3027, target),
        ModelDriver::A3028 => SessionRunner::start(VirtualA3028, target),
        ModelDriver::A3029 => SessionRunner::start(VirtualA3029, target),
        ModelDriver::A3030 => SessionRunner::start(VirtualA3030, target),
        ModelDriver::A3031 => SessionRunner::start(VirtualA3031, target),
        ModelDriver::A3033 => SessionRunner::start(VirtualA3033, target),
        ModelDriver::A3035 => SessionRunner::start(VirtualA3035, target),
        ModelDriver::A3040 => SessionRunner::start(VirtualA3040, target),
        ModelDriver::A3062 => SessionRunner::start(VirtualA3062, target),
        ModelDriver::A3116 => SessionRunner::start(VirtualA3116, target),
        ModelDriver::A3330 => SessionRunner::start(VirtualA3330, target),
        ModelDriver::A3388 => SessionRunner::start(VirtualA3388, target),
        ModelDriver::A3876 => SessionRunner::start(VirtualA3876, target),
        ModelDriver::A3909 => SessionRunner::start(VirtualA3909, target),
        ModelDriver::A3926 => SessionRunner::start(VirtualA3926, target),
        ModelDriver::A3930 => SessionRunner::start(VirtualA3930, target),
        ModelDriver::A3931 => SessionRunner::start(VirtualA3931, target),
        ModelDriver::A3933 => SessionRunner::start(VirtualA3933, target),
        ModelDriver::A3935 => SessionRunner::start(VirtualA3935, target),
        ModelDriver::A3936 => SessionRunner::start(VirtualA3936, target),
        ModelDriver::A3939 => SessionRunner::start(VirtualA3939, target),
        ModelDriver::A3944 => SessionRunner::start(VirtualA3944, target),
        ModelDriver::A3945 => SessionRunner::start(VirtualA3945, target),
        ModelDriver::A3947 => SessionRunner::start(VirtualA3947, target),
        ModelDriver::A3948 => SessionRunner::start(VirtualA3948, target),
        ModelDriver::A3949 => SessionRunner::start(VirtualA3949, target),
        ModelDriver::A3951 => SessionRunner::start(VirtualA3951, target),
        ModelDriver::A3952 => SessionRunner::start(VirtualA3952, target),
        ModelDriver::A3953 => SessionRunner::start(VirtualA3953, target),
        ModelDriver::A3954 => SessionRunner::start(VirtualSoundcoreDevice, target),
        ModelDriver::A3955 => SessionRunner::start(VirtualA3955, target),
        ModelDriver::A3957 => SessionRunner::start(VirtualA3957, target),
        ModelDriver::A3959 => SessionRunner::start(VirtualA3959, target),
        ModelDriver::A3968 => SessionRunner::start(VirtualA3968, target),
        ModelDriver::D1101 => SessionRunner::start(VirtualD1101, target),
        ModelDriver::D1202 => SessionRunner::start(VirtualD1202, target),
        ModelDriver::D1202C => SessionRunner::start(VirtualD1202C, target),
        ModelDriver::D1301 => SessionRunner::start(VirtualD1301, target),
    }
}
