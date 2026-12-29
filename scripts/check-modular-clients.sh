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
for retired in lib/src/{devices,connection_backend}{,.rs} lib/src/api/{device,session,connection,quick_presets}.rs; do
    if [[ -e "$retired" ]]; then
        echo "Retired protocol path is back: $retired" >&2
        exit 1
    fi
done

# Run each root independently. Feature unification can obscure which client requested a feature.
graph() {
    cargo tree --locked --prefix none --format '{p} [{f}]' "$@"
}

uses_legacy() {
    grep -Eq '^openscq30-lib .*\[([^],]+,)*legacy-protocol(,|\])' <<< "$1"
}

for package in openscq30-lib openscq30-cli openscq30-desktop openscq30-android; do
    tree=$(graph -p "$package")
    if uses_legacy "$tree"; then
        echo "$package enabled legacy-protocol" >&2
        exit 1
    fi
    if [[ "$package" == openscq30-cli ]] && grep -Eq '^(slint|i-slint|libcosmic|iced|winit)([-_ ]|$)' <<< "$tree"; then
        echo 'The standalone CLI pulled in a graphical dependency' >&2
        exit 1
    fi
done

# A resolution error must fail the probe, not count as a successful refusal.
probe=$(graph -p openscq30-cli --features openscq30-lib/legacy-protocol)
if ! uses_legacy "$probe"; then
    echo 'The isolation check missed a forced legacy-protocol dependency' >&2
    exit 1
fi
echo 'All four graphs are clean. The forced legacy feature was detected.'

python=${PYTHON:-python3}
"$python" -B scripts/legacy_boundary_check.py --check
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
