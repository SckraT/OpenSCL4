# #429 — Android A4.5: специальные настройки сна и различение вариантов моделей

Тикет: [#429](https://github.com/SckraT/OpenSCL4/issues/429), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261).

- Worktree: `D:\OpenSCL4-wt\android-429-sleep`, ветка `codex/android-429-sleep`.
- База: `44af175d5a7e949e0a25d591267428d82421f4b7` (`codex/android-424-screen`,
  проверенный #424 / PR #455). Целевая ветка draft PR — `codex/android-424-screen`;
  `master` и legacy-путь по умолчанию не менялись.
- Протокол не расширялся: используются существующие общие команды
  `openscl4-session` (`ReadAutoStopTimer`, `ReadAlarms`, `SetAutoStopTimer`,
  `SetAlarm`, `DeleteAlarm`, `SetPostSleepAudio` и state-backed команды D1301) и
  общий каталог `lib/src/client/catalog.rs`. UniFFI-типы и сгенерированные
  привязки не менялись. В Kotlin нет таблицы моделей, диапазонов или команд.

## Что подключено

### Rust boundary

- `ModularSessionService` читает целевой `Readout` D1301 (`15 03` таймер и
  `14 01` список будильников) после подтверждённого bulk-состояния до
  публикации ревизии. Снимок, его каталог и целевые строки относятся к одной
  ревизии; неудавшийся отчёт не выдумывает значения, а новая сессия начинает с
  пустого `Readout`.
- `catalog_from_state(state, &readout)` и
  `snapshot_from_state_with_readout(state, &readout)` публикуют строки таймера,
  будильников и state-backed настроек D1301. Сохранены типы и единицы:
  `autoStopTimerDuration` — 1..240 минут, время будильника — 0..1439 минут после
  полуночи (`TimeOfDay`), громкость — 0..100, snooze — 0..10, дни повтора —
  `MultiSelect` Sunday..Saturday, мелодия — `Nature|Glow|Rhythm|Bloom`, выбор
  сна — `KeepAudio|PauseAudio|PlayLocalAudio`. Подтверждённые настройки
  `noiseCanceling`, `listeningMode`, `defaultListeningMode` и prompt-флаги также
  читаются и пишутся через общий каталог; неизвестный байт флага не выдаётся за
  подтверждённое значение.
- Общая `catalog::setting` не предлагает `createAlarm` при полном списке из пяти
  записей и не публикует `autoStopTimerDuration`, если неизвестен enable-байт
  таймера (запись duration повторяет этот флаг). Невалидные значения вне
  диапазонов отклоняются `value_is_valid` до кадра; отсутствующая строка
  будильника (`alarm3Time` для списка из двух) — `UnsupportedSetting` до кадра.
- `write_setting` сохраняет отображение подтверждённого ревизии и raw-ревизии
  сессии: `ModularSessionView.revision` — монотонная отображаемая ревизия
  сервиса; `ServiceState.raw_revision` — последняя принятая raw-ревизия
  `SessionView`. Целевая запись возвращает `CommandOutcome::AutoStopTimer` или
  `CommandOutcome::Alarms`; сервис применяет его к кэшу `Readout`, публикует
  следующую ревизию того же session token без ожидания bulk-записи и отклоняет
  прежнюю ревизию как `StaleRevision`. `sleep_audio` использует общую
  двухкомандную оркестрацию и сохраняет `SleepAudioPartial` /
  `SleepAudioMismatch`; неожиданный diagnostic `Probe` не становится
  применённым значением и отображается `UnsupportedOutcome`.
- `ModularSnapshot` и `ModularWriteResult` не расширялись. `view_from_session`
  теперь принимает отображаемую ревизию и `Readout`; это внутренняя функция
  Android-адаптера, не экспортируемая в UniFFI.

### Kotlin / штатный экран

- Штатный `ModularDeviceSettingsScreen` показывает новые строки D1301 через
  существующие общие редакторы: `Setting.TimeOfDay`, `MultiSelect`,
  `I32Range`, `Select`, `Toggle` и `Action`. Группа `Sleep` доступна из меню
  «Все настройки устройства» (таймер, duration, `autoSwitchOnceAsleep`), группа
  `Alarms` — из того же меню (создание/удаление, записи будильников). Отдельной
  модели в Kotlin нет; строки отсутствуют, если их нет в подтверждённом
  каталоге. JVM-тесты фиксируют типы, категории и границы, JVM-тест писателя —
  привязку `createAlarm` к токену/ревизии и типизированный результат; Compose-
  сценарий проходит Sleep → будильники на существующем экране (скомпилирован,
  эмулятор не запускался).
- Для D1202/D1202C `RfcommServiceUuid.select` выбирает публичный код только по
  точному UUID текущего соединения (`D1202_SERVICE_ID` / `D1202C_SERVICE_ID`).
  Если устройство сообщает оба записанных UUID одновременно, выбирается
  недискриминирующий сервис (другой vendor-сервис или SPP), поэтому общий Rust
  `identify_state_hinted` оставляет сессию `ReadOnly(AmbiguousModel)` без каталога
  и записи. Сохранённая модель не используется для разрешения неоднозначности.
- В `AutoConnectCoordinator` backend и адрес кампании по-прежнему фиксируются на
  кампанию, но восстановление/повтор реальной RFCOMM-цели вызывает
  `ModularTargetResolver.refreshRfcommTarget` и заново читает UUID текущего
  соединения; UUID прежнего соединения не переиспользуется. Явная демо-цель
  A3954 не читает RFCOMM UUID. Тесты покрывают смену D1202C → D1202 при
  восстановлении и отсутствие лишнего discovery у демо.
- A3951 различается с A3949 по отдельному ответу `01 05` и серийному префиксу
  A3949 в 88-байтной форме; Android boundary подтверждает, что A3951 получает
  только свои строки общего каталога, а неподтверждённые shared sub-mode строки
  (`noiseCancelingMode`, `transparencyMode`, `customNoiseCanceling`) не
  синтезируются. A3949 сохраняет свой read-only custom каталог.

## Приёмка #429 → код, тест, результат

| Критерий #429                                                                                                                            | Код / контракт                                                                                                                                | Доказательство                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ---------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1301: чтение, изменение, сохранение будильников, таймера, режима сна и связанных настроек; единицы и границы                            | `catalog::setting`/`command`, целевой `Readout`, `write_setting`, общие редакторы                                                             | Rust boundary `catalog_tests::d1301_targeted_timer_and_alarm_rows_arrive_on_the_confirmed_revision`, `d1301_timer_writes_publish_confirmed_revisions_and_stay_reversible`, `d1301_state_backed_sleep_controls_are_confirmed_by_fresh_state`, `d1301_alarms_are_created_edited_confirmed_and_deleted`; общий unit `lib::client::catalog::tests::d1301_timer_and_alarm_rows_respect_confirmed_definitions_and_limits`; JVM `ModularDeviceSettingsContentTest.d1301SleepAndAlarmRowsKeepTheirTypesCategoriesAndBounds`, `ModularSettingsWriterTest.aD1301AlarmActionIsBoundToTheDisplayedSessionAndConfirmedResult`; Compose `ModularDeviceSettingsScreenUiTest.d1301SleepAndAlarmsAreReachableFromTheStandardScreenAndSubmitCatalogWrites` (скомпилирован) |
| D1301: ограничения при смене состояния, нет неверных элементов                                                                           | `catalog::setting` для полного списка/неизвестного флага, `value_is_valid`, `StaleRevision`, `UnsupportedOutcome` для probe                   | Rust boundary: в `d1301_targeted_timer_and_alarm_rows_arrive_on_the_confirmed_revision` проверены отказ до кадра для 0/241 минут, −1/1440 времени, 101 громкости, 11 snooze, отсутствующего `alarm3Time` и `serialNumber`; в `d1301_alarms_are_created_edited_confirmed_and_deleted` — исчезновение `createAlarm` при пяти записях, отказ до кадра и удаление; JVM/Compose — отсутствие чужих/отсутствующих строк                                                                                                                                                                                                                                                                                                                                        |
| D1202/D1202C: различение по метаданным текущего соединения; неоднозначность → только чтение; UUID не переиспользуется при восстановлении | `RfcommServiceUuid.select`, `ModularTargetResolver.refreshRfcommTarget`, `AutoConnectCoordinator`, Rust `identify_state_hinted`/`family_code` | Rust `rfcomm_tests::the_service_uuid_metadata_selects_the_d1202_family_code`, `a_non_discriminating_family_service_stays_read_only_without_any_write`; JVM `ModularConnectionSelectionTest.contradictoryD1202FamilyUuidsResolveToANonDiscriminatingService`, `contradictoryFamilyUuidsPreferAnotherVendorServiceOrTheSerialPortProfile`, `refreshingARealTargetReadsTheCurrentServiceUuidAgain`, `AutoConnectCoordinatorTargetTest.recoveryReResolvesTheCurrentRealServiceUuidInsteadOfReusingTheOldOne`                                                                                                                                                                                                                                                 |
| Остальные специальные строки A0: владелец исправления или согласованное исключение                                                       | Матрица и `docs/model-parity-android.md`                                                                                                      | A3949/A3951: `a3949_catalog_contains_only_its_own_rows_and_keeps_the_read_only_curve`, `a3951_is_distinct_from_a3949_and_publishes_only_its_shared_catalog`; shared-исключения не наследуются, в `capabilityGaps` явно указан владелец #431/границы: EXC-001 (serial), EXC-003 (peer-записи, #428/#431), EXC-005 (нет detection bit), EXC-011 (у A3951 нет команды выбора sub-mode), EXC-013 (desktop-исключение D1301 `noiseCanceling`; Android-путь #429 читает и пишет его, закрытие строки — #431)                                                                                                                                                                                                                                                   |
| Матрица: проверенные значения, отказ до кадра, результат подтверждения; без физической приёмки                                           | `docs/model-parity-android.json`, `docs/model-parity-android.md`                                                                              | Обновлены 6 строк `read-settings`/`write-settings` D1301, D1202, D1202C, `notes` D1202/D1202C и причины специальных `capabilityGaps`; статусы остаются `gap` #431. `python scripts/model_parity_android.py --check` зелёный (A0); `--strict` ожидаемо 281 блокер. Физическая приёмка не заявлена                                                                                                                                                                                                                                                                                                                                                                                                                                                         |

## Изменённые строки Android-матрицы и общие контракты для #431

- JSON: `D1301/read-settings`, `D1301/write-settings`, `D1202/read-settings`,
  `D1202/write-settings`, `D1202C/read-settings`, `D1202C/write-settings`
  (поля `newPath`, `gap.reason`), `notes` D1202/D1202C; причины
  `capabilityGaps` у D1301 (`noiseCanceling`, `serialNumber`), D1202/D1202C
  (`dualConnectionsDevices`, `serialNumber`, `windNoiseDetected`), A3949
  (`serialNumber`) и A3951 (`customNoiseCanceling`, `noiseCancelingMode`,
  `transparencyMode`, `serialNumber`). Статусы, счётчики и строки
  A3949/A3951 `read-settings`/`write-settings` не менялись, чтобы не дублировать
  изменения #425–#428; различение A3949/A3951 и владельцы зафиксированы в
  `docs/model-parity-android.md` и этом отчёте.
- `android/src/modular/catalog.rs`: внутренняя сигнатура
  `catalog_from_state(&DeviceState, &Readout)`.
- `android/src/modular/types.rs`: `snapshot_from_state_with_readout` и
  `view_from_session(view, session_token, displayed_revision, &readout)`; поля
  `ModularSnapshot`, `ModularSessionView`, `ModularWriteResult` не менялись.
- `android/src/modular/service.rs`: `ServiceState.raw_revision/readout`,
  `mirror_views`/`publish_if_new`/`read_targeted`/`publish`,
  `publish_targeted_readout`, `confirm_targeted_write`, `dispatch_outcome`,
  `write_result_from_outcome`, `dispatch_write`/`apply_mode`; `write_setting`
  проверяет `revision` отображаемой ревизии и raw-ревизию раздельно. Эти
  участки — вероятные конфликты с #425/#426/#428/#430 при сборке #431; общий
  контракт: `writeSetting` принимает отображаемую `revision`, а сервис сам
  сохраняет соответствие raw-ревизии и не переиспользует `Readout` между
  сессиями.
- `lib/src/client/catalog/alarms.rs`: `autoStopTimerDuration` требует известный
  enable-флаг; `createAlarm` отсутствует при пяти записях. Это общее правило
  Desktop/CLI; полные тесты `openscq30-lib`/`openscq30-cli` прошли.
- Kotlin: `RfcommServiceUuid.select` (константы записанных D1202/D1202C UUID),
  `ModularTargetResolver.refreshRfcommTarget`, `AutoConnectCoordinator`
  (`startAttempt`/`runAttempt` с признаком refresh реальной цели). Публичные
  UniFFI-контракты не менялись; `generate-uniffi-bindings` перегенерировал
  прежние привязки.

## Команды и результаты

Gradle запускался из `android/` с `. D:\Projects\OpenSCL4-toolchains\env.ps1`
(JDK 21, Rust 1.99.1, Android SDK 37/NDK 29.0.14206865). Эмулятор и реальные
устройства не запускались.

| Команда                                                                                                                                                   | Результат                                                                                                                                                                                                                          |
| --------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                                                                 | PASS                                                                                                                                                                                                                               |
| `cargo test --locked -p openscq30-android -p openscl4-profiles -p openscl4-models -p openscl4-session -p openscl4-transport-mock -p openscl4-diagnostics` | PASS (включая 103 теста `openscq30-android`; 0 failed)                                                                                                                                                                             |
| `cargo test --locked -p openscq30-lib -p openscq30-cli`                                                                                                   | PASS: `openscq30-lib` 397 unit + integration/doc, `openscq30-cli` 78 unit + все integration (включая `pilot_d1301`/`pilot_d1202`), 0 failed                                                                                        |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                                             | PASS (1 тест)                                                                                                                                                                                                                      |
| `cargo clippy --locked -p openscq30-android -p openscq30-lib -p openscq30-cli --all-targets -- -D warnings`                                               | PASS                                                                                                                                                                                                                               |
| `python scripts/model_parity_surfaces.py --check`                                                                                                         | PASS (Desktop/CLI gate green)                                                                                                                                                                                                      |
| `python scripts/model_parity_android.py --check`                                                                                                          | PASS (A0; 281 blocking для A6: 194 row gaps + 87 открытых capabilityGaps)                                                                                                                                                          |
| `python scripts/model_parity_android.py --check --strict`                                                                                                 | ожидаемо FAIL: 281 блокер (не менялось)                                                                                                                                                                                            |
| `python -m unittest discover -s scripts/tests -v`                                                                                                         | PASS: 219 тестов                                                                                                                                                                                                                   |
| `ktlint --editorconfig=.editorconfig <изменённые Kotlin-файлы>`                                                                                           | PASS (после форматирования)                                                                                                                                                                                                        |
| `prettier --check <изменённые Markdown>`                                                                                                                  | PASS (после форматирования)                                                                                                                                                                                                        |
| `:app:generate-uniffi-bindings-debug-x86_64` (в составе Gradle)                                                                                           | PASS; UniFFI API не менялся, сгенерированные привязки без изменений                                                                                                                                                                |
| `.\gradlew.bat :buildSrc:test :app:testX86_64DebugUnitTest`                                                                                               | PASS: 571 JVM-тест, 0 failed; Robolectric 1 тест, 0 failed                                                                                                                                                                         |
| `.\gradlew.bat :app:compileX86_64DebugAndroidTestKotlin`                                                                                                  | PASS (Compose-тест скомпилирован)                                                                                                                                                                                                  |
| `.\gradlew.bat :app:assembleX86_64Debug` / `assembleDebugAndroidTest`                                                                                     | PASS: `:app:assembleX86_64Debug :app:assembleX86_64DebugAndroidTest` (оба APK собраны)                                                                                                                                             |
| CI на итоговом SHA                                                                                                                                        | workflow push-триггеров `lint.yml`, `test.yml`, `test-android.yml`; статусы — в GitHub checks итогового SHA                                                                                                                        |
| Приватность                                                                                                                                               | `no_device_identifier_reaches_the_catalog_snapshot`, `a_non_discriminating_family_service_stays_read_only_without_any_write`, MAC-проверка матрицы и JVM-тесты прошли; новые данные не содержат адресов/серийников/имён источников |

## Не проверено и ограничения

- Эмулятор не запускался по условию задачи; Compose-тест D1301
  `ModularDeviceSettingsScreenUiTest.d1301SleepAndAlarmsAreReachableFromTheStandardScreenAndSubmitCatalogWrites`
  скомпилирован, но не исполнен. Утверждения о поведении Compose на экране
  подкреплены JVM-тестами контента/писателя и Rust boundary; исполненный
  Compose-прогон остаётся для #431/эмулятора.
- Нет физических D1301/D1202/D1202C/A3951; протокол не расширялся. Проверены
  виртуальные транспорты и подставной Android RFCOMM-коннектор; реальные
  Bluetooth-сокеты, GPS/присутствие и аппаратная приёмка — #276.
- `ModularWriteResult` не получил новых вариантов: `AutoStopTimer`/`Alarms`
  представлены как `Applied` с подтверждённым снимком и обновлённым каталогом;
  неожиданный `Probe` в пути записи отображается `UnsupportedOutcome` (каталог
  не подаёт probe-команд). Если #431 потребует отдельные DTO для целевых
  исходов, это отдельное расширение UniFFI-контракта.
- Проверка неоднозначности D1202/D1202C на реальном устройстве, сообщающем
  одновременно оба UUID, не выполнялась; контракт `RfcommServiceUuid.select` →
  `ReadOnly(AmbiguousModel)` проверен на JVM и отдельно на Rust boundary через
  недискриминирующий UUID. При отсутствии у устройства SPP/другого сервиса
  открытие такого противоречивого устройства может завершиться типизированной
  ошибкой открытия вместо сессии чтения — это ограничение платформенного
  `BluetoothSocket`.
- `capabilityGaps` не переводились в `resolved`/`exception`: открытые shared
  пробелы остаются 87, A6 strict ожидаемо красный; их закрытие или согласование
  исключений — владелец #431 (см. причины в матрице).
