//! The command line prints into the console that started it, and a terminal keeps the exit code of a console
//! program. A non-interactive CI runner has no terminal for a subprocess, so this test allocates a console in the
//! test process, points the process standard streams at it (as a terminal does for its children), starts the
//! public binary as a child of that console and reads the console screen buffer back.
//!
//! The default binary is the test build. CI points `OPENSCL4_TEST_BINARY` at the packaged Windows program, so the
//! release build (the one users run) is checked too. The test changes the process standard handles, so it is a
//! single test: the test harness must not print through a console handle that is about to disappear.
#![cfg(windows)]

#[cfg(test)]
mod tests {
    use std::{
        fs::OpenOptions,
        os::windows::io::AsRawHandle,
        path::{Path, PathBuf},
        process::{Child, Command},
        thread::sleep,
        time::Duration,
    };

    use windows::Win32::{
        Foundation::{HANDLE, INVALID_HANDLE_VALUE},
        System::Console::{
            AllocConsole, CONSOLE_SCREEN_BUFFER_INFO, COORD, FillConsoleOutputCharacterW,
            FreeConsole, GetConsoleProcessList, GetConsoleScreenBufferInfo, GetConsoleWindow,
            GetStdHandle, ReadConsoleOutputCharacterW, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
            SetConsoleCursorPosition, SetStdHandle,
        },
        UI::WindowsAndMessaging::IsWindowVisible,
    };

    /// The public program to run: the packaged one when CI names it, the test build otherwise.
    fn program() -> PathBuf {
        std::env::var_os("OPENSCL4_TEST_BINARY").map_or_else(
            || PathBuf::from(env!("CARGO_BIN_EXE_openscl4")),
            PathBuf::from,
        )
    }

    /// The console this test made the process use, restoring the standard handles when it is dropped.
    struct Console {
        handle: HANDLE,
        saved_stdout: HANDLE,
        saved_stderr: HANDLE,
    }

    impl Console {
        /// Makes a fresh console the process's standard output, so a child inherits the console handles.
        fn open() -> Self {
            unsafe {
                let saved_stdout = GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or(INVALID_HANDLE_VALUE);
                let saved_stderr = GetStdHandle(STD_ERROR_HANDLE).unwrap_or(INVALID_HANDLE_VALUE);
                let _ = FreeConsole();
                AllocConsole().expect("the test needs a console");
                let console = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open("CONOUT$")
                    .expect("the new console output");
                let handle = HANDLE(console.as_raw_handle());
                SetStdHandle(STD_OUTPUT_HANDLE, handle).expect("stdout on the console");
                SetStdHandle(STD_ERROR_HANDLE, handle).expect("stderr on the console");
                // The handles have to stay valid: the child inherits them from this process.
                std::mem::forget(console);
                Self {
                    handle,
                    saved_stdout,
                    saved_stderr,
                }
            }
        }

        /// Clears the screen and puts the cursor at the start, so only this command's output is read back.
        fn reset(&self) {
            unsafe {
                let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
                GetConsoleScreenBufferInfo(self.handle, &mut info).expect("the console size");
                let cells = u32::try_from(info.dwSize.X).unwrap_or(0)
                    * u32::try_from(info.dwSize.Y).unwrap_or(0);
                let mut written = 0;
                FillConsoleOutputCharacterW(
                    self.handle,
                    b' ' as u16,
                    cells,
                    COORD { X: 0, Y: 0 },
                    &mut written,
                )
                .expect("clearing the screen");
                SetConsoleCursorPosition(self.handle, COORD { X: 0, Y: 0 }).expect("the cursor");
            }
        }

        /// The console screen text, read for the console's reported buffer size.
        fn text(&self) -> String {
            unsafe {
                let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
                GetConsoleScreenBufferInfo(self.handle, &mut info).expect("the console size");
                let width = usize::try_from(info.dwSize.X).unwrap_or(0);
                let height = usize::try_from(info.dwSize.Y).unwrap_or(0);
                let mut buffer = vec![0u16; width * height];
                let mut read = 0;
                let _ = ReadConsoleOutputCharacterW(
                    self.handle,
                    &mut buffer,
                    COORD { X: 0, Y: 0 },
                    &mut read,
                );
                buffer
                    .iter()
                    .take(usize::try_from(read).unwrap_or(0))
                    .map(|character| char::from_u32(u32::from(*character)).unwrap_or(' '))
                    .collect()
            }
        }

        /// Runs the public command as a console child and waits until `expected` reaches the screen.
        fn run(&self, arguments: &[&str], expected: &str) -> String {
            self.reset();
            let status = Command::new(program())
                .args(arguments)
                .status()
                .expect("start the public command in the console");
            assert!(status.success(), "{arguments:?} failed: {status:?}");
            for _ in 0..100 {
                let text = self.text();
                if text.contains(expected) {
                    return text;
                }
                sleep(Duration::from_millis(50));
            }
            self.text()
        }

        /// Runs a command and reports the exit code the shell would keep.
        fn status(&self, arguments: &[&str]) -> Option<i32> {
            self.reset();
            let status = Command::new(program())
                .args(arguments)
                .status()
                .expect("start the public command in the console");
            status.code()
        }

        /// Starts a window mode, which keeps running until its window is closed, so the caller can inspect the
        /// console while it runs.
        fn start_window(&self, config: &Path) -> Child {
            self.reset();
            Command::new(program())
                .env("OPENSCL4_CONFIG_DIR", config)
                .spawn()
                .expect("start the window mode from the console")
        }
    }

    impl Drop for Console {
        fn drop(&mut self) {
            unsafe {
                let _ = SetStdHandle(STD_OUTPUT_HANDLE, self.saved_stdout);
                let _ = SetStdHandle(STD_ERROR_HANDLE, self.saved_stderr);
                let _ = FreeConsole();
            }
        }
    }

    #[test]
    fn the_command_line_prints_into_the_console_that_started_it() {
        let console = Console::open();

        let version = console.run(&["--version"], "openscl4 ");
        assert!(
            version.contains("openscl4 "),
            "the version did not reach the console: {version:?}"
        );

        // The screen keeps the last lines that scrolled into view, so the last catalog entry is checked.
        let catalog = console.run(&["list-models", "--json"], "SoundcoreDevelopment");
        assert!(
            catalog.contains("SoundcoreDevelopment"),
            "the catalog did not reach the console: {catalog:?}"
        );

        // A terminal gets the exit code of every command: 0 for a successful one and 2 for rejected arguments.
        assert_eq!(Some(0), console.status(&["--version"]));
        assert_eq!(Some(2), console.status(&["definitely-not-a-command"]));
        assert_eq!(Some(2), console.status(&["--desktop-pilot"]));
        assert_eq!(Some(2), console.status(&["--desktop-pilot", "list-models"]));
        assert_eq!(Some(2), console.status(&["list-models", "--desktop-pilot"]));

        assert_eq!(
            Some(0),
            console.status(&["scenario", "--mock-model", "A3954"])
        );
        assert_eq!(
            Some(1),
            console.status(&[
                "scenario",
                "--mock-scenario",
                "unknown-identity",
                "--cycle-mode"
            ])
        );
        assert_eq!(Some(2), console.status(&["pilot", "--mock-model", "A3954"]));

        // A window start must detach from the console, not hide a console window the shell owns. The test's own
        // console is the parent console here, so a window mode that hid it would clear the visibility below.
        let console_window = unsafe { GetConsoleWindow() };
        assert!(
            !console_window.is_invalid(),
            "the test needs a console window to watch"
        );
        assert!(unsafe { IsWindowVisible(console_window).as_bool() });
        let config = tempfile::tempdir().expect("a temporary config directory");
        let mut child = console.start_window(config.path());
        sleep(Duration::from_secs(2));
        let running = child.try_wait().expect("query window status").is_none();
        let visible = unsafe { IsWindowVisible(console_window).as_bool() };
        let mut processes = [0; 16];
        let count = unsafe { GetConsoleProcessList(&mut processes) } as usize;
        // Clean up before asserting, so a failed check leaves no window behind.
        let _ = child.kill();
        let _ = child.wait();
        assert!(running, "a plain start exited before the window check");
        assert!(visible, "the window start hid the console that started it");
        assert!((1..=processes.len()).contains(&count));
        let attached = &processes[..count];
        assert!(attached.contains(&std::process::id()));
        if !cfg!(debug_assertions) || std::env::var_os("OPENSCL4_TEST_BINARY").is_some() {
            assert!(
                !attached.contains(&child.id()),
                "the release window kept the console attached"
            );
        }
    }
}
