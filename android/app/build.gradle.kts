import com.android.build.gradle.internal.tasks.DeviceProviderInstrumentTestTask
import dagger.hilt.android.plugin.util.capitalize
import io.github.sckrat.openscl4.gradle.CopyNativeLibTask
import io.github.sckrat.openscl4.gradle.GenerateUniffiBindingsTask
import io.github.sckrat.openscl4.gradle.prepareConnectedTests
import io.github.sckrat.openscl4.gradle.requireConnectedTestsRan
import java.io.FileInputStream
import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.plugin.compose)
    alias(libs.plugins.google.devtools.ksp)
    alias(libs.plugins.dagger.hilt.android)
    alias(libs.plugins.kotlin.serialization)
    id("kotlin-parcelize")
}

val keystorePropertiesFile: File = rootProject.file("openscl4-keystore.properties")
val keystoreProperties = Properties()
val signRelease = keystorePropertiesFile.exists() && providers.gradleProperty("openscl4Unsigned").orNull != "true"
if (signRelease) {
    keystoreProperties.load(FileInputStream(keystorePropertiesFile))
}

data class ABI(val android: String, val rust: String)

val abis = listOf(
    ABI(android = "armeabi-v7a", rust = "armv7-linux-androideabi"),
    ABI(android = "arm64-v8a", rust = "aarch64-linux-android"),
    ABI(android = "x86", rust = "i686-linux-android"),
    ABI(android = "x86_64", rust = "x86_64-linux-android"),
)
val gradleToCargoProfiles = mapOf(
    "debug" to "debug",
    "release" to "release-android",
)

val workspaceRoot = rootProject.projectDir.parentFile
val packageSection = workspaceRoot.resolve("Cargo.toml").readText()
    .substringAfter("[workspace.package]").substringBefore("\n[")
val productVersion = Regex("(?m)^version\\s*=\\s*\"(\\d+)\\.(\\d+)\\.(\\d+)\"")
    .find(packageSection) ?: error("Cargo.toml must contain a numeric product version")
val (majorVersion, minorVersion, patchVersion) = productVersion.destructured
val versionParts = listOf(majorVersion, minorVersion, patchVersion).map(String::toInt)
require(versionParts[0] <= 2000 && versionParts[1] < 1000 && versionParts[2] < 1000)
val buildTools = workspaceRoot.resolve(".build-tool-versions").readLines()
    .filter(String::isNotBlank).associate { line -> line.split(' ', limit = 2).let { it[0] to it[1] } }

android {
    signingConfigs {
        if (signRelease) {
            create("release") {
                storeFile = file(keystoreProperties["storeFile"] as String)
                storePassword = keystoreProperties["storePassword"] as String
                keyPassword = keystoreProperties["keyPassword"] as String
                keyAlias = keystoreProperties["keyAlias"] as String
            }
        }
    }
    namespace = "io.github.sckrat.openscl4"
    compileSdk = buildTools.getValue("android-sdk").toInt()
    buildToolsVersion = buildTools.getValue("android-build-tools")

    defaultConfig {
        applicationId = "io.github.sckrat.openscl4"
        minSdk = 26
        targetSdk = buildTools.getValue("android-sdk").toInt()
        versionCode = versionParts[0] * 1_000_000 + versionParts[1] * 1_000 + versionParts[2]
        versionName = "$majorVersion.$minorVersion.$patchVersion"

        testInstrumentationRunner = "io.github.sckrat.openscl4.HiltTestRunner"
        vectorDrawables {
            useSupportLibrary = true
        }
    }

    flavorDimensions += "abi"
    productFlavors {
        abis.forEach { abi ->
            create(abi.android) {
                val buildMachineArch = System.getProperty("os.arch")
                // since isDefault is only relevant for Android Studio, set it such that it matches the architecture of
                // an android emulator running on the same machine.
                isDefault = abi.android == when (buildMachineArch) {
                    "arm" -> "armeabi-v7a"
                    "aarch64" -> "arm64-v8a"
                    "x86" -> "x86"
                    "amd64" -> "x86_64"
                    else -> null
                }
                dimension = "abi"
                ndk {
                    abiFilters.clear()
                    abiFilters.add(abi.android)
                }
            }
        }
    }

    sourceSets {
        getByName("main") {}
        getByName("test") {
            resources.directories.add("../../lib/tests/fixtures")
        }
        getByName("androidTest") {
            assets.directories += "$projectDir/schemas"
        }
    }

    buildTypes {
        named("debug") {
            applicationIdSuffix = ".debug"
            isDebuggable = true
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }

        named("release") {
            isDebuggable = false
            isMinifyEnabled = true
            isShrinkResources = true
            isCrunchPngs = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            if (signRelease) {
                signingConfig = signingConfigs["release"]
            }
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    ndkVersion = buildTools.getValue("ndk")
    packaging {
        resources {
            excludes += "/META-INF/*"
        }
    }
    androidResources {
        @Suppress("UnstableApiUsage")
        generateLocaleConfig = true
    }
    testOptions {
        // Robolectric runs the Room quick-preset DAO tests on the host JVM.
        unitTests.isIncludeAndroidResources = true
    }
}

ksp {
    arg("room.schemaLocation", "$projectDir/schemas")
}

dependencies {
    implementation(libs.kotlinx.serialization.json)

    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.service)

    // Compose
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.appcompat)
    androidTestImplementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    // Material Design 3
    implementation(libs.androidx.compose.material3)
    // Android Studio Preview support
    implementation(libs.androidx.compose.ui.tooling.preview)
    debugImplementation(libs.androidx.compose.ui.tooling)
    // UI Tests
    androidTestImplementation(libs.androidx.compose.ui.test.junit4)
    debugImplementation(libs.androidx.compose.ui.test.manifest)
    // On API 36 the target's CoroutineExceptionHandler loader cannot see providers in the test APK.
    // Keep the collector beside its loader in debug only, aligned by the target's coroutines BOM.
    debugRuntimeOnly("org.jetbrains.kotlinx:kotlinx-coroutines-test")
    testImplementation(platform(libs.androidx.compose.bom))
    testImplementation(libs.androidx.compose.ui.test.junit4)
    // Optional - Integration with activities
    implementation(libs.androidx.activity.compose)
    // Optional - Integration with ViewModels
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    // Compose navigation
    implementation(libs.androidx.navigation.compose)

    implementation(libs.androidx.work)

    implementation(libs.androidx.glance.appwidget)
    implementation(libs.androidx.glance.material3)

    implementation(libs.accompanist.permissions)

    implementation(libs.androidx.room.runtime)
    implementation(libs.androidx.room.ktx)
    annotationProcessor(libs.androidx.room.compiler)
    ksp(libs.androidx.room.compiler)
    androidTestImplementation(libs.androidx.room.testing)

    implementation(libs.jna) {
        artifact {
            type = "aar"
        }
    }

    implementation(libs.dagger.hilt.android)
    ksp(libs.dagger.hilt.android.compiler)
    implementation(libs.androidx.hilt.navigationCompose)

    // For instrumentation tests
    androidTestImplementation(libs.dagger.hilt.android.testing)
    kspAndroidTest(libs.dagger.hilt.android.compiler)

    // For local unit tests
    testImplementation(libs.dagger.hilt.android.testing)
    kspTest(libs.dagger.hilt.android.compiler)

    testImplementation(libs.junit)
    testRuntimeOnly(libs.jna)

    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.core.ktx)

    testImplementation(libs.mockk)
//    androidTestImplementation(libs.mockk.android)
    androidTestImplementation(libs.androidx.runner)
    androidTestImplementation(libs.androidx.core.ktx)
    androidTestImplementation(libs.androidx.rules)
    androidTestImplementation(libs.androidx.junit)
    androidTestImplementation(libs.androidx.espresso.core)
    androidTestImplementation(libs.androidx.uiautomator)

    testImplementation(libs.kotlinx.coroutines.test)
    testImplementation(kotlin("reflect"))
    androidTestImplementation(kotlin("reflect"))
}

val rustProjectDir: File = layout.projectDirectory.asFile.parentFile
val rustWorkspaceDir: File = rustProjectDir.parentFile
val cargoTargetDirectory: File = rustWorkspaceDir.resolve("target")

val buildHostNativeForTests = tasks.register<Exec>("buildHostNativeForTests") {
    workingDir = rustWorkspaceDir
    commandLine("cargo", "build", "--locked", "-p", "openscl4-android")
}

tasks.withType<Test>().configureEach {
    dependsOn(buildHostNativeForTests)
    inputs.files(
        fileTree(cargoTargetDirectory.resolve("debug")) {
            include("openscl4_android.dll", "libopenscl4_android.so", "libopenscl4_android.dylib")
        },
    ).withPropertyName("hostNativeLibrary")
    systemProperty("jna.library.path", cargoTargetDirectory.resolve("debug").absolutePath)
}

// Robolectric loads the host UniFFI library inside its own sandbox classloader; a
// plain-JVM modular session in the same process cannot reach the virtual device
// afterwards. Run the Robolectric test class in its own test JVM so the native
// session tests that share the worker are unaffected.
val robolectricClasses = listOf(
    "*MigratedRoomQuickPresetSlotTest",
    "*ClosedModeSystemSurfacesRobolectricTest",
    "*LdacTileServicePhoneLinkTest",
    "*AndroidPhoneLinkMonitorTest",
    "*ModularA3028A3029RobolectricTest",
    "*ModularA3951SubmodesRobolectricTest",
    "*DeviceServiceTaskRemovalTest",
    "*DeviceServiceForegroundNotificationTest",
    "*ModularOverviewSystemBatteryRobolectricTest",
    "*StoredPresetSelectionRobolectricTest",
    "*ProfileExportRobolectricTest",
    "*SoundSettingEditorRobolectricTest",
)

val robolectricTest = tasks.register<Test>("testX86_64DebugUnitTestRobolectric") {
    description = "Runs the app's Robolectric host-JVM tests."
    group = "verification"
    filter {
        robolectricClasses.forEach { includeTestsMatching(it) }
    }
}

afterEvaluate {
    val unitTest = tasks.named<Test>("testX86_64DebugUnitTest")
    robolectricTest.configure {
        testClassesDirs = unitTest.get().testClassesDirs
        classpath = unitTest.get().classpath
    }
    unitTest.configure {
        dependsOn(robolectricTest)
        filter {
            robolectricClasses.forEach { excludeTestsMatching(it) }
        }
    }
}

// A connected run whose instrumentation crashes before the first test otherwise succeeds with zero tests.
tasks.withType<DeviceProviderInstrumentTestTask>().configureEach {
    val resultsDirectory = resultsDir
    val prefix = "android.testInstrumentationRunnerArguments."
    val requestedClasses = providers.gradleProperty("${prefix}class")
    val logOnly = providers.gradleProperty("${prefix}log")
    val listForOrchestrator = providers.gradleProperty("${prefix}listTestsForOrchestrator")
    outputs.upToDateWhen { false }
    doFirst {
        prepareConnectedTests(
            resultsDirectory.get().asFile,
            logOnly = logOnly.orNull.toBoolean(),
            listForOrchestrator = listForOrchestrator.orNull.toBoolean(),
        )
    }
    doLast { requireConnectedTestsRan(resultsDirectory.get().asFile, requestedClasses.orNull) }
}

gradleToCargoProfiles.forEach { (gradleBuildProfile, cargoProfile) ->
    abis.forEach { abi ->
        // Build with cargo
        tasks.register<Exec>("cargo-build-$gradleBuildProfile-${abi.android}") {
            description = "Building core for $gradleBuildProfile-${abi.android}"
            workingDir = rustProjectDir
            doFirst {
                val localSdk = Properties().apply {
                    rootProject.file("local.properties").takeIf(File::exists)?.inputStream()?.use { load(it) }
                }.getProperty("sdk.dir")
                val sdk = System.getenv("ANDROID_HOME") ?: System.getenv("ANDROID_SDK_ROOT") ?: localSdk
                    ?: error("Set ANDROID_HOME or sdk.dir to the Android SDK")
                val ndk = File(sdk).resolve("ndk/${buildTools.getValue("ndk")}")
                check(ndk.resolve("source.properties").isFile) { "Install pinned NDK ${buildTools.getValue("ndk")}" }
                environment("ANDROID_NDK_HOME", ndk.absolutePath)
                environment("ANDROID_NDK_ROOT", ndk.absolutePath)
            }
            commandLine(
                "cargo",
                "ndk",
                "--target",
                abi.rust,
                "--platform",
                "26",
                "build",
                "--locked",
                "--profile",
                if (cargoProfile == "debug") "dev" else cargoProfile,
            )
        }

        val copyNativeLibTask = tasks.register<CopyNativeLibTask>("rust-deploy-$gradleBuildProfile-${abi.android}") {
            dependsOn("cargo-build-$gradleBuildProfile-${abi.android}")
            description = "Copy rust libs for ($gradleBuildProfile-${abi.android}) to jniLibs"
            this.gradleBuildProfile = gradleBuildProfile
            this.cargoProfile = cargoProfile
            this.inputFile = File("$cargoTargetDirectory/${abi.rust}/$cargoProfile/libopenscl4_android.so")
            this.androidAbi = abi.android
            this.outputDirectory =
                layout.buildDirectory.get().asFile.resolve(
                    "generated/native/$gradleBuildProfile-${abi.android}/jniLibs",
                )
        }

        val generateTask =
            tasks.register<GenerateUniffiBindingsTask>("generate-uniffi-bindings-$gradleBuildProfile-${abi.android}") {
                dependsOn("cargo-build-$gradleBuildProfile-${abi.android}")
                description = "Generate kotlin bindings using uniffi-bindgen"
                this.rustWorkspaceDirectory = rustWorkspaceDir
                this.nativeLibraryFile.set(
                    cargoTargetDirectory.resolve("${abi.rust}/$cargoProfile/libopenscl4_android.so"),
                )
                this.uniffiConfigFile.set(rustProjectDir.resolve("uniffi.toml"))
                this.outputDirectory = layout.buildDirectory.get().asFile
                    .resolve("generated/source/uniffi/${abi.android}${gradleBuildProfile.capitalize()}/java")
            }

        androidComponents {
            onVariants(
                selector()
                    .withBuildType(gradleBuildProfile)
                    .withFlavor("abi" to abi.android),
            ) { variant ->
                variant.sources.kotlin!!.addGeneratedSourceDirectory(
                    generateTask,
                    GenerateUniffiBindingsTask::outputDirectory,
                )
                variant.sources.jniLibs!!.addGeneratedSourceDirectory(
                    copyNativeLibTask,
                    CopyNativeLibTask::outputDirectory,
                )
            }
        }
    }
}
