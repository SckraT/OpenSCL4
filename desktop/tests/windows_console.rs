//! The windowed release build has no console of its own, so the Windows command line has to attach to the terminal
//! that started it. A non-interactive CI runner has no visible terminal for a subprocess, so this test allocates a
//! console in the test process, points the process standard streams at it (as a terminal does for its children),
//! starts the public binary as a child of that console, and reads the console screen buffer back. That asserts the
//! attachment itself without a display and without redirecting the child.
//!
//! The test changes the process standard handles, so it is a single test: the test harness must not print through a
//! console handle that is about to disappear.
#![cfg(windows)]

#[cfg(test)]
mod tests {
    use std::{
        fs::OpenOptions, os::windows::io::AsRawHandle, process::Command, thread::sleep,
        time::Duration,
    };

    use windows::Win32::{
        Foundation::{HANDLE, INVALID_HANDLE_VALUE},
        System::Console::{
            AllocConsole, CONSOLE_SCREEN_BUFFER_INFO, COORD, FillConsoleOutputCharacterW,
            FreeConsole, GetConsoleScreenBufferInfo, GetStdHandle, ReadConsoleOutputCharacterW,
            STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetConsoleCursorPosition, SetStdHandle,
        },
    };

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

        /// The screen text, read after the command wrote it.
        fn text(&self) -> String {
            unsafe {
                let mut buffer = [0u16; 120 * 30];
                let mut read = 0;
                let _ = ReadConsoleOutputCharacterW(
                    self.handle,
                    &mut buffer,
                    COORD { X: 0, Y: 0 },
                    &mut read,
                );
                String::from_utf16_lossy(&buffer[..read as usize])
            }
        }

        /// Runs the public command as a console child and waits until `expected` reaches the screen.
        fn run(&self, arguments: &[&str], expected: &str) -> String {
            self.reset();
            let status = Command::new(env!("CARGO_BIN_EXE_openscl4"))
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
    fn the_windowed_binary_prints_into_the_console_that_started_it() {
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
    }
}
