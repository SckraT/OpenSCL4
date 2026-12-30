# Requesting support for a new Soundcore device

Search [OpenSCL4 Issues](https://github.com/SckraT/OpenSCL4/issues) before opening a new request. Include the exact model number, firmware, OS and OpenSCL4 version/commit. The shared library includes a development model for reading the initial state packet. Review the [capture privacy notes](capture-bluetooth-logs.md#what-data-is-collected) before sharing packets or logs.

## Desktop (Slint)

Open Add Device, choose the development-information model (internally `SoundcoreDevelopment`), then select and connect the requested Bluetooth device. Its exposed settings include State Update Packet; copy that value. The development model gathers protocol information and does not establish support for controlling the device.

## Android

Add the device using the development-information model and grant the required Bluetooth permissions. Connect, open All device settings, then Device Information, and copy State Update Packet. Display names can vary by language; the internal model identifier is `SoundcoreDevelopment`.

## CLI

The public `openscl4` command runs the command line for every argument list; the `openscl4-cli` build of the same command line is the headless variant used by CI. Set `OPENSCL4_DATABASE_PATH` to an isolated database to select an isolated database instead of the default `<config>/openscl4/cli/database.sqlite`. These commands use a system-paired device:

```bash
openscl4 paired-devices add --mac-address YOUR_SOUNDCORE_DEVICE_MAC_ADDRESS --model SoundcoreDevelopment
openscl4 device --mac-address YOUR_SOUNDCORE_DEVICE_MAC_ADDRESS setting --get stateUpdatePacket --json
```
