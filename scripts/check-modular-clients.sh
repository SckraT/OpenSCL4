#!/usr/bin/env bash
# Run from the repository root. Test the committed tree, never the developer's data.
set -euo pipefail

root=$PWD
temp_root=$(cd "${TMPDIR:-/tmp}" && pwd -P)
work=$(mktemp -d "$temp_root/openscl4-clients.XXXXXXXX")
cleanup() {
    cd "$root" || return 1
    if [[ "$work" == "$temp_root"/openscl4-clients.???????? ]]; then
        rm -rf -- "$work"
    fi
}
trap cleanup EXIT
git archive HEAD | tar -xf - -C "$work"
cd "$work"

# Test the shipped tree. Filtering drivers out of the archive would hide a reintroduction.
for retired in gui lib-has lib-macros \
    lib/src/{devices,connection_backend}{,.rs} lib/src/api/{device,session,connection,quick_presets}.rs \
    android/src/api{,.rs} desktop/src/controller{,.rs}; do
    if [[ -e "$retired" ]]; then
        echo "Retired protocol path is back: $retired" >&2
        exit 1
    fi
done

python=${PYTHON:-python3}
"$python" -B scripts/legacy_boundary_check.py --check
"$python" -B scripts/check_cargo_boundaries.py
"$python" -B scripts/model_parity_android.py --check --strict
"$python" -B scripts/model_parity_surfaces.py --check
# Includes the historical provenance and the empty exception register tests.
"$python" -B -m unittest discover -s scripts/tests

cargo check --locked -p openscq30-android --all-targets
cargo test --locked -p openscq30-lib --no-default-features
cargo check --locked -p openscq30-lib --all-targets --all-features
# Includes the virtual device list-settings and setting --json contracts.
cargo test --locked -p openscq30-cli
dbus-run-session -- cargo test --locked -p openscq30-desktop
cargo run --locked -q -p openscq30-cli --bin openscl4-cli -- list-models --json > models.json
"$python" -B scripts/check-model-catalog.py models.json
