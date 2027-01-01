# Android instrumentation on API 35 and 36

The [A3954 lifecycle test](../android/app/src/androidTest/java/io/github/sckrat/openscl4/ModularDeviceScreenLifecycleTest.kt)
exercises the Compose screen, Android device service and generated UniFFI calls against a virtual A3954.
The selected method rotates the activity both ways, recreates it and moves it through `STARTED` and
`RESUMED`. It checks a single session token and listener registration, then verifies a switch to
Normal and the return to Noise canceling on successive state revisions. A separate method in the same
class stops the activity (`CREATED`), publishes an update and checks it on resume. Run the entire class
to cover that case. Use a phone or emulator that supports application-requested rotation.

## Before the run

- Use the [pinned tools](../.build-tool-versions), JDK 21, the Gradle wrapper and the
  [Android toolchain setup](../.github/actions/install-android-build-tools/action.yml).
  Install the Rust target for the selected ABI. Record `git rev-parse HEAD`, `java -version`,
  the API level and ABI for each run. Keep serial numbers out of published logs.
- Test one device at a time on a clean English-language debug installation. The connected task installs
  and removes the debug and test packages. Use an isolated device or profile without valuable debug data.
  Leave the production application, real Bluetooth devices and system pairing untouched.
- Run the same revision on an API 35 x86_64 emulator and on API 36. For an arm64 phone, use
  `connectedArm64-v8aDebugAndroidTest`. The connected checks below require an Android runtime.

## Run the exact method first

Use Bash in `android/` with only the intended test device connected. In a separate terminal, start
`adb logcat -T 1 -v threadtime TestRunner:I AndroidRuntime:E '*:S' > lifecycle.log` in a fresh private
directory before the run and stop capture afterwards. Set `task` to match the ABI.

```bash
adb shell getprop ro.build.version.sdk
adb shell getprop ro.product.cpu.abi
task=:app:connectedX86_64DebugAndroidTest
# For an arm64 phone use task=:app:connectedArm64-v8aDebugAndroidTest
pkg=io.github.sckrat.openscl4
lifecycle=$pkg.ModularDeviceScreenLifecycleTest
method=a3954ModeCycleRotationRecreationAndBackgroundKeepOneSessionAndRestoreTheOriginalMode
./gradlew "$task" --console=plain "-Pandroid.testInstrumentationRunnerArguments.class=$lifecycle#$method"
```

Expect **1/1**, no skips, for that method on each device. If a software emulator needs more time,
pass `-Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000` and record it with the result.
Changing a timeout cannot repair a startup crash.

Save the Gradle output, `TEST-*.xml` from the current variant under
`app/build/outputs/androidTest-results/connected/` and the matching test logcat **before** the next run.
Use separate directories outside the build tree for each revision, API, ABI and filter. Keep raw logs private.
A missing report or device is a blocked check. An instrumentation crash is a failure even if Gradle once
reported zero tests as successful.

## Regression checks

Repeat with each filter separately, preserving each report. A comma-separated class filter can execute
only the first class on some runners. The connected task rejects a partial selection.

```bash
./gradlew "$task" --console=plain "-Pandroid.testInstrumentationRunnerArguments.class=$lifecycle"
./gradlew "$task" --console=plain "-Pandroid.testInstrumentationRunnerArguments.class=$pkg.ModularSystemSurfacesInstrumentedTest"
./gradlew "$task" --console=plain "-Pandroid.testInstrumentationRunnerArguments.package=$pkg.migrations"
./gradlew "$task" --console=plain "-Pandroid.testInstrumentationRunnerArguments.package=$pkg.features.modular"
```

The current suites cover three lifecycle cases, eight system-surface cases, five Room migration and
opening checks, and two generated-bridge checks with a scripted socket. The notification and widget
scenarios exercise the Hilt application and WorkManager. A standalone `openDemo()` smoke test may help
isolate a bridge failure, but cannot demonstrate rotation or one service subscription. Keep the system
battery JNI hardware check separate because the positive result depends on a real device and permissions.

## Test application and dependencies

On Android 16 the target and test APKs can use different class loaders.
[HiltTestRunner](../android/app/src/androidTest/java/io/github/sckrat/openscl4/HiltTestRunner.kt)
loads `HiltTestApplication` through the class's own loader, then initializes WorkManager.
If Compose reports a missing exception handler, the service provider `ExceptionCollectorAsService`
must be visible to the loader of `CoroutineExceptionHandler`. The [debug runtime](../android/app/build.gradle.kts)
uses the target's coroutines version and packages the test provider there. The release variant has no such dependency.

```bash
./gradlew :buildSrc:test
./gradlew :app:dependencyInsight --configuration x86_64DebugRuntimeClasspath --dependency kotlinx-coroutines-test
./gradlew :app:dependencyInsight --configuration x86_64ReleaseRuntimeClasspath --dependency kotlinx-coroutines-test
```

Use the corresponding `arm64-v8a` configuration names for the phone. Expect a match only in debug.
The [connected test check](../android/buildSrc/src/main/kotlin/io/github/sckrat/openscl4/gradle/ConnectedTestResults.kt)
requires fresh successful cases on each device and checks explicit class and method filters. The runner
options `log=true` and `listTestsForOrchestrator=true` enumerate tests without running their assertions.
The connected task rejects those options. Verify the expected case count separately for full suites
and package filters.
