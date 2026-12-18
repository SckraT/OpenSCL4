# #427 — кнопки, жесты и настройки наушников: отчёт самопроверки

Тикет: [#427](https://github.com/SckraT/OpenSCL4/issues/427), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261).

- Worktree: `D:\OpenSCL4-wt\android-427-buttons`, ветка `codex/android-427-buttons`.
- База: `44af175d5a7e949e0a25d591267428d82421f4b7` (`codex/android-424-screen`, принятый #424).
- Целевая ветка PR: `codex/android-424-screen`; `master`, legacy-путь, backend по умолчанию и UI-kit не менялись.
- Тикет не закрывается этим PR (`Refs #427`, `Refs #420`, без `Closes`).

## Что подключено

- Штатный экран закрытого режима получает строки из общего `ModularSnapshot.catalog`; #427
  закрывает кнопки, жесты и обычные настройки наушников: действия single/double/triple/long/slide
  для `Button`, `FamilyButton` и `DualButton`, вызовные кнопки A3330, `singlePress`/`doublePress`,
  `buttonsEnabled`, `resetButtonsToDefault`, `touchTone`, `touchLock`, `pressSensitivity`,
  `gamingMode`, `wearingDetection`, `wearingTone`, `autoPlayPause`, `voicePrompt`,
  `lowBatteryPrompt`, `ambientSoundPrompt`, `autoPowerOffPrompt`, `listeningModePrompt`,
  `noiseCancelingPrompt`, `powerOnBatteryNotice`, `sideTone`, `autoPowerOff` и лимитер громкости
  (`limitHighVolume`, `limitHighVolumeDbLimit`, `limitHighVolumeRefreshRate`).
- **Сторона одного наушника определяется общим Rust-каталогом**, не Kotlin.
  Единый предикат `DeviceState::button_side_admitted(button)` в
  `core/crates/models/src/device_state.rs` используют и допуск записи `button_write`, и видимость
  строк `lib/src/client/catalog/buttons.rs`: только отсутствующая сторона A3949 при
  `tws_connected=false` исключается (host Left/Right оставляет свою; неизвестный host убирает все
  жесты A3949). Остальные модели сохраняют обе стороны и сессия принимает запись даже при
  `host=Right` или неизвестном host. `SoundControlsPage` только группирует доставленные
  строки; при отсутствии строк сторон блок сторон и строки не рендерятся. Kotlin-фильтр
  `allowedControlSides` и параметр `allowedSides` удалены.
- **Локализация вариантов — в общем каталоге.** `lib/src/client/catalog/labels.rs` переводит
  English display-подписи через библиотечный Fluent для не-английской локали: кнопочные действия,
  режимы/сцены, подсветку, сон, будильники, формы минут/секунд и три подписи лимитера
  (`Every reading`, `Every 10 seconds`, `Every minute` → «При каждом измерении», «Каждые
  10 секунд», «Каждую минуту»); английский контракт
  `localized_options` сохранён. `SoundSettingEditor` по-прежнему рисует
  `select.localizedOptions`, без таблицы переводов в Kotlin. Фабричные пресеты эквалайзера
  остаются в зоне #425 и сохраняют прежний контракт стабильных legacy-идентификаторов.
  Для трёх подписей лимитера добавлены ключи в `lib/i18n/{en,ru}/openscq30-lib.ftl`; счётчики
  `lib/tests/i18n.rs` обновлены (`SHARED_CONCEPTS=156`, `KNOWN_MISSING` +3 для 14 языков без
  перевода, `ru` без изменений), `docs/development.md` отражает новое число.
- `ModularSessionService::writeSetting` использует общий каталог и типизированные `SessionCommand`.
  Свежий pre-read может обнаружить изменившийся host/состояние кнопки; `ModelError::ButtonUnavailable`
  отображается в `ModularRejection::UnavailableSetting`, а не `InvalidValue`. Остальные исходы
  типизированы: `Applied` по свежему состоянию, `Accepted` только по ACK, `Rejected` до кадра,
  `Failed(ConfirmationInterrupted/Disconnected/...)` при потере подтверждения; автоповтора нет.
- Сброс — отдельное явное действие с диалогом подтверждения. После ACK показывается `Accepted`,
  не `Applied`; при потере ACK — типизированный отказ без повторной отправки. Двухкадровое
  включение выключенной кнопки A3945 (`04 81` + `04 83`) выполняет одна команда сессии.
- **Виртуальный транспорт.** В `openscl4-transport-mock::DeviceResponder` добавлены
  `VirtualA3029::with_auto_power_off()`, разбор кнопочных команд A3945 и применение D1301
  `buttonsEnabled`/`lowBatteryPrompt`. Этот crate входит в обычные зависимости
  `android/Cargo.toml` (виртуальный demo-путь), поэтому новые ветки компилируются в cdylib и
  доступны только виртуальным demo-устройствам; драйверы моделей, протокол, реальный
  RFCOMM-транспорт и legacy-путь не менялись.

## Доказательства по приёмке

### Каталог, применимые модели и расширения сверх A0

- `android/src/modular/catalog_tests.rs`:
  `button_and_headphone_rows_follow_the_confirmed_catalog_for_*` открывают виртуальные модели через
  `ModularSessionService::open_with` и сверяют набор строк #427 у всех 40 кодов. Ожидание взято
  из `docs/model-parity-1.2.json`, а не из проверяемого каталога. Для A3931/A3935 строки жестов
  появляются только после подтверждения enabled-флагов; для A3028/A3029 `autoPowerOff` виден при
  подтверждённых extra fields.
- Два подтверждённых state-ряда отсутствуют в legacy-инвентаре A0 и явно описаны как
  дополнительные, не расширяющие схему A0-строк: `voicePrompt` A3116 (целевая команда) и
  `gamingMode` A3959 (прошивка ≥1.60). `state_backed_extensions_beyond_the_legacy_android_inventory_are_writable`
  записывает оба через адаптер и подтверждает свежим снимком.
- `d1301_buttons_enabled_prompts_and_reset_write_through_the_adapter`: D1301 через адаптер пишет
  `buttonsEnabled`, `lowBatteryPrompt`, `autoPowerOffPrompt`, `listeningModePrompt`,
  `noiseCancelingPrompt` с подтверждением свежим снимком и получает `Accepted` на сброс.
- `disabled_buttons_hide_their_actions_while_the_other_confirmed_controls_stay`: при выключенных
  кнопках A3931/A3935 строки жестов отсутствуют, остальные строки и сброс остаются; запись
  скрытого действия отклоняется `UnsupportedSetting` без кадра.
- `unknown_tws_hides_button_rows_and_refuses_before_any_frame`: неизвестный TWS-байт A3954
  скрывает строки жестов; запись отклоняется до кадра.
- `an_unknown_button_action_hides_only_that_button_and_the_neighbour_stays_writable`: неизвестный
  action `0x69` в соседней кнопке не делает недоступной другую кнопку; её запись проходит одним
  кадром, неизвестная кнопка не подменяется.

### Жесты, TWS/host и сохранение соседних значений

- `lib/src/client/catalog.rs::tests::one_earbud_side_availability_is_the_shared_catalog_rule`:
  A3949 при одном наушнике отдаёт только сторону host, без host — ни одной; при двух наушниках —
  обе; A3954 при одном наушнике сохраняет обе, availability остаётся `Available`.
- `a3954_gesture_write_reaches_the_family_command_and_restores_the_original_action`: обратимая
  запись `leftSinglePress` через `writeSetting`, два явных кадра, подтверждение свежим снимком.
- `non_a3949_one_earbud_without_a_host_keeps_both_sides_and_accepts_writes`: A3954 при
  `Disconnected`/`host=Right` и при неизвестном host-байте сохраняет обе стороны `Available`;
  запись `leftSinglePress` и `rightSinglePress` получает `Applied` и доходит до family-команды.
- `paired_and_dual_buttons_ordinary_controls_write_through_the_catalog`: A3330 — `buttonsEnabled`,
  вызовный и обычный жесты, `lowBatteryPrompt`, `touchTone`, сброс `Accepted`; A3936 — dual-жест,
  `gamingMode`, `touchTone`, `autoPowerOff` с чтением после каждой записи.
- `ordinary_headphone_switches_and_prompts_write_through_the_catalog`: A3062 — `doublePress`
  (`BassUp` ↔ отсутствие выбора), три поля лимитера, `voicePrompt`, `lowBatteryPrompt`, `sideTone`,
  `autoPowerOff`.
- `a3945_enables_a_disabled_button_with_the_two_frame_operation`: выключенный A3945
  `leftDoublePress` (`None`) включается `NextSong`; проверяются кадры `[0,0,3]` (`04 81`),
  `[0,0,1]` (`04 83`) и свежее состояние.
- `a3949_one_earbud_uses_the_present_host_side_and_refuses_the_absent_side_before_a_frame`:
  при `Disconnected`, `hostDevice=Right` в каталоге только правые жесты; запись `rightSinglePress`
  проходит и сохраняет младшую тетраду `0xF` — кадр `[1,2,0x2F]`; отсутствующая левая сторона
  отклоняется как `UnsupportedSetting` без кадра.
- `a3949_one_earbud_refuses_a_host_side_change_on_the_fresh_read_before_a_frame`: между
  показанным снимком (`host=Left`) и свежим pre-read host меняется на `Right`; запись получает
  `Failed { Rejected(UnavailableSetting) }` без кадра.
- `a3949_unknown_host_refuses_a_button_action_before_a_frame`: при неизвестном host все жесты
  A3949 отсутствуют в каталоге, запись отклоняется `UnsupportedSetting` без кадра, сброс остаётся.

### Сброс, ACK и потеря подтверждения

- `an_acknowledged_action_is_accepted_and_not_reported_as_applied` (уже в #423):
  `resetButtonsToDefault` → `Accepted`, ровно один пустой кадр `04 82`.
- `a_reset_ack_then_closed_read_back_send_is_confirmation_interrupted_without_repeat`: ACK сброса
  получен, но следующий read-back send завершился `Closed`; результат — `Failed` с
  `ConfirmationInterrupted { Transport { stage: Send, failure: Closed } }`, не `Accepted`/`Applied`;
  `04 82` отправлен один раз и не повторяется; последний подтверждённый снимок сохраняется.
- `ModularCatalogTest.anA3954ButtonActionIsReversibleThroughTheRealBindingsAndResetStaysAccepted`
  проходит реальные привязки UniFFI для обратимого жеста A3954 и `Accepted` сброса.
- `ModularSettingsWriterTest.aLostResetAcknowledgementIsReportedOnceWithoutAnAutomaticRepeat`
  подтверждает на JVM, что потерянный ACK сброса показывается один раз и не повторяется новой
  ревизией.

### Локализация и UI Compose

- `lib/tests/catalog_localization.rs` (отдельный test binary, чтобы глобальная Fluent-локаль не
  влияла на английские тесты): при `ru` общий каталог отдаёт «Увеличить громкость»,
  «Предыдущий трек», «Следующий трек», «Воспроизведение / пауза» для A3949, русские режимы A3954
  и «30 минут» в таблице автоотключения, а также «При каждом измерении» / «Каждые 10 секунд» /
  «Каждую минуту» для `limitHighVolumeRefreshRate`; коды значений остаются стабильными.
- `ModularDeviceSettingsScreenUiTest.a3949OneEarbudControlsUseThePresentHostSideAndConfirmResetExplicitly`:
  на одноушном снимке A3949 (в каталоге только правая сторона) страница показывает только правый
  host, выбор действия уходит как `OptionalStringValue("PreviousSong")`, сброс не отправляется до
  «Confirm» и затем уходит как `BoolValue(true)`.
- `a3949OneEarbudWithoutAConfirmedHostOffersNoGestureRowsButKeepsReset`: при отсутствии строк
  жестов в каталоге не показываются стороны/жесты, явный сброс остаётся.
- `russianControlsPageKeepsItsLocalizedChromeSideLabelsAndGestureOptions`: русские заголовок,
  стороны и кнопка назад; тест сначала выбирает чип правого наушника (при двух подключённых
  страница открывается на левой стороне), затем открывает селект жестов и видит «Предыдущий
  трек» без английского fallback.
- Существующие Compose-тесты #424 покрывают светлую/тёмную темы, масштаб 2× и семантику.
- **Эмулятор:** на `Pixel_8_Pro` (x86_64, API 37) на коммите `fe4524ff8` были выполнены
  `ModularDeviceSettingsScreenUiTest` (11/11) и полный `connectedX86_64DebugAndroidTest`
  (**44/44**, 12 suites, 0 failures/errors/skipped, 2 мин 41 с). Первый прогон того коммита дал
  41 PASS / 3 FAIL: `a3949OneEarbudWithout...` нашёл реальный UI-дефект (при пустом наборе сторон
  `selectedSide` откатывался к `Left`; исправлено переносом блока сторон и side-rows под
  `if (hasLeft || hasRight)`), два других падения были хрупкими селекторами теста (`onNodeWithText`
  находил и `FilterChip`, и баннер). После исправления оба прогона зелёные, эмулятор остановлен.
  **На финальном коде `f188b4be6`** (после выдачи слота AVD) полный
  `:app:connectedX86_64DebugAndroidTest '-Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000'`
  на `Pixel_8_Pro` x86_64 API 37 прошёл: **44/44**, 12 suites, 0 failures/errors/skipped,
  BUILD SUCCESSFUL за 2 мин 41 с. XML: 44 testcase, из них
  `ModularDeviceSettingsScreenUiTest` 11/11, включая
  `russianControlsPageKeepsItsLocalizedChromeSideLabelsAndGestureOptions` (выбор правого чипа →
  открытый селект → «Предыдущий трек»), `a3949OneEarbudControlsUseThePresentHostSideAndConfirmResetExplicitly`
  и `a3949OneEarbudWithoutAConfirmedHostOffersNoGestureRowsButKeepsReset`. AVD запущен по слоту,
  после прогона остановлен через `adb emu kill`; процессы эмулятора завершились, `adb devices`
  пуст. На `602e2e7ab` AVD-прогон не выполнялся. Отдельного Compose-теста лимитера нет — три
  подписи проверены Rust-интеграцией `catalog_localization`; UI рисует те же `localizedOptions`.
- Реальный телефон, Bluetooth, внешний TalkBack-сервис и физический сброс не проверялись — это
  аппаратная приёмка #276.

## Матрица

В `docs/model-parity-android.json` обновлены только причины `gap` у 78 строк: `read-settings` и
`write-settings` для 39 применимых моделей (у A3004 нет строк #427). Статусы остаются `gap`,
`capabilityGaps` и исключения не менялись, Desktop/CLI-матрица и её скрипт не трогались. Причины
A3116/A3959 явно отмечают два дополнительных state-ряда вне legacy-инвентаря A0; для D1301 указан
adapter-тест. Схема строк и их capability-состав не расширялись. `--check` зелёный; `--check
--strict` ожидаемо красный (281 блокирующий элемент) до общей приёмки #431. Подробности — в
[`model-parity-android.md`](../model-parity-android.md).

## Проверки

Локальные проверки на дереве с повторными правками ревью (P1/P2/P3 r2):

| Проверка                                                                                                                                   | Результат                                                                                                                  |
| ------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                                                  | PASS                                                                                                                       |
| `cargo test --locked -p openscq30-lib`                                                                                                     | PASS: 397 unit-тестов + integration suites, включая `catalog_localization`                                                 |
| `cargo test --locked -p openscq30-android -p openscl4-profiles -p openscl4-transport-mock`                                                 | PASS: `openscq30-android` 115 тестов (39 `catalog_tests`), profiles/mock suites зелёные                                    |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                                                    | PASS                                                                                                                       |
| `cargo test --locked -p openscl4-diagnostics`                                                                                              | PASS                                                                                                                       |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                              | PASS (1)                                                                                                                   |
| `cargo clippy --locked -p openscq30-android -p openscq30-lib -p openscq30-cli --all-targets -- -D warnings`                                | PASS                                                                                                                       |
| `cargo clippy --locked -p openscl4-transport-mock --all-targets -- -D warnings`                                                            | PASS                                                                                                                       |
| `cargo test --locked -p openscq30-cli --test device the_legacy_factory_preset_tables_are_listed_and_applied_for_every_registered_model`    | PASS (1)                                                                                                                   |
| `python -m unittest discover -s scripts/tests`                                                                                             | PASS (219)                                                                                                                 |
| `python scripts/model_parity_surfaces.py --check`                                                                                          | PASS (3403/3403)                                                                                                           |
| `python scripts/model_parity_android.py --check`                                                                                           | PASS (A0 green, 281 ожидаемый блокер A6)                                                                                   |
| `python scripts/model_parity_android.py --check --strict`                                                                                  | exit 1 — ожидаемо: 194 строки `gap` + 87 `capabilityGaps` = 281                                                            |
| `.\gradlew.bat :app:testX86_64DebugUnitTest`                                                                                               | PASS: 567 тестов, 0 failures, 0 skipped (включая Robolectric task)                                                         |
| `.\gradlew.bat :app:compileX86_64DebugAndroidTestKotlin`                                                                                   | PASS (обновлённые Compose-тесты компилируются)                                                                             |
| `.\gradlew.bat :app:assembleX86_64Debug`                                                                                                   | PASS; `app-x86_64-debug.apk` (91 467 484 байт, SHA-256 `9F4597C54F918B72A9399A3D8B646B6FA140207630A1D5A54F89181E6F568B24`) |
| `.\gradlew.bat :app:generate-uniffi-bindings-debug-x86_64`                                                                                 | PASS (совместно с JVM/сборкой в финальном Gradle-прогоне; UniFFI-интерфейс не менялся)                                     |
| ktlint 1.8.0 (`--editorconfig=../.editorconfig`) по изменённым Kotlin-файлам                                                               | PASS                                                                                                                       |
| Prettier 3.9.10 по изменённым Markdown-файлам                                                                                              | PASS                                                                                                                       |
| `:app:connectedX86_64DebugAndroidTest '-Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000'` на `Pixel_8_Pro` x86_64 API 37 | PASS на `f188b4be6`: **44/44**, 12 suites, 0 failures/errors/skipped, 2 мин 41 с; XML 44 testcase                          |

Эмулятор для полного прогона был запущен по выданному слоту на `f188b4be6` и остановлен после
него; процессы эмулятора и `qemu-system-x86_64-headless` завершены, `adb devices` пуст. До этого
на `602e2e7ab` AVD не запускался (был занят #426). Реальный телефон/Bluetooth, внешний
TalkBack-сервис и физический сброс не проверялись (#276). Документальный коммит после
`f188b4be6` меняет только evidence/PR-текст и не меняет проверенный код.
