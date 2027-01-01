# Desktop UIA screenshot archive

[Search the index](screenshots.csv) by full repository path. The image revision for **every** row is
`c21232befddb64b595785837c6a867d760cdddca`. Browse the [main series](https://github.com/SckraT/OpenSCL4/tree/c21232befddb64b595785837c6a867d760cdddca/docs/images)
or the [tray rerun](https://github.com/SckraT/OpenSCL4/tree/c21232befddb64b595785837c6a867d760cdddca/docs/evidence/446-b5b2b000).
These links remain available while the repository retains that history. They have no CI artifact expiry.

The main series has 2,168 paths totaling 303,495,305 bytes (289.44 MiB), including 680 byte-for-byte repeats.
The five tray rerun files have the same names as earlier captures in the main series and different contents.
The six release images used in the README stay in `docs/images/`. Removing working copies leaves Git history intact.

## Find a capture

1. Expand the report's language and scenario placeholders or search the index by prefix. For instance, the
   [English log](304-app-check-en-uia.txt) records `saved 304-controls-en.png` for `304-<name>-<language>.png`.
   The [corresponding image](https://github.com/SckraT/OpenSCL4/blob/c21232befddb64b595785837c6a867d760cdddca/docs/images/304-controls-en.png)
   uses `docs/images/` followed by that filename. Replace the path after the commit in this URL to open any other row.
2. Use the report to select the directory. The [tray report](https://github.com/SckraT/OpenSCL4/blob/8deca0437a59418d61a0ba61cec79b4a14c41895/docs/evidence/446-tray-panel-acceptance.md) distinguishes the
   `d0b48a3ed` run in `docs/images/` from the `b5b2b000e` rerun in `docs/evidence/446-b5b2b000/`.
   The [About links](../model-parity-wave1.md) use `parity-wave1-`. The earlier `wave1-` series is separate.
3. Some early logs list more images than were retained. For the [first window](https://github.com/SckraT/OpenSCL4/blob/8deca0437a59418d61a0ba61cec79b4a14c41895/docs/evidence/272-app-check-en-uia.txt)
   and [integration](https://github.com/SckraT/OpenSCL4/blob/8deca0437a59418d61a0ba61cec79b4a14c41895/docs/evidence/integration-1.3-en-uia.txt) runs, `en-devices.png` became `appwindow-devices-en.png`
   and `integration-1.3-devices-en.png` respectively. In the [settings run](https://github.com/SckraT/OpenSCL4/blob/8deca0437a59418d61a0ba61cec79b4a14c41895/docs/evidence/299-app-check-en-uia.txt),
   `en-settings.png` became `app-settings-en.png` and `en-saved-config-overview.png` became
   `app-settings-saved-config-overview-en.png`. The same rules apply to Russian.

Each row gives the product source (`run_revision`), the basis for identifying it and the SHA-256 of the PNG bytes.
`recorded` uses the revision named by the run log or acceptance report, including the
[before image](https://github.com/SckraT/OpenSCL4/blob/8deca0437a59418d61a0ba61cec79b4a14c41895/docs/evidence/344-equalizer-bounds.md) from `345b4ddc2`. A local integration commit can identify the build
even if the commit is unavailable in a new clone.

`inferred` marks 284 captures whose logs lack a build revision. The source reference comes from the
commit carrying the scenario and captures (`appwindow-`, `app-settings-` and `integration-1.3-`) or the
source immediately before the evidence update (`321-`, `parity-wave1-` and `parity-wave3-`). These references
cannot independently establish the executable used in those runs.

## Verify the archive

From a clone containing the image revision, run the following command. It compares all paths and checksums
against Git objects without restoring files. In a shallow clone, fetch that revision first with
`git fetch --depth=1 origin c21232befddb64b595785837c6a867d760cdddca`. Ordinary unit tests verify the frozen
index and report links offline and exercise missing and changed files in a temporary Git repository.

```sh
python -B scripts/check_screenshots.py
```

## New runs

Both Windows UIA scripts write each run to a fresh ignored `.local/uia/<run>` directory. An explicit
`-OutDir` keeps its exact destination. Keep the results locally through review. Check captures and logs
for private information before sharing. Publish bulk PNGs as a run artifact when sharing is needed.
Request 30 days of retention, subject to the host limit. Record the run URL, artifact name, access
requirements and actual expiry date in the acceptance report. For local-only evidence record the retention
period and how to reproduce the run.

For a lasting example, select the smallest useful set during review. Commit only those images with a
descriptive path and record the full image commit permalink, tested source revision and SHA-256 in the report.
Keep the historical index frozen. A reviewer can open the permalink and download the original even after
the bulk artifact expires.
