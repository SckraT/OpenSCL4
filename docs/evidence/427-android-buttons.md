# #427 — кнопки, жесты и настройки наушников: отчёт самопроверки

Тикет: [#427](https://github.com/SckraT/OpenSCL4/issues/427), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261).

- Worktree: `D:\OpenSCL4-wt\android-427-buttons`, ветка `codex/android-427-buttons`.
- База: `44af175d5a7e949e0a25d591267428d82421f4b7` (`codex/android-424-screen`, принятый #424).
- Целевая ветка PR: `codex/android-424-screen`; `master`, legacy-путь, backend по умолчанию и UI-kit не менялись.
- Тикет не закрывается этим PR (`Refs #427`, `Refs #420`, без `Closes`).

## Что подключено и исправлено

- Штатный экран закрытого режима уже получает строки из общего `ModularSnapshot.catalog`; #427
  закрывает на этой границе кнопки, жесты и обычные настройки наушников: действия
  single/double/triple/long/slide для `Button`, `FamilyButton` и `DualButton`, вызовные кнопки A3330,
  `singlePress`/`doublePress`, `buttonsEnabled`, `resetButtonsToDefault`, `touchTone`, `touchLock`,
  `pressSensitivity`, `gamingMode`, `wearingDetection`, `wearingTone`, `autoPlayPause`,
  `voicePrompt`, `lowBatteryPrompt`, `ambientSoundPrompt`, `autoPowerOffPrompt`, `listeningModePrompt`,
  `noiseCancelingPrompt`, `powerOnBatteryNotice`, `sideTone`, `autoPowerOff` и лимитер громкости
  (`limitHighVolume`, `limitHighVolumeDbLimit`, `limitHighVolumeRefreshRate`). Отдельной таблицы
  моделей или второго пути записи в Kotlin нет.
- `ModularSessionService::writeSetting` использует общий каталог и типизированные `SessionCommand`.
  Свежий pre-read перед кадром может обнаружить изменившийся host/состояние кнопки; такой
  `ModelError::ButtonUnavailable` теперь отображается в `ModularRejection::UnavailableSetting`, а не
  в `InvalidValue`. Остальные исходы остаются типизированными: `Applied` по свежему состоянию,
  `Accepted` только по ACK, `Rejected` до кадра, `Failed(ConfirmationInterrupted/Disconnected/...)`
  при потере подтверждения; автоматического повтора нет.
- На странице управления для TWS-модели учитываются подтверждённые `twsStatus` и `hostDevice` из
  каталога. При двух наушниках доступны обе стороны; при `Disconnected` — только сторона
  подтверждённого host; без подтверждённого host или при неизвестном TWS-байте жесты сторон не
  показываются (недоступное действие не выглядит активным), а несторонние строки (сброс и т. п.)
  остаются. `SoundControlsPage` получил необязательный фильтр `allowedSides`; legacy-вызов без
  фильтра сохраняет прежнее поведение.
- Сброс — отдельное явное действие с диалогом подтверждения (существующий `SoundActionSetting`).
  После ACK показывается `Accepted`/неподтверждённый результат, а не `Applied`; при потере ACK —
  типизированный отказ без повторной отправки. Двухкадровое включение выключенной кнопки A3945
  (`04 81` + `04 83`) выполняет сессия как одну команду и подтверждает свежим чтением.
- В тестовом виртуальном транспорте добавлены только недостающие сценарии для проверки границы:
  `VirtualA3029::with_auto_power_off()` (аналог уже существующего A3028) и разбор кнопочных команд
  A3945 в `DeviceResponder` для двухкадрового сценария. Продуктовый код моделей/транспорта не менялся.

## Доказательства по приёмке

### Каталог и применимые модели

- `android/src/modular/catalog_tests.rs`:
  `button_and_headphone_rows_follow_the_confirmed_catalog_for_*` открывают виртуальные модели через
  `ModularSessionService::open_with` и сверяют точный набор строк #427 у всех 40 кодов. Ожидание
  взято из legacy-реестра `docs/model-parity-1.2.json`, а не из проверяемого каталога. Для A3931/A3935
  строки жестов появляются только после подтверждения enabled-флагов (тест правит только
  документированные байты state); для A3028/A3029 `autoPowerOff` виден при подтверждённых extra
  fields; A3116 дополнительно отдаёт подтверждённый `voicePrompt`.
- `disabled_buttons_hide_their_actions_while_the_other_confirmed_controls_stay`: при выключенных
  кнопках A3931/A3935 строки жестов отсутствуют, остальные подтверждённые строки остаются, запись
  скрытого действия отклоняется `UnsupportedSetting` без кадра.
- `unknown_tws_hides_button_rows_and_refuses_before_any_frame`: неизвестный TWS-байт A3954 скрывает
  все строки жестов; запись отклоняется до кадра.
- `an_unknown_button_action_hides_only_that_button_and_the_neighbour_stays_writable`: неизвестный
  action id `0x69` в соседней кнопке не делает недоступной другую кнопку; её запись проходит одним
  кадром, неизвестная кнопка не подменяется и не исчезает из подтверждённого состояния.

### Жесты, TWS/host и сохранение соседних значений

- `a3954_gesture_write_reaches_the_family_command_and_restores_the_original_action`: обратимая запись
  `leftSinglePress` через `writeSetting`, два явных кадра, подтверждение свежим снимком.
- `paired_and_dual_buttons_ordinary_controls_write_through_the_catalog`: A3330 —
  `buttonsEnabled=false`, вызовный жест `AnswerCall`, обычный жест, `lowBatteryPrompt`, `touchTone`,
  сброс `Accepted`; A3936 — dual-жест, `gamingMode`, `touchTone`, `autoPowerOff` с чтением после
  каждой записи.
- `ordinary_headphone_switches_and_prompts_write_through_the_catalog`: A3062 — `doublePress`
  (`BassUp` ↔ отсутствие выбора), все три поля лимитера, `voicePrompt`, `lowBatteryPrompt`, `sideTone`
  и `autoPowerOff`.
- `a3945_enables_a_disabled_button_with_the_two_frame_operation`: у A3945 выключенный
  `leftDoublePress` (`None`) включается действием `NextSong`; проверяются оба кадра
  `[0,0,3]` (`04 81`) и `[0,0,1]` (`04 83`) и свежее состояние.
- `a3949_one_earbud_uses_the_present_host_side_and_refuses_the_absent_side_before_a_frame`:
  при `twsStatus=Disconnected`, `hostDevice=Right` запись `rightSinglePress` проходит и сохраняет
  младшую (соседнюю) тетраду `0xF` — кадр `[1,2,0x2F]`; запись отсутствующей левой стороны
  отклоняется как `UnavailableSetting` без кадра.
- `a3949_one_earbud_refuses_a_host_side_change_on_the_fresh_read_before_a_frame`: между показанным
  снимком (`host=Left`) и свежим pre-read host меняется на `Right`; запись получает
  `Failed { Rejected(UnavailableSetting) }` и не отправляет кадр.
- `a3949_unknown_host_refuses_a_button_action_before_a_frame`: неизвестный host не публикуется
  как сторона, запись отклоняется `UnavailableSetting` без кадра.

### Сброс, ACK и потеря подтверждения

- `an_acknowledged_action_is_accepted_and_not_reported_as_applied` (уже в #423):
  `resetButtonsToDefault` → `Accepted`, ровно один пустой кадр `04 82`.
- `a_lost_reset_ack_is_a_typed_failure_without_an_automatic_repeat`: при обрыве после кадра сброса
  результат — `Failed(ConfirmationInterrupted/Disconnected)`, а не `Accepted`/`Applied`; `04 82`
  отправлен ровно один раз и не повторяется после паузы/перехода в `Failed`; последний подтверждённый
  снимок сохраняется.
- `ModularCatalogTest.anA3954ButtonActionIsReversibleThroughTheRealBindingsAndResetStaysAccepted`
  проходит реальные сгенерированные UniFFI-обёртки для обратимого жеста A3954 и `Accepted` сброса.
- `ModularSettingsWriterTest.aLostResetAcknowledgementIsReportedOnceWithoutAnAutomaticRepeat`
  подтверждает на JVM, что потерянный ACK сброса показывается один раз, не меняет подтверждённый
  снимок и не повторяется при поступлении новой ревизии.

### UI Compose, EN/RU, темы и доступность

- `ModularDeviceSettingsScreenUiTest.a3949OneEarbudControlsUseThePresentHostSideAndConfirmResetExplicitly`:
  на одноушном снимке A3949 страница управления показывает только правый (host) наушник и его
  жесты, выбор действия уходит как `OptionalStringValue("PreviousSong")`, а сброс не отправляется до
  нажатия «Confirm» и затем уходит как `BoolValue(true)`.
- `a3949OneEarbudWithoutAConfirmedHostOffersNoGestureRowsButKeepsReset`: при отсутствии host строки
  жестов не показываются, но явный сброс остаётся.
- `russianControlsPageKeepsItsLocalizedChromeAndSideLabels`: русские заголовок, подписи сторон и
  кнопка назад на странице управления.
- Существующие Compose-тесты #424 по-прежнему покрывают светлую/тёмную темы, масштаб шрифта 2×,
  TalkBack-семантику (заголовки, radio/selectable, content descriptions) и русские ресурсы;
  `SoundDeviceEditorsTest` проверяет `allowedControlSides` на JVM.
- **Эмулятор Pixel_8_Pro (x86_64, API 37):** полный `connectedX86_64DebugAndroidTest
-Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000` выполнен. Первый прогон:
  44 теста, 41 PASS / 3 FAIL — все три новых теста. `a3949OneEarbudWithoutAConfirmedHostOffersNoGestureRowsButKeepsReset`
  нашёл реальный дефект: при пустом `allowedSides` `selectedSide` всё ещё падал в `Left` и
  рендерил левые жесты. Исправлено условием `if (hasLeft || hasRight)` вокруг блока сторон и
  строк выбранной стороны; после этого тест проходит. Два других падения были хрупкостью
  селекторов теста (`onNodeWithText` находил и FilterChip, и декоративный баннер с тем же
  текстом); селекторы сужены до кликабельного `FilterChip`, поведение приложения не менялось.
  После исправления: класс `ModularDeviceSettingsScreenUiTest` — **11/11 PASS**, полный прогон —
  **44/44 PASS, 0 failures, 0 errors, 0 skipped** (12 suites, 2 мин 41 с). Эмулятор остановлен
  после прогона (`NO_EMULATOR_PROCESS`, `adb devices` пуст).
- Реальный телефон, Bluetooth, TalkBack-сервис и физический сброс не проверялись; это
  аппаратная приёмка #276.

## Матрица

В `docs/model-parity-android.json` обновлены только причины `gap` у 78 строк: `read-settings` и
`write-settings` для 39 применимых моделей (у A3004 нет строк #427). Статусы остаются `gap`,
`capabilityGaps` и исключения не менялись, Desktop/CLI-матрица и её скрипт не трогались.
`--check` зелёный; `--check --strict` ожидаемо красный (281 блокирующий элемент) до общей приёмки
#431. Подробности — в [`model-parity-android.md`](../model-parity-android.md).

## Проверки

Локальные проверки на финальном дереве перед коммитом:

| Проверка                                                                                                                  | Результат                                                                                                                                              |
| ------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `cargo fmt --all --check`                                                                                                 | PASS                                                                                                                                                   |
| `cargo test --locked -p openscq30-android -p openscl4-profiles -p openscl4-transport-mock`                                | PASS (`openscq30-android` 112 тестов, включая 36 `catalog_tests`; profiles и mock suites зелёные)                                                      |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                                   | PASS                                                                                                                                                   |
| `cargo test --locked -p openscl4-diagnostics`                                                                             | PASS                                                                                                                                                   |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                             | PASS (1)                                                                                                                                               |
| `cargo clippy --locked -p openscq30-android -p openscq30-lib -p openscq30-cli --all-targets -- -D warnings`               | PASS                                                                                                                                                   |
| `python -m unittest discover -s scripts/tests`                                                                            | PASS (219)                                                                                                                                             |
| `python scripts/model_parity_surfaces.py --check`                                                                         | PASS (3403/3403, скрипт и его тесты не менялись)                                                                                                       |
| `python scripts/model_parity_android.py --check`                                                                          | PASS (A0 green, 281 ожидаемый блокер A6)                                                                                                               |
| `python scripts/model_parity_android.py --check --strict`                                                                 | exit 1 — ожидаемо: 194 строки `gap` + 87 `capabilityGaps` = 281                                                                                        |
| `.\gradlew.bat :app:generate-uniffi-bindings-debug-x86_64`                                                                | PASS (задача up-to-date; UniFFI-интерфейс не менялся)                                                                                                  |
| `.\gradlew.bat :app:testX86_64DebugUnitTest`                                                                              | PASS: 568 тестов, 0 failures, 0 skipped (включая Robolectric task)                                                                                     |
| `.\gradlew.bat :app:compileX86_64DebugAndroidTestKotlin`                                                                  | PASS (новые Compose-тесты компилируются)                                                                                                               |
| `.\gradlew.bat :app:assembleX86_64Debug`                                                                                  | PASS; `app-x86_64-debug.apk` (55 360 571 байт, SHA-256 `9CB02B1D03384F3C3ACC75B3A0834E22FA2BA2D1E6A56C217F3221490AA4FCA1`)                             |
| `.\gradlew.bat :app:connectedX86_64DebugAndroidTest '-Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000'` | PASS: **44/44**, 12 suites; `ModularDeviceSettingsScreenUiTest` 11/11; полный прогон 2 мин 41 с; XML и логи в `D:\OpenSCL4-target\android-427-buttons` |
| ktlint 1.8.0 (`--editorconfig=../.editorconfig`) по изменённым Kotlin-файлам                                              | PASS                                                                                                                                                   |
| Prettier 3.9.10 по изменённым Markdown-файлам                                                                             | PASS                                                                                                                                                   |

Не выполнялось: реальный Bluetooth/телефон, внешний TalkBack-сервис и физический сброс. CI и
независимое ревью — для финального SHA после обновления ветки.
