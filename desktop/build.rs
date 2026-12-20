#[cfg(windows)]
#[path = "build_support.rs"]
mod build_support;

fn main() {
    // translations are plain msgids, without the component as their context
    let mut config = slint_build::CompilerConfiguration::new()
        .with_style("material".into())
        .with_bundled_translations(concat!(env!("CARGO_MANIFEST_DIR"), "/translations"))
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    // The accessibility tests in src/accessibility.rs read the shared primitives through the element tree Slint also
    // hands to an accessibility adapter. The `slint!` probes there are expanded by the macro during this crate's
    // compilation, so the compiler's element debug info must be enabled for rustc: the tests' tree queries need the
    // element counts it emits. The window's own compilation units are expanded by this build script, whose compiler
    // reads `SLINT_EMIT_DEBUG_INFO` from its own environment, so the debug-info option is set here as well: a debug
    // window keeps element ids, type names and accessible labels the element-tree tests query. Release builds ship
    // without it and keep the window's size.
    if std::env::var("PROFILE").as_deref() != Ok("release") {
        println!("cargo:rustc-env=SLINT_EMIT_DEBUG_INFO=1");
        config = config.with_debug_info(true);
    }
    // Slint creates a window adapter for the tray if its compilation unit also exports a window.
    let tray_output =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("tray.rs");
    let tray_dependencies = slint_build::compile_with_output_path(
        concat!(env!("CARGO_MANIFEST_DIR"), "/ui/tray.slint"),
        tray_output,
        config.clone(),
    )
    .expect("the tray should compile");
    for path in tray_dependencies {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    // The tray panel is a separate root component with its own Theme and translations, so it compiles as its own
    // unit like the tray menu. W7 embeds the same slint file into the window it places, or sets this unit's globals.
    let tray_panel_output =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("tray_panel.rs");
    let tray_panel_dependencies = slint_build::compile_with_output_path(
        concat!(env!("CARGO_MANIFEST_DIR"), "/ui/tray_panel.slint"),
        tray_panel_output,
        config.clone(),
    )
    .expect("the tray panel should compile");
    for path in tray_panel_dependencies {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    // The frameless window wrapper is its own unit: a unit exporting a Window only generates code for its window
    // components, so the standalone `TrayPanel` must stay in the unit above. This unit imports the panel and
    // re-exports its Theme/PaletteChoice globals.
    let tray_panel_window_output =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("tray_panel_window.rs");
    let tray_panel_window_dependencies = slint_build::compile_with_output_path(
        concat!(env!("CARGO_MANIFEST_DIR"), "/ui/tray_panel_window.slint"),
        tray_panel_window_output,
        config.clone(),
    )
    .expect("the tray panel window should compile");
    for path in tray_panel_window_dependencies {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    slint_build::compile_with_config("ui/app.slint", config.clone())
        .expect("the UI should compile");
    // The closed pilot window is a compilation unit of its own, so its two globals stay separate from the release
    // window's types and the release window cannot reach the pilot's session bindings.
    let pilot_output =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("pilot.rs");
    let pilot_dependencies = slint_build::compile_with_output_path(
        concat!(env!("CARGO_MANIFEST_DIR"), "/ui/pilot.slint"),
        pilot_output,
        config,
    )
    .expect("the pilot window should compile");
    for path in pilot_dependencies {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rerun-if-changed=translations");

    // Having #[cfg(windows)] means this will not run when cross compiling, but without it, it will have to
    // compile windows dependencies when the target os is linux.
    #[cfg(windows)]
    if std::env::var_os("CARGO_CFG_TARGET_OS").unwrap() == "windows" {
        windows();
    }
}

/// The icon and version information of the exe, as gui/build.rs does it.
#[cfg(windows)]
fn windows() {
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};

    let version = env!("CARGO_PKG_VERSION");

    let resource_dir = Path::new("resources");
    let template = fs::read_to_string(resource_dir.join("resources.rc")).unwrap();
    let icon_path = std::path::absolute(resource_dir.join("com.oppzippy.OpenSCQ30.ico")).unwrap();
    let resources_with_version =
        build_support::render_resource_script(&template, version, &icon_path);

    // OUT_DIR keeps a fixed path, so the generated resource and its link argument are stable
    // across builds. The icon is referenced by absolute path because the script no longer lives
    // next to it.
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let resource_script = out_dir.join("resources.rc");
    fs::write(&resource_script, resources_with_version).unwrap();

    embed_resource::compile(&resource_script, embed_resource::NONE)
        .manifest_required()
        .unwrap();
    println!("cargo:rerun-if-changed=resources/resources.rc");
    println!("cargo:rerun-if-changed=resources/com.oppzippy.OpenSCQ30.ico");
}
