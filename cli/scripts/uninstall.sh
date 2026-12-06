#!/usr/bin/env bash
set -euo pipefail

install_path="$1"

echo Removing binary
rm "$install_path/bin/openscl4-cli" || true
echo Removing man page
rm "$install_path/share/man/man1/openscl4-cli.1.gz" || true
echo Removing bash completions
rm "$install_path/share/bash-completions/completions/openscl4-cli" || true
echo Removing fish completions
rm "$install_path/share/fish/completions/openscl4-cli.fish" || true
echo Removing zsh completions
rm "$install_path/share/zsh/site-functions/_openscl4-cli" || true
