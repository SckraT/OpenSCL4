# #431 — Android A6: виртуальный паритет 40 моделей на одном SHA и строгий gate в CI

Тикет: [#431](https://github.com/SckraT/OpenSCL4/issues/431), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261), условия
[#143](https://github.com/SckraT/OpenSCL4/issues/143#issuecomment-7135073153).
Этот отчёт — самопроверка; независимое ревью организует координатор отдельно.

- Worktree: `D:\OpenSCL4-wt\android-431-parity`, ветка `codex/android-431-parity`.
- Draft PR: [#464](https://github.com/SckraT/OpenSCL4/pull/464), база
  `integration/android-431-base`.
- **BASE SHA:** `2795e0aa0d5bf9475e95fb12ef33cdba9ac14920` (в истории #421/#297/#422/#423/#424/#425–#430).
- **Проверенная ревизия кода, тестов, матрицы и CI:** `d8f3e1f88e3794e8fcdc1c137a6c9534388c0e43`.
  Этот отчёт добавлен поверх doc-only коммитом; окончательный head ветки — в PR.
- `master` не менялся; default backend, legacy, applicationId, versionCode и подпись не менялись.
  Телефон и #276 не запускались.

## Итог A6

| Показатель                                                | Значение                                                 |
| --------------------------------------------------------- | -------------------------------------------------------- |
| Модельных кодов                                           | 40                                                       |
| Строк матрицы всего                                       | 194 = 160 модельных + 34 прикладные                      |
| `verified`                                                | **194** (160 + 34)                                       |
| `gap` / `unknown` / `exception`                           | **0 / 0 / 0**                                            |
| Android-исключения                                        | 0; `ownerDecisions` = `{}`, реестр исключений пуст       |
| `capabilityGaps`                                          | **87**, все `resolved`; 0 открытых                       |
| `python scripts/model_parity_android.py --check`          | PASS (A0)                                                |
| `python scripts/model_parity_android.py --check --strict` | **PASS**, `green in A6 strict mode`, `blockingA6=0`      |
| `python scripts/model_parity_surfaces.py --check`         | PASS; знаменатель **3403/3403**, Desktop/CLI не менялись |

Строгая проверка теперь обязательна в `.github/workflows/test-android.yml`; там же
запускаются `model_parity_surfaces.py --check`, оба Android-режима, полный
`python3 -m unittest discover -s scripts/tests -v`, Rust boundary-тесты Android и
корпус 503 кадров. Отрицательные тесты на копии матрицы проверяют exit 2 на
удалённую строку, неверную test-ссылку и неизвестный статус, а также exit 1 при
открытом `capabilityGap`.

## Эталон и проверка на границе клиента

`android/src/modular/parity_tests.rs` открывает для каждого из 40 кодов тот же
`ModularSessionService` (UniFFI-граница), что и Kotlin-клиент, через виртуальный
транспорт; исходящие кадры записываются отдельным recorder-ом. Тестов три:

1. `all_forty_models_match_the_reference_snapshot_availability_and_refuse_gap_rows`
    - эталонный снимок — закоммиченный `docs/model-parity-android-legacy-demo.json`
      (санитизированная выгрузка legacy-каталога #421), а не production-константы;
    - для каждого кода сверяются `snapshot.model`, набор id каталога и для каждой
      строки вариант `Setting`, опции/диапазоны/полосы/число пресетов; выбранное
      значение обязано принадлежать множеству опций эталона (демо-значение legacy
      не является состоянием виртуального устройства, поэтому его точное значение
      не требуется);
    - допустимые отличия от legacy-снимка объявлены явно: 87 shared-поверхностных
      `capabilityGaps`, скрытые/недоступные строки по общему правилу, явный список
      state-backed дополнений общего каталога (A3116 `voicePrompt`, A3909/A3944
      `twsStatus`, A3944 `customEqualizerProfile`, A3947 `windNoiseDetected`,
      A3954 `manualNoiseCanceling`, A3959 `gamingMode`, D1301 записи будильников) и
      нормализации, перечисленные в ограничениях ниже;
    - доступность каждой строки сверяется с независимо вычисляемым общим правилом
      на подтверждённом состоянии (one-earbud `RequiresBothEarbuds`, read-only
      кривая `ModelWithoutWrite`), а `Hidden`/`Disabled` — с отдельно записанным
      правилом зависимостей `clientSettingsPresentation` на значениях этого снимка;
    - для каждого `capabilityGap`: отсутствующая строка → запись
      `Rejected(UnsupportedSetting)` до кадра; read-only/unavailable строка →
      `Rejected(UnavailableSetting)` до кадра; три подтверждённых Android-случая
      (`A3116` `customEqualizerProfile`/`volumeAdjustments`, `D1301`
      `noiseCanceling`) разрешены и покрыты отдельными тестами. После всех отказов
      число записанных кадров не изменилось.
2. `all_forty_models_round_trip_a_writable_control_and_restore_it`
    - для каждого кода выбирается доступная управляющая строка (select/optional
      select/toggle/i32 range/equalizer) и выполняется **явная запись →
      `Applied` со свежим снимком → возврат исходного значения → `Applied`**;
      проверяется, что оба явных кадра прошли транспорт. Кандидаты, на которых
      конкретный виртуальный mock не подтверждает запись, не засчитываются:
      тест идёт к следующему подтверждённому control; если ни один не подтверждён —
      падение с перечнем попыток. A3909 проверяется на подключённой паре (общий
      каталог открывает equalizer только тогда) через обратимый local-profile
      `add/remove` без кадра; A3116 — отдельным `customEqualizerProfile`-тестом.
3. `a3116_local_profile_gap_row_is_writable_and_reversible`
    - `customEqualizerProfile` (capabilityGap A3116) присутствует, `Available`,
      `add` → `Applied` с именем в свежем снимке, `remove` → `Applied`, оба без
      кадра в транспорт.

Дополнительно закрыты найденные A6 расхождения:

- **A3876 `Lights`**: у A3876 legacy-таблица кнопок содержит действие `Lights`
  (wire id 14), но общий `ACTION_NAMES` в `lib/src/client/catalog.rs` его не
  знал, поэтому `leftDoublePress` и др. не предлагали опцию. Добавлено
  `(14, "Lights")`; эталонный снимок теперь сверяет её наличие.
- **Настройки слотов уведомления в закрытом экране**: `ModularDeviceSettingsScreen`
  открывает существующий `StatusNotificationScreen` из `SettingsPage`, а
  `OpenSCQ30RootViewModel` читает/пишет Room-строки
  `FeaturedSettingSlot`/`QuickPresetSlot` по legacy-ключу модели. Тем самым
  закрыты `featured-setting.slot-config` и `quick-preset.slot-config`.
- **`device.*`**: добавлен тест пары/list/unpair на настоящей in-memory
  `OpenScq30Session` → сохранённая запись → `ModularTargetResolver` →
  `MODULAR_DEMO`, а удаление только этой пары.
- **`storage.preferences`/`storage.whats-new`**: Robolectric-тест ключей и
  значений `preferences`/`whats-new` после пересоздания хранилищ.
- Python-тесты: обновлены итоговые числа, добавлены мутационные тесты строгого
  gate на копии матрицы и тест обязательных шагов workflow.

## Обязательные сценарии и ссылки на тесты

| Сценарий                                                        | Тест/измерение                                                                                                                                                                                                                                                                                                                              |
| --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Все 40 кодов: снимок, доступность, capabilityGaps               | `android/src/modular/parity_tests.rs::all_forty_models_match_the_reference_snapshot_availability_and_refuse_gap_rows`                                                                                                                                                                                                                       |
| Все 40 кодов: обратимая запись + подтверждение свежим снимком   | `android/src/modular/parity_tests.rs::all_forty_models_round_trip_a_writable_control_and_restore_it`; `a3116_local_profile_gap_row_is_writable_and_reversible`                                                                                                                                                                              |
| A3954 смена и возврат режима                                    | `catalog_tests::a3954_mode_write_restores_the_remembered_strength_through_the_shared_catalog`; `tests::virtual_a3954_opens_changes_restores_and_closes`                                                                                                                                                                                     |
| A3954 LDAC/жест/потеря ACK                                      | `an_a3954_ldac_catalog_toggle_is_confirmed_by_fresh_state_and_reversible`; `a3954_gesture_write_reaches_the_family_command_and_restores_the_original_action`; `a_lost_confirmation_is_a_typed_failure_and_keeps_the_devices_fresh_state`                                                                                                    |
| A3062: сохранение EQ при смене режима                           | `catalog_tests::a_custom_curve_survives_a_mode_change_on_a3954_and_a3062`; `a3062_submodes_come_from_its_catalog_and_a_mode_write_is_confirmed_by_fresh_state`                                                                                                                                                                              |
| A3949 один наушник (host/side/availability), read-only кривая   | `a3949_one_earbud_uses_the_present_host_side_and_refuses_the_absent_side_before_a_frame`; `a3949_one_earbud_refuses_a_host_side_change_on_the_fresh_read_before_a_frame`; `a3949_unknown_host_refuses_a_button_action_before_a_frame`; `a3949_catalog_contains_only_its_own_rows_and_keeps_the_read_only_curve`                             |
| D1202/D1202C: UUID текущего соединения, ReadOnly, без SPP       | `rfcomm_tests::the_service_uuid_metadata_selects_the_d1202_family_code`; `a_contradictory_family_target_opens_read_only_through_its_real_service_without_spp`; `a_non_discriminating_family_service_stays_read_only_without_any_write`; JVM `ModularSleepEndToEndTest::d1202cToD1202RecoveryUsesTheCurrentUuidThroughTheRealSessionBinding` |
| Потеря ACK/обрыв и отсутствие автоповтора                       | `a_lost_confirmation_is_a_typed_failure_and_keeps_the_devices_fresh_state`; `a_lost_equalizer_confirmation_is_typed_and_a_reconnect_does_not_repeat_the_write`; `a_lost_reset_ack_is_a_typed_failure_without_an_automatic_repeat`; `an_interrupted_ldac_write_is_not_repeated_after_fresh_synchronization`                                  |
| A3909 ACK пользовательской кривой / пресет по свежему состоянию | `a3909_acknowledges_a_custom_equalizer_curve_while_a_factory_preset_confirms_from_state`; `a3909_captured_disconnected_pair_refuses_both_equalizer_rows_before_a_frame`                                                                                                                                                                     |
| A3116 девять полос и custom profile                             | `a3116_offers_nine_whole_decibel_bands_and_refuses_other_shapes_before_a_frame`; `parity_tests::a3116_local_profile_gap_row_is_writable_and_reversible`                                                                                                                                                                                     |
| D1301 sleep/будильники                                          | `d1301_timer_writes_publish_confirmed_revisions_and_stay_reversible`; `d1301_state_backed_sleep_controls_are_confirmed_by_fresh_state`; `d1301_alarms_are_created_edited_confirmed_and_deleted`; `d1301_unknown_timer_enable_hides_timer_and_duration_before_a_frame`                                                                       |
| 503 кадра                                                       | `core/crates/protocol/tests/conformance.rs::tests::decodes_all_outbound_conformance_frames` (см. ниже)                                                                                                                                                                                                                                      |

## Команды и результаты

Все команды — из корня worktree; Gradle — из `android/` с
`. D:\Projects\OpenSCL4-toolchains\env.ps1` (JDK 21, Rust 1.99.1, Android
SDK 37/NDK 29.0.14206865).

| Команда                                                                                                     | Результат                                                       |
| ----------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                   | PASS                                                            |
| `cargo test --locked -p openscq30-android -p openscl4-profiles`                                             | PASS: 162 + 7, 0 failed (включая 3 новых parity-теста)          |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                     | PASS: 1477, 0 failed                                            |
| `cargo test --locked -p openscl4-diagnostics`                                                               | PASS: 57, 0 failed                                              |
| `cargo test --locked -p openscl4-protocol --test conformance`                                               | PASS: 1/1                                                       |
| `cargo test --locked -p openscq30-lib`                                                                      | PASS: 435, 0 failed (2 doc ignored)                             |
| `cargo test --locked -p openscq30-cli --lib`                                                                | PASS: 79, 0 failed                                              |
| `cargo clippy --locked -p openscq30-android -p openscq30-lib -p openscq30-cli --all-targets -- -D warnings` | PASS                                                            |
| `python -m unittest discover -s scripts/tests`                                                              | PASS: **223** теста                                             |
| `python scripts/model_parity_surfaces.py --check`                                                           | PASS (green; 3403/3403)                                         |
| `python scripts/model_parity_android.py --check`                                                            | PASS (A0 green)                                                 |
| `python scripts/model_parity_android.py --check --strict`                                                   | PASS (A6 green; 194 verified, 87 resolved, 0 gaps)              |
| `ktlint --editorconfig=.editorconfig` по изменённым Kotlin                                                  | PASS                                                            |
| `prettier --check docs/model-parity-android.md`                                                             | PASS                                                            |
| `:app:generate-uniffi-bindings-debug-x86_64`                                                                | PASS (UniFFI-интерфейс не менялся; привязки сгенерированы)      |
| `:buildSrc:test`                                                                                            | PASS: 4                                                         |
| `:app:testX86_64DebugUnitTest`                                                                              | PASS: 622, 0 failed (включая новые JVM-тесты)                   |
| Robolectric (`testX86_64DebugUnitTestRobolectric`)                                                          | PASS: 8, 0 failed                                               |
| `:app:compileX86_64DebugAndroidTestKotlin`                                                                  | PASS                                                            |
| `:app:assembleX86_64Debug :app:assembleX86_64DebugAndroidTest`                                              | PASS                                                            |
| `:app:connectedX86_64DebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000`   | PASS: **67/67**, 0 failed, 0 skipped; Pixel_8_Pro x86_64 API 37 |

## Эмулятор A6

- AVD: `Pixel_8_Pro` (`emulator-5554`), ABI **x86_64**, Android 17 / **API 37**
  (`sdk_gphone16k_x86_64`); запускался headless: `-no-window -no-audio
-no-boot-anim -gpu swiftshader_indirect -no-snapshot-load`.
- Полный `connectedX86_64DebugAndroidTest` с `uiTimeoutMillis=60000`: **67/67**,
  0 failures/errors/skipped. В том числе новые
  `ModularDeviceSettingsScreenUiTest.notificationSlotConfigurationIsReachableFromTheStandardClosedModeScreen`
  (закрытый экран → Settings → Notification controls → строки слотов; для этого
  теста выдан `POST_NOTIFICATIONS` через `GrantPermissionRule`).
- Штатный выбор сохранённого устройства: `addAndConnectToDemoDevice` берёт
  сохранённую запись из `pairedDevices` и нажимает её строку в My devices;
  `ModularDeviceScreenLifecycleTest`, `ModularDeviceSettingsScreenUiTest`,
  `ModularProfilesAndPresetsUiTest` и `ModularSystemSurfacesInstrumentedTest`
  проходят на реальном `DeviceService`/Compose.
- Compose и системные действия: `ModularDeviceSettingsScreenUiTest` (19 тестов,
  включая новый слот-тест), `ModularSystemSurfacesInstrumentedTest` (8 тестов:
  foreground-уведомление из общего снимка, избранные настройки, PendingIntent
  действий и устаревшие sequence/ревизия/поколение, виджет/Glance, плитка LDAC,
  read-only/Reconnecting, фон/пересоздание Activity/одно уведомление,
  closed→legacy handover).
- Отмена/смена устройства, повторный вход, фон и восстановление:
  `ModularDeviceScreenLifecycleTest` (3 теста: цикл режима + поворот/пересоздание/
  фон, подтверждённое изменение в фоне, EQ/режим на одной сессии);
  `ModularPilotSessionReplacementTest`, `AutoConnectCoordinatorTargetTest` и
  Robolectric-тесты закрытого режима выполнялись на JVM-хосте.
- Отсутствие старого контроллера: `ModularDeviceScreenLifecycleTest` проверяет,
  что в closed mode не создаётся legacy `DeviceSettingsManager` (и не
  вызывается legacy-путь); `ModularSystemSurfacesInstrumentedTest` проверяет,
  что legacy `NotificationBuilder` не публикует в closed mode, а единственное
  уведомление приходит из общего снимка.
- Отказ реального транспорта не подменяется demo: JVM
  `AutoConnectCoordinatorTargetTest.aRealOpenFailureNeverStartsTheDemoOrASecondBackend`
  и Robolectric
  `ClosedModeSystemSurfacesRobolectricTest.missingBluetoothConnectPermissionRefusesARealTargetWithoutSimulatorFallback`.
  На эмуляторе реальный RFCOMM не поднимался (virtual A3954).
- Разделение: **Rust host** — boundary-снимки/round-trip всех 40 кодов и
  семейные тесты; **JVM/Robolectric host** — Kotlin-состояние, presenters,
  on-device-like permission/preferences/widget/notification-проекции,
  настоящий UniFFI для D1301/D1202; **эмулятор** — реальный Android
  `DeviceService`, Compose, уведомление/виджет/плитка, lifecycle и новые
  настройки слотов; **телефон** — не запускался, только #276.
- После прогона эмулятор остановлен (`adb emu kill`), `adb devices` пуст.

## 503 кадра

`core/data/README.md` и `core/data/conformance.json` фиксируют 503 полных
исходящих кадра Soundcore (`"count": 503`), `core/crates/protocol/tests/conformance.rs`
имеет `FRAME_COUNT: usize = 503`. Отдельная проверка:

```text
cargo test --locked -p openscl4-protocol --test conformance
test tests::decodes_all_outbound_conformance_frames ... ok
test result: ok. 1 passed; 0 failed; 0 ignored
```

Это отдельный тест корпуса, а не подмена другим тестом. Он также добавлен в
обязательные шаги `test-android.yml`.

## Приватность и миграции

- В отчёт, матрицу, тесты и логи не включены MAC/серийники/имена источников.
  Новые тесты используют только синтетические адреса (`00:00:00:00:00:00`) и
  проверяют отсутствие идентификаторов в проекциях; тесты матрицы/фикстуры и
  MAC-проверка `model_parity_android.py` проходят.
- `MigratedProfileStoreTest` и `MigratedRoomQuickPresetSlotTest` проходят;
  новые Robolectric-тесты подтверждают сохранение ключей/значений
  `preferences` и `whats-new`, а JVM-тест — чтение/запись слотов Room по
  legacy-ключу модели. `ModularConnectionSelectionTest` проверяет сохранение/
  удаление пары в настоящей in-memory сессии.
- applicationId, versionCode, подпись, формат хранилищ, default backend и
  legacy-путь не менялись. Ни одна задача не закрыта.

## Ограничения и что осталось ручным

- **Телефон/#276:** аппаратная приёмка, реальный RFCOMM/ACL, 30-секундное
  восстановление с выключенным автозапуском, реальные системные нажатия в
  шторке/плитке, отзыв разрешений на лету, подписанное обновление 1.x — не
  проверялись в #431.
- **Виртуальность:** 40 кодов проверены на mock-транспортах с закоммиченными
  fixtures/state; это не независимое подтверждение физического устройства.
- **Per-model surface UI:** снимок/доступность/отказ проверены для каждого кода
  на Rust/UniFFI boundary; рендер уведомления/виджета для каждой модели не
  запускался отдельным Compose-тестом — он опирается на общий surface-код
  (проверен JVM/эмулятором на A3954 и модельных Compose-тестах A3062/A3949/D1301).
- **Нормализации общего каталога против legacy-снимка (не gaps):** пресеты
  эквалайзера используют полную шкалу модели (`-120..134`/целые дБ вместо
  записанных в demo-снимке пресетных `-60..60`), кнопочные `Select` стали
  `OptionalSelect` (None для disabled), у A3945 disabled-кнопки дают `None`,
  опция `AirplaneMode` A3954 исключена как объявленный gap `airplaneMode`, а
  A3876 `Lights` восстановлена. Выбранные demo-значения legacy-снимка не
  сравниваются на равенство (виртуальное состояние — отдельный эталон);
  сравниваются тип, варианты, диапазоны, полосы и число пресетов.
- **Эмулятор:** реальный транспорт не поднимался (virtual A3954); системные
  нажатия в SystemUI (шторка/Quick Settings) и launcher-виджет не
  автоматизированы — проверены PendingIntent/BroadcastReceiver/Glance
  DataStore/плитка состоянием, как в #430. Реальный системный перезапуск и
  отзыв разрешений на лету — Robolectric/#276.
- **Ревью:** независимое ревью не выполнялось; этот отчёт — самопроверка.
  CI-статус на проверенной ревизии — см. ссылки ниже.

## Передача #276

Default backend остаётся legacy. Закрытый режим включается **явно**:

1. В `Settings` приложения (или через `SharedPreferences("preferences")`, ключ
   `modularSession`) включить тумблер **«Modular session (closed pilot)»**
   (`Preferences.modularSession`). Для виртуальной Liberty 4 Pro отдельный
   экран «Modular session pilot» открывает demo; для телефона нужен реальный
   сохранённый A3954, не demo-запись.
2. Собрать кандидат из принятой ревизии (не из промежуточной ветки до merge)
   существующим signing-ключом:
   `python scripts/release.py build android --abi arm64-v8a`
   (PowerShell: см. `docs/build-android.md#release-or-preview-apks`; нужен
   `android/openscl4-keystore.properties`). Зафиксировать SHA исходников,
   SHA-256 APK, ABI/API, версию/versionCode и сертификат; **не публиковать**
   MAC, серийники, имена источников и содержимое пользовательских данных.
3. До установки сохранить снимок данных 1.x (включая 1.0.2): устройства,
   профили EQ, быстрые пресеты, слоты уведомлений, настройки виджета.
   Проверить совпадение package/applicationId и сертификата подписи и рост
   `versionCode`. Установить подписанный APK поверх (`adb install -r`, без
   `adb uninstall` и без очистки данных), затем запустить приложение и
   убедиться, что данные 1.x на месте.
4. Включить тумблер, выбрать **сохранённый реальный A3954**, проверить:
    - один сокет/одна сессия, отсутствие legacy-контроллера и отсутствие
      demo-подмены при отказе реального транспорта;
    - обратимую запись (например, режим NoiseCanceling → Normal → исходный),
      подтверждение по свежему чтению и возврат исходного значения; аналогично
      LDAC/EQ; A3062 — сохранение EQ при смене режима, A3949 — один наушник;
    - уведомление, виджет, плитку LDAC, слоты уведомлений (Settings →
      Notification controls), профили/пресеты, поворот/фон/повторный вход/
      отмену/смену устройства;
    - обрыв RFCOMM при активном ACL (30-секундное окно, восстановление даже при
      выключенном автозапуске, запись только после свежей синхронизации;
      явное отключение отменяет попытки), затем выключить тумблер и проверить,
      что legacy-путь по-прежнему работает.
5. Результаты #276 оформить таблицей SHA → APK SHA-256 → API/ABI →
   модель/прошивка → источник ответа → факт восстановления данных; скриншоты
   и логи обезличить. #276 остаётся открытой; #431 ничего не закрывает.

## Ссылки CI

- PR: https://github.com/SckraT/OpenSCL4/pull/464
- Checks PR: https://github.com/SckraT/OpenSCL4/pull/464/checks
- Запуски ветки: https://github.com/SckraT/OpenSCL4/actions?query=branch%3Acodex%2Fandroid-431-parity

В workflow включён `cancel-in-progress: true` по workflow/PR, поэтому каждый
новый push (включая doc-only коммит этого отчёта) отменяет предыдущие запуски
той же ветки. Стабильные ссылки — Checks PR #464 и список запусков ветки;
итоговый статус на последнем SHA фиксируется в Checks/отчёте координатору.
На проверенной ревизии `d8f3e1f88e3794e8fcdc1c137a6c9534388c0e43` шаги
`test-android` «Check the Android parity inventory» и «Run Python script tests»
прошли; остальные шаги и workflow были отменены последующим doc-only push,
поэтому итоговый CI-статус — в Checks PR #464 на последнем SHA.
