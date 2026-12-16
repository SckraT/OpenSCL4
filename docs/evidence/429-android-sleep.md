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
  общий каталог `lib/src/client/catalog.rs`. В Kotlin нет таблицы моделей,
  диапазонов или команд. После ревью добавлено одно поле UniFFI-записи
  `ModularRfcommTarget.ambiguous_model` (флаг противоречивых метаданных, не
  команда протокола); привязки перегенерированы и проверены Gradle.

## Что подключено и исправлено по ревью

### Rust boundary

- `ModularSessionService` читает целевой `Readout` D1301 (`15 03` таймер и
  `14 01` список будильников) после подтверждённого bulk-состояния до
  публикации ревизии. Снимок, его каталог и целевые строки относятся к одной
  ревизии; неудавшийся/неотвеченный отчёт не выдумывает значения, а новая
  сессия начинает с пустого `Readout`.
- `catalog_from_state(state, &readout)` и
  `snapshot_from_state_with_readout(state, &readout)` публикуют строки таймера,
  будильников и state-backed настроек D1301. Сохранены типы и единицы:
  `autoStopTimerDuration` — 1..240 минут, время будильника — 0..1439 минут после
  полуночи (`TimeOfDay`), громкость — 0..100, snooze — 0..10, дни повтора —
  `MultiSelect` Sunday..Saturday, мелодия — `Nature|Glow|Rhythm|Bloom`, выбор
  сна — `KeepAudio|PauseAudio|PlayLocalAudio`. Чтение и запись подтверждены для
  `noiseCanceling`, `listeningMode`, `defaultListeningMode`,
  `lowBatteryPrompt`, `noiseCancelingPrompt`, `incomingCallsDuringBluetoothMode`,
  `autoPowerOffPrompt`, `listeningModePrompt`, `buttonsEnabled`,
  `leftDoublePress`, `resetButtonsToDefault`. Неизвестный байт флага не
  выдаётся за подтверждённое значение.
- Общая `catalog::setting` не предлагает `createAlarm` при полном списке из пяти
  записей и не публикует `autoStopTimerDuration`/таймер при неизвестном
  enable-байте. Невалидные значения вне диапазонов отклоняются `value_is_valid`
  до кадра; отсутствующая строка будильника (`alarm3Time` для списка из двух) —
  `UnsupportedSetting` до кадра. `SleepAudioMismatch` подтверждён на реальном
  Rust-сервисе: действие PlayLocal подтверждает свой action-байт, но
  противоречивый state сообщает неизвестный enable-байт, и общая оркестрация
  возвращает `Mismatch`, а не `Applied`.
- `write_setting` разделяет отображаемую ревизию (`ModularSessionView.revision`)
  и raw-ревизию (`ServiceState.raw_revision`). Целевая запись возвращает
  `CommandOutcome::AutoStopTimer`/`Alarms`; `apply_targeted_confirmation`
  применяет подтверждённый `Readout` к кэшу и публикует следующую отображаемую
  ревизию того же session token. **Исправление P2:** подтверждённый Readout
  применяется и к `last_confirmed` (`Reconnecting`/`Failed`), если обрыв
  произошёл после чтения `15 03`/`14 01`, но до подписки сервиса — обновление
  не теряется вместе с проверкой `Ready`. Регрессионные Rust-тесты:
  `confirmed_timer_readout_survives_a_link_loss_after_the_15_03_report`,
  `confirmed_alarm_list_survives_a_failed_link_after_the_14_01_report`.
- `sleep_audio` использует общую двухкомандную оркестрацию и сохраняет
  `SleepAudioPartial`/`SleepAudioMismatch`; неожиданный diagnostic `Probe` не
  становится применённым значением и отображается `UnsupportedOutcome`.
- Удалена старая конверсия `From<CommandOutcome>` со снимком на пустом
  `Readout`; все снимки результата записи строятся с подтверждённым readout.
  Устаревшие комментарии в `service.rs` и `lib/src/client/catalog.rs`
  исправлены: общий каталог потребляется CLI, Desktop и Android-экраном.

### D1202/D1202C и A3951/A3949

- `RfcommServiceUuid.select` сохраняет точный UUID текущего соединения
  (`D1202_SERVICE_ID`/`D1202C_SERVICE_ID`) и никогда не берёт вариант из
  сохранённой модели. `isAmbiguousFamily` определяет одновременное наличие
  обоих записанных UUID.
- **Исправление P2:** при противоречивых обоих UUID `ModularSessionTarget.Rfcomm`
  и UniFFI-цель получают `ambiguousModel = true`, при этом `service_uuid` —
  реальный обнаруженный family-сервис для открытия сокета.
  `ModularSessionService.open_real` в этом случае создаёт провайдер с
  `pinned_service`: платформенный коннектор открывает и проверяет реальный
  сервис, а `ConnectTarget.service` остаётся `None`, поэтому Rust
  `identify_state_hinted` возвращает `ReadOnly(AmbiguousModel)` без каталога и
  записи. Это работает без SPP и без другого vendor-сервиса в discovery.
- Восстановление/повтор реальной RFCOMM-цели заново читает UUID через
  `ModularTargetResolver.refreshRfcommTarget`; старый UUID не переиспользуется.
  Явная демо-цель A3954 по-прежнему не читает RFCOMM UUID.
- Реальный JVM-сценарий через сгенерированный UniFFI и настоящий
  `ModularDeviceService`/`AutoConnectCoordinator`:
  `ModularSleepEndToEndTest.d1202cToD1202RecoveryUsesTheCurrentUuidThroughTheRealSessionBinding`
  — первый Ready `D1202C`, обрыв, смена discovery на `D1202`, восстановление
  открывает второй UUID и даёт Ready `D1202`.
- A3951 различается с A3949 по отдельному `01 05` identity и серийному префиксу
  A3949 в 88-байтной форме; Android boundary подтверждает, что A3951 получает
  только свои строки общего каталога без синтеза неподтверждённых shared
  sub-mode строк. A3949 сохраняет свой read-only custom каталог.

### Kotlin / Compose

- Штатный `ModularDeviceSettingsScreen` показывает строки D1301 через
  существующие общие редакторы (`TimeOfDay`, `MultiSelect`, `I32Range`,
  `OptionalSelect`/`Select`, `Toggle`, `Action`). Группы Sleep и Alarms
  доступны из «Все настройки устройства». JVM-тесты фиксируют типы, категории,
  границы, привязку `createAlarm` к токену/ревизии; Compose-сценарий D1301
  исполнен на Pixel_8_Pro x86_64 API 37: полный instrumentation-прогон 42/42,
  включая D1301; эмулятор остановлен после прогона.
- Реальный D1301 сквозной JVM-тест через сгенерированный UniFFI-мост:
  `ModularSleepEndToEndTest.d1301CatalogIsReadAndWrittenThroughTheGeneratedUniffiBinding`
  — `ModularSessionService.openReal` + настоящая Rust-сессия/каталог с
  подставным только Android RFCOMM-коннектором; читает каталог, пишет
  `autoStopTimer`, создаёт/редактирует/удаляет будильники и проверяет
  подтверждённые ревизии и исходящие байты.

## Приёмка #429 → код, тест, результат

| Критерий #429                                                                                                                                       | Код / контракт                                                                                                                                                  | Доказательство                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| --------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1301: чтение/изменение/сохранение будильников, таймера, режима сна и связанных настроек; единицы и границы                                         | `catalog::setting`/`command`, целевой `Readout`, `write_setting`, общие редакторы                                                                               | Rust boundary: `d1301_targeted_timer_and_alarm_rows_arrive_on_the_confirmed_revision`, `d1301_timer_writes_publish_confirmed_revisions_and_stay_reversible`, `d1301_state_backed_sleep_controls_are_confirmed_by_fresh_state` (включая кнопки, `defaultListeningMode`, `lowBatteryPrompt`, `noiseCancelingPrompt`), `d1301_alarms_are_created_edited_confirmed_and_deleted`, `d1301_sleep_audio_mismatch_is_reported_by_the_service`; unit `lib::client::catalog::tests::d1301_timer_and_alarm_rows_respect_confirmed_definitions_and_limits`; JVM real-binding `ModularSleepEndToEndTest.d1301CatalogIsReadAndWrittenThroughTheGeneratedUniffiBinding`; JVM mapping `ModularDeviceSettingsContentTest.d1301SleepAndAlarmRowsKeepTheirTypesCategoriesAndBounds`, `ModularSettingsWriterTest.aD1301AlarmActionIsBoundToTheDisplayedSessionAndConfirmedResult`; Compose `ModularDeviceSettingsScreenUiTest.d1301SleepAndAlarmsAreReachableFromTheStandardScreenAndSubmitCatalogWrites` (исполнен на Pixel_8_Pro x86_64 API 37: 9/9 в классе, 42/42 всего) |
| D1301: ограничения при смене состояния, нет неверных/неподдерживаемых элементов; обрыв после целевого отчёта                                        | `catalog::setting` полного списка/неизвестного флага, `value_is_valid`, `StaleRevision`, `UnsupportedOutcome` для probe, `apply_targeted_confirmation`          | Rust boundary: отказ до кадра для 0/241 минут, −1/1440 времени, 101 громкости, 11 snooze, отсутствующего `alarm3Time`, `serialNumber`; `d1301_alarms_are_created_edited_confirmed_and_deleted` (пятый будильник / отказ `createAlarm` / удаление); `d1301_unknown_timer_enable_hides_timer_and_duration_before_a_frame`; `d1301_unanswered_targeted_report_times_out_to_absent_rows_and_a_new_session_has_no_stale_readout` (таймаут `15 03`, пустой новый readout); `confirmed_timer_readout_survives_a_link_loss_after_the_15_03_report`, `confirmed_alarm_list_survives_a_failed_link_after_the_14_01_report`                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| D1202/D1202C: различение по метаданным текущего соединения; неоднозначность → гарантированный ReadOnly; UUID не переиспользуется при восстановлении | `RfcommServiceUuid.select`/`isAmbiguousFamily`, `ModularRfcommTarget.ambiguousModel`, pinned-service провайдер, `refreshRfcommTarget`, `AutoConnectCoordinator` | Rust: `the_service_uuid_metadata_selects_the_d1202_family_code`, `a_contradictory_family_target_opens_read_only_through_its_real_service_without_spp` (без SPP/другого vendor), `a_non_discriminating_family_service_stays_read_only_without_any_write`; JVM real-binding `ModularSleepEndToEndTest.d1202cToD1202RecoveryUsesTheCurrentUuidThroughTheRealSessionBinding`, `ModularSleepEndToEndTest.contradictoryFamilyTargetStaysReadOnlyThroughTheRealBindingWithoutAnotherService`; JVM selection `contradictoryD1202FamilyUuidsUseTheRealServiceButMarkTheModelAmbiguous`, `contradictoryFamilyUuidsWithoutAnyOtherServiceStillSelectTheRealService`, `refreshingARealTargetReadsTheCurrentServiceUuidAgain`; coordinator `contradictoryFamilyUuidsArePropagatedAsAnAmbiguousRealTarget`, `recoveryReResolvesTheCurrentRealServiceUuidInsteadOfReusingTheOldOne`                                                                                                                                                                                    |
| Остальные специальные строки A0: владелец исправления или согласованное исключение                                                                  | Матрица и `docs/model-parity-android.md`                                                                                                                        | A3949/A3951: `a3949_catalog_contains_only_its_own_rows_and_keeps_the_read_only_curve`, `a3951_is_distinct_from_a3949_and_publishes_only_its_shared_catalog`; explicit gaps/ownership: EXC-001 (serial), EXC-003 (peer-записи, #428/#431), EXC-005 (нет detection bit), EXC-011 (у A3951 нет команды выбора sub-mode), EXC-013 (desktop-исключение D1301 `noiseCanceling`; Android-путь читает/пишет, закрытие строки — #431)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Матрица: проверенные значения, отказ до кадра, результат подтверждения; без физической приёмки                                                      | `docs/model-parity-android.json`, `docs/model-parity-android.md`                                                                                                | Обновлены 6 строк D1301/D1202/D1202C (`newPath`, `gap.reason`), `notes` D1202/D1202C и причины специальных `capabilityGaps`; статусы остаются `gap` #431. `python scripts/model_parity_android.py --check` зелёный (A0); `--strict` ожидаемо 281 блокер. Физическая приёмка не заявлена                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

## Изменённые строки Android-матрицы и общие контракты для #431

- JSON: `D1301/read-settings`, `D1301/write-settings`, `D1202/read-settings`,
  `D1202/write-settings`, `D1202C/read-settings`, `D1202C/write-settings`
  (`newPath`, `gap.reason`), `notes` D1202/D1202C; причины `capabilityGaps` у
  D1301 (`noiseCanceling`, `serialNumber`), D1202/D1202C
  (`dualConnectionsDevices`, `serialNumber`, `windNoiseDetected`), A3949
  (`serialNumber`) и A3951 (`customNoiseCanceling`, `noiseCancelingMode`,
  `transparencyMode`, `serialNumber`). Статусы/счётчики и строки
  A3949/A3951 не менялись.
- `android/src/modular/catalog.rs`: внутренняя сигнатура
  `catalog_from_state(&DeviceState, &Readout)`.
- `android/src/modular/types.rs`: `snapshot_from_state_with_readout`,
  `view_from_session(view, session_token, displayed_revision, &readout)`;
  удалён старый `From<CommandOutcome>`/`snapshot_from_state` с пустым Readout.
  Поля `ModularSnapshot`, `ModularSessionView`, `ModularWriteResult` не менялись.
- `android/src/modular/service.rs`: `ServiceState.raw_revision/readout`,
  `mirror_views`/`publish_if_new`/`read_targeted`, `publish`,
  `targeted_confirmation_view`/`targeted_confirmation_snapshot`/
  `apply_targeted_confirmation`/`confirm_targeted_write`, `dispatch_outcome`,
  `write_result_from_outcome`, `dispatch_write`/`apply_mode`; `write_setting`
  проверяет отображаемую и raw-ревизию раздельно. Эти участки — вероятные
  конфликты с #425/#426/#428/#430 при сборке #431; контракт: `writeSetting`
  принимает отображаемую `revision`, сервис хранит соответствие raw-ревизии,
  не переиспользует `Readout` между сессиями и сохраняет подтверждённый
  Readout на `last_confirmed` при обрыве.
- `android/src/modular/rfcomm.rs` + `service.rs`: `ModularRfcommTarget` получил
  UniFFI-поле `ambiguousModel: boolean`; `AndroidRfcommTransportProvider`
  получил pinned-service путь для открытия реального сокета без model hint.
  Kotlin `ModularSessionTarget.Rfcomm`/`ModularDeviceService` передают флаг.
  Это **изменение UniFFI-записи**, привязки перегенерированы; при сборке #431
  нужно сохранить поле (остальные ветки его не используют).
- `lib/src/client/catalog/alarms.rs`: `autoStopTimerDuration` требует известный
  enable-флаг; `createAlarm` отсутствует при пяти записях. Общее правило
  Desktop/CLI; полные тесты `openscq30-lib`/`openscq30-cli` прошли.
- Kotlin: `RfcommServiceUuid.select`/`isAmbiguousFamily`,
  `ModularTargetResolver.refreshRfcommTarget`, `AutoConnectCoordinator`
  (`startAttempt`/`runAttempt` с refresh реальной цели), `ModularTargetResolver`
  и `ModularDeviceService`.

## Команды и результаты

Gradle запускался из `android/` с `. D:\Projects\OpenSCL4-toolchains\env.ps1`
(JDK 21, Rust 1.99.1, Android SDK 37/NDK 29.0.14206865). Эмулятор и реальные
устройства в этом проходе не запускались.

| Команда                                                                                                                                                                            | Результат                                                                                                                                                                                                                                       |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                                                                                          | PASS                                                                                                                                                                                                                                            |
| `cargo test --locked -p openscq30-android` / `-p openscq30-android -p openscl4-profiles -p openscl4-models -p openscl4-session -p openscl4-transport-mock -p openscl4-diagnostics` | PASS: `openscq30-android` 109 тестов, 0 failed; остальные пакеты — 0 failed                                                                                                                                                                     |
| `cargo test --locked -p openscq30-lib -p openscq30-cli`                                                                                                                            | PASS: lib 397 unit + integration/doc, CLI 78 unit + все integration (включая `pilot_d1301`/`pilot_d1202`), 0 failed                                                                                                                             |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                                                                      | PASS (1 тест)                                                                                                                                                                                                                                   |
| `cargo clippy --locked -p openscq30-android -p openscq30-lib -p openscq30-cli --all-targets -- -D warnings`                                                                        | PASS                                                                                                                                                                                                                                            |
| `python scripts/model_parity_surfaces.py --check`                                                                                                                                  | PASS                                                                                                                                                                                                                                            |
| `python scripts/model_parity_android.py --check`                                                                                                                                   | PASS (A0; 281 blocking для A6: 194 row gaps + 87 открытых capabilityGaps)                                                                                                                                                                       |
| `python scripts/model_parity_android.py --check --strict`                                                                                                                          | ожидаемо FAIL: 281 блокер (не менялось)                                                                                                                                                                                                         |
| `python -m unittest discover -s scripts/tests -v`                                                                                                                                  | PASS: 219 тестов                                                                                                                                                                                                                                |
| `ktlint --editorconfig=.editorconfig <изменённые Kotlin-файлы>`                                                                                                                    | PASS                                                                                                                                                                                                                                            |
| `prettier --check <изменённые Markdown>`                                                                                                                                           | PASS                                                                                                                                                                                                                                            |
| `:app:generate-uniffi-bindings-debug-x86_64`                                                                                                                                       | PASS; привязки перегенерированы с `ModularRfcommTarget.ambiguousModel`                                                                                                                                                                          |
| `.\gradlew.bat :app:testX86_64DebugUnitTest`                                                                                                                                       | PASS: 575 JVM-тестов (включая 3 real-binding в `ModularSleepEndToEndTest`), 0 failed; Robolectric 1 тест, 0 failed                                                                                                                              |
| `.\gradlew.bat :app:compileX86_64DebugAndroidTestKotlin`                                                                                                                           | PASS (Compose-тест скомпилирован)                                                                                                                                                                                                               |
| `.\gradlew.bat :app:connectedX86_64DebugAndroidTest '-Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000'`                                                          | PASS: Pixel_8_Pro x86_64 API 37; 42/42 instrumentation, 0 failed (D1301 Compose — 2.550s); эмулятор остановлен                                                                                                                                  |
| `.\gradlew.bat :app:assembleX86_64Debug :app:assembleX86_64DebugAndroidTest`                                                                                                       | PASS (оба APK собраны)                                                                                                                                                                                                                          |
| CI на итоговом SHA                                                                                                                                                                 | workflow `lint.yml`, `test.yml`, `test-android.yml` на новом SHA; см. GitHub checks/отчёт lead                                                                                                                                                  |
| Приватность                                                                                                                                                                        | `no_device_identifier_reaches_the_catalog_snapshot`, `a_contradictory_family_target_opens_read_only_through_its_real_service_without_spp`, MAC-проверка матрицы и JVM-тесты прошли; новые данные не содержат адресов/серийников/имён источников |

## Не проверено и ограничения

- **AVD:** Полный `:app:connectedX86_64DebugAndroidTest` с
  `uiTimeoutMillis=60000` прошёл на Pixel_8_Pro x86_64 API 37: 42/42 теста,
  0 failed, включая
  `ModularDeviceSettingsScreenUiTest.d1301SleepAndAlarmsAreReachableFromTheStandardScreenAndSubmitCatalogWrites`
  (2.550s; класс 9/9). Первый прогон выявил дефект селектора самого Compose-теста:
  после открытия overflow-меню текст «All device settings» совпадал и с карточкой
  overview, и с пунктом меню (`Found 2 nodes`). Тест исправлен на прямой клик по
  карточке overview (`performScrollTo().performClick()`); приложение/логика не
  менялись, повторный полный прогон зелёный. Эмулятор остановлен (`adb emu kill`),
  устройств в `adb devices` нет.
- Нет физических D1301/D1202/D1202C/A3951; протокол не расширялся, проверены
  виртуальные транспорты Rust boundary и подставной Android RFCOMM-коннектор в
  реальном UniFFI JVM-тесте. Реальные Bluetooth-сокеты, GPS/присутствие и
  аппаратная приёмка — #276.
- `ModularWriteResult` не получил новых вариантов: `AutoStopTimer`/`Alarms`
  представлены как `Applied` с подтверждённым снимком и обновлённым каталогом;
  неожиданный `Probe` в пути записи отображается `UnsupportedOutcome`.
- Проверка неоднозначности D1202/D1202C на реальном устройстве, сообщающем
  одновременно оба UUID, не выполнялась. Контракт проверен на JVM и Rust
  boundary, включая отсутствие SPP/другого vendor: Kotlin открывает реальный
  family-сервис с `ambiguous_model = true`, Rust не получает model hint и
  возвращает `ReadOnly(AmbiguousModel)`. Другой вызывающий код обязан выставлять
  флаг сам; без него цель ведёт себя как обычная (это явный параметр записи).
- `capabilityGaps` не переводились в `resolved`/`exception`: открытые shared
  пробелы остаются 87, A6 strict ожидаемо красный; их закрытие или согласование
  исключений — владелец #431 (см. причины в матрице).
