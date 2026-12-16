# #431 — Android A6: виртуальный паритет 40 моделей, owner exceptions и строгий gate в CI

Тикет: [#431](https://github.com/SckraT/OpenSCL4/issues/431), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261), условия
[#143](https://github.com/SckraT/OpenSCL4/issues/143#issuecomment-7135073153).
Этот отчёт — самопроверка после второго раунда ревью PR #464; независимое
ревью организует координатор отдельно.

- Worktree: `D:\OpenSCL4-wt\android-431-parity`, ветка `codex/android-431-parity`.
- Draft PR: [#464](https://github.com/SckraT/OpenSCL4/pull/464), база
  `integration/android-431-base`.
- **BASE SHA:** `2795e0aa0d5bf9475e95fb12ef33cdba9ac14920`.
- **Проверенная ревизия:** HEAD ветки после второго раунда правок; окончательный
  SHA — в PR/Checks #464. Код, Rust/Android-тесты, JVM/Robolectric, полный
  эмуляторный набор и CI проверены на этом дереве; отчёт входит в тот же
  doc-only слой, что и предыдущие обновления evidence.
- `master` не менялся; default backend, legacy, applicationId, versionCode и
  подпись не менялись. Телефон и #276 не запускались.

## Итог A6 после второго ревью

| Показатель                                 | Значение                                                                                             |
| ------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| Модельных кодов                            | 40                                                                                                   |
| Строк матрицы всего                        | 194 = 160 модельных + 34 прикладные                                                                  |
| `verified`                                 | **68** = 34 write-строки + 34 прикладные                                                             |
| `exception`                                | **126** = 120 read-строк + 6 write-строк                                                             |
| `gap` / `unknown`                          | **0 / 0**                                                                                            |
| Android-исключения                         | **5**: AEXC-001 (120 read-rows), AEXC-002…AEXC-005 (6 write-rows)                                    |
| `ownerDecisions`                           | **2**: OD-001 (#138), OD-002 (#372); ссылки и summary в матрице                                      |
| `capabilityGaps`                           | **87**, все `resolved`; 0 открытых; 60 — owner-approved ограничения, 27 — подтверждены/восстановлены |
| `model_parity_android.py --check`          | PASS (A0), `blockingA6=0`                                                                            |
| `model_parity_android.py --check --strict` | **PASS**, `green in A6 strict mode`                                                                  |
| `model_parity_surfaces.py --check`         | PASS; 3403/3403, Desktop/CLI не менялись                                                             |

Высокоуровневая причина 126 exception-строк: гейт разрешает `exception` только
на всю строку, а каждая read-строка содержит `serialNumber` (и `caseSerialNumber`
у A3954), который по privacy decision #138 не публикуется. Это не означает
неподтверждённость остальных возможностей строки: каждая read-строка покрыта
boundary-тестом, per-model surface-тестами и capabilityGaps-доказательствами.
AEXC-001 — единственное исключение для всех read-строк; шесть write-строк
исключены по техническим/capture-ограничениям #372. Состав:

- AEXC-001: `all` models/capabilities, read-settings, read-settings-notification,
  read-settings-widget; decision **OD-001**, reference
  https://github.com/SckraT/OpenSCL4/issues/138#issuecomment-7133949820
  (owner SckraT, 2026-11-24). Приватность: модель и прошивка остаются, серийный
  номер может разбираться внутренне, но в `SessionView`/каталог/уведомление/
  виджет не попадает; `RedactedMac`/`RedactedSerial` на границе.
- AEXC-002: A3931/A3935 write-settings — disabled buttons без capture с
  включёнными кнопками (#372 EXC-008).
- AEXC-003: A3028/A3029 write-settings — `autoPowerOff` отсутствует в 60-byte
  состоянии; 67-byte документирован только для A3028, 70-byte layout без
  ExtraFields (#372 EXC-009).
- AEXC-004: A3951 write-settings — sub-mode поля есть в состоянии, но нет
  session-команды их изменения (#372 EXC-011).
- AEXC-005: A3955 write-settings — `immersiveExperience` acknowledgement-only,
  нет читаемого поля подтверждения (#372).
- OD-002 reference: https://github.com/SckraT/OpenSCL4/issues/372#issuecomment-7675564973
  (owner SckraT, 2026-12-13); первый комментарий с явными EXC-008/009 —
  https://github.com/SckraT/OpenSCL4/issues/372#issuecomment-7674234127.
  Desktop/CLI EXC-id не наследуются: строки и реестр используют только AEXC/OD,
  а `EXC-*` упоминаются лишь как provenance shared-ограничения.

## Что исправлено по второму раунду

### P1: capabilityGaps больше не закрываются фиктивным отказом

- Из `android/src/modular/parity_tests.rs` удалена generic-логика, которая
  принимала отсутствие capability, если она есть в `capabilityGaps`, и
  «подтверждала» это записью по несуществующему id с `Rejected(UnsupportedSetting)`.
  Boundary-тест теперь сравнивает каталог с независимым явным списком
  `expected_absent_capabilities`: серийные номера (privacy), 17 legacy
  `dualConnectionsDevices` (заменены на opaque `peers`) и конкретные
  owner-approved технические ограничения. Любое другое отсутствие — падение.
- `dualConnectionsDevices` у 17 моделей подтверждён реальным peer-тестом
  `all_dual_connections_models_expose_a_confirmed_opaque_peer_projection`:
  `ModularSnapshot.peers` содержит только opaque id + `connected`; тест включает
  multipoint для A3035/A3330/A3953 (Applied + fresh snapshot), проверяет
  peer-sync A3936/A3968 и непустой список с активным источником для каждой из 17.
  В virtual mock добавлена выдача peer-pages для A3936/A3968.
- 5 возможностей, которые уже были в shared-каталоге, подтверждены реальными
  тестами, а не отказом: A3116 `customEqualizerProfile`/`volumeAdjustments`,
  A3909 `presetEqualizerProfile`/`volumeAdjustments`, D1301 `noiseCanceling`.
- Восстановлены в shared-слое и Android-каталоге 4 отсутствовавшие возможности
  (плюс одна связанная информация):
    - A3954 `airplaneMode`: `A3954SoundModeControls.airplane_mode` теперь публикуется
      как Select ManualUpdate/AutomaticUpdate; добавлен `SessionCommand::SetAirplaneMode(bool)`
      и 4-байтовый `06 81` write, сохраняющий mode/position/wind; подтверждение —
      свежим состоянием. Тест `a3954_restored_airplane_and_wind_controls_are_confirmed_and_reversible`.
    - A3954 `windNoiseSuppression`: Toggle читается из controls и пишется через
      existing extended-submode путь, сохраняя airplane/mode/position.
    - A3954/D1202/D1202C `windNoiseDetected`: бит 1 wind-noise байта сохранён в
      `A3954SoundModeControls` и читается из D1202 controls; Information-строка
      публикуется и проверена boundary-тестом и A3954-тестом. CLI integration
      ожидания обновлены: D1202 catalog включает эту строку, а virtual A3936/A3968
      теперь отдают shared synthetic masked peer pages (`dualConnectionsPeers`
      `[true,true,false,false]` через добавленную поддержку в mock).
- Остальные 60 capabilityGaps — только настоящие owner decisions:
  serialNumber×40 + caseSerialNumber (OD-001); A3931/A3935 buttons×12,
  A3028/A3029 autoPowerOff×2, A3951 submodes×3, A3955 immersiveExperience×1,
  A3909 batteryLevelLeft×1 (OD-002). A3909 batteryLeft не придуман: captured
  состояние содержит левый уровень `0xFF` (absent).

### P1/P2: два слота и обновление уведомления

- `OpenSCQ30RootViewModel.modularFeaturedSettingSlots` и
  `modularQuickPresetSlots` всегда имеют два элемента (`List(2) { slots.getOrNull(it) }`),
  включая начальное значение `listOf(null, null)`, пустые Room-таблицы нового
  профиля и состояние после удаления последнего слота. Это поведение покрыто
  `modularSlotConfigurationReadsAndWritesTheLegacyModelKeyedRoomRows`.
- После любого изменения слота (upsert или delete) вызывается
  `modularPilotSurfacePresenter.refresh()`; подписка не дублируется. Тот же
  JVM-тест проверяет `refresh()` после каждой из четырёх записей и сохранение
  двух пустых слотов после очистки; существующий presenter-тест подтверждает,
  что `refresh()` повторно отдаёт текущую revision без новой подписки.
- Негативный/позитивный тест подтверждает сохранение и удаление Room-строк по
  legacy-ключу модели; Compose-тест `ModularDeviceSettingsScreenUiTest`
  проверяет достижимость настроек слотов из закрытого экрана. Ошибочная
  ссылка `featured-setting.slot-config` на preferences-тест заменена: evidence
  строки теперь указывает на slot-тест и существующие notification/surface
  тесты.

### P2: per-model notification/widget на всех 40 реальных снимках

- `all_forty_models_match_the_reference_snapshot_availability_and_publish_the_surface_fixture`
  одновременно генерирует/сверяет
  `android/app/src/test/resources/android-parity-snapshots.json`: 40 реальных
  подтверждённых каталогов (id, category, kind, Setting JSON, availability).
  Rust-тест падает, если fixture расходится с подтверждёнными снимками, поэтому
  JVM-тесты не могут незаметно откатиться к одному синтетическому каталогу.
- Новый `ModularParitySurfacesTest` (2 теста) читает все 40 разных модельных
  каталогов и для каждой модели прогоняет presenter-проекцию
  `modularNotificationContent` и `modularWidgetRows`: featured ids именно этой
  модели, быстрый пресет-слот, expected row ids по
  `clientSettingsPresentation`, классы `Information`/`Editable`/`ReadOnly`/`Blocked`
  и конкретные model-specific случаи (A3909 requires-both-earbuds, A3949
  read-only, A3876 `Lights`, A3954 новые строки, D1202/D1202C wind detection).
- В `ClosedModeSystemSurfacesRobolectricTest` добавлен
  `all_forty_confirmed_model_catalogs_build_their_own_device_notification`:
  для каждого из 40 каталогов реальный `ModularDeviceNotification.build` должен
  дать title с моделью и text с value/translated value выбранной Information-строки
  этой модели.
- Все 80 модельных строк `read-settings-notification`/`read-settings-widget`
  теперь имеют evidence на эти per-model тесты (а boundary snapshot — на
  сгенерированный fixture). A3876 `Lights` и UI слотов — найденные parity-дефекты
  в scope этого PR, не скрытый перенос: `Lights` восстановлена в shared-каталоге и
  проверена каталогом/widget-тестом; слоты исправлены как описано выше.

### P2: round-trip без молчаливых пропусков

- Тест `every_other_model_round_trips_its_declared_control_without_retrying`
  покрывает 39 моделей по явной карте `модель → control` (не перебирает
  кандидатов): запись → обязательно `Applied` со свежим снимком → отличимое
  значение → возврат исходного → обязательно `Applied` и равенство исходному.
  Любой не-`Applied` — падение. Более одного control на семью подтверждается
  семейными тестами, а не подменой одного теста.
- A3909 выведен в отдельный тест
  `a3909_connected_pair_confirms_a_factory_preset_and_acknowledges_the_custom_curve`:
  real factory preset `Applied`/fresh snapshot, ACK-only custom curve `Accepted`
  с реальным кадром `02 81`; fresh snapshot не выдаётся за подтверждение кривой.
  Существующий `a3909_acknowledges_a_custom_equalizer_curve_while_a_factory_preset_confirms_from_state`
  и connected-pair тест остаются. A3116 `customEqualizerProfile` — существующий
  локальный обратимый тест.

## Тесты второго раунда (основные)

| Что                                                           | Где                                                                                                                                                                                       |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 40 снимков, явные absence, availability/presentation, fixture | `android/src/modular/parity_tests.rs::all_forty_models_match_the_reference_snapshot_availability_and_publish_the_surface_fixture`                                                         |
| 17 peer-проекций и включение multipoint                       | `parity_tests.rs::all_dual_connections_models_expose_a_confirmed_opaque_peer_projection`                                                                                                  |
| 39 round-trip без retry                                       | `parity_tests.rs::every_other_model_round_trips_its_declared_control_without_retrying`                                                                                                    |
| A3909 factory preset + ACK curve                              | `parity_tests.rs::a3909_connected_pair_confirms_a_factory_preset_and_acknowledges_the_custom_curve`                                                                                       |
| A3954 airplane/wind/detection восстановлены                   | `parity_tests.rs::a3954_restored_airplane_and_wind_controls_are_confirmed_and_reversible`                                                                                                 |
| A3116 local profile gap                                       | `parity_tests.rs::a3116_local_profile_gap_row_is_writable_and_reversible`                                                                                                                 |
| 40 каталогов: presenter notification/widget                   | `android/app/src/test/java/com/oppzippy/openscq30/features/modular/ModularParitySurfacesTest.kt`                                                                                          |
| 40 каталогов: реальный notification builder                   | `ClosedModeSystemSurfacesRobolectricTest.kt::all_forty_confirmed_model_catalogs_build_their_own_device_notification`                                                                      |
| два слота, пустой Room, refresh после изменения               | `OpenSCQ30RootViewModelTest.kt::modularSlotConfigurationReadsAndWritesTheLegacyModelKeyedRoomRows`                                                                                        |
| A3876 Lights                                                  | `ModularParitySurfacesTest.kt::model_specific_notification_and_widget_cases_are_present`; snapshot `assert_reference_setting` + `lib/src/client/catalog.rs` ACTION_NAMES `(14, "Lights")` |

## Команды и результаты (после второго раунда)

Все команды — из корня worktree; Gradle — из `android/` с
`D:\Projects\OpenSCL4-toolchains\env.ps1` (JDK 21, Rust 1.99.1,
Android SDK 37, NDK 29.0.14206865).

| Команда                                                                                                     | Результат                                                                                                                             |
| ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `cargo fmt --all -- --check`                                                                                | PASS                                                                                                                                  |
| `cargo test --locked -p openscq30-android -p openscl4-profiles`                                             | PASS: **165 + 7**, 0 failed                                                                                                           |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                     | PASS: **1477**, 0 failed                                                                                                              |
| `cargo test --locked -p openscl4-diagnostics`                                                               | PASS: **57**, 0 failed                                                                                                                |
| `cargo test --locked -p openscl4-protocol --test conformance`                                               | PASS: **1/1** (503 кадра)                                                                                                             |
| `cargo test --locked -p openscq30-lib`                                                                      | PASS: **435**, 0 failed                                                                                                               |
| `cargo test --locked -p openscq30-cli` (lib + все integration-тесты, включая virtual pilot suite)           | PASS: **263** (79 lib + 63 device + 121 pilot), 0 failed; ожидания CLI обновлены под A3936/A3968 peer pages и D1202 windNoiseDetected |
| `cargo clippy --locked -p openscq30-android -p openscq30-lib -p openscq30-cli --all-targets -- -D warnings` | PASS                                                                                                                                  |
| `python -m unittest discover -s scripts/tests`                                                              | PASS: **223** теста                                                                                                                   |
| `python scripts/model_parity_android.py --check`                                                            | PASS (A0), `blockingA6=0`                                                                                                             |
| `python scripts/model_parity_android.py --check --strict`                                                   | PASS (A6 green): 68 verified, 126 exception, 87 capabilityGaps resolved, 0 gaps                                                       |
| `python scripts/model_parity_surfaces.py --check`                                                           | PASS (green, 3403/3403)                                                                                                               |
| `ktlint --editorconfig=.editorconfig -F` по изменённым Kotlin                                               | PASS (exit 0)                                                                                                                         |
| `:app:generate-uniffi-bindings-debug-x86_64`                                                                | PASS                                                                                                                                  |
| `:buildSrc:test`                                                                                            | PASS: **4**                                                                                                                           |
| `:app:testX86_64DebugUnitTest`                                                                              | PASS: **624**, 0 failed (включая 2 новых `ModularParitySurfacesTest`)                                                                 |
| Robolectric (`testX86_64DebugUnitTestRobolectric`)                                                          | PASS: **9**, 0 failed (новый 40-model notification тест)                                                                              |
| `:app:compileX86_64DebugAndroidTestKotlin`                                                                  | PASS                                                                                                                                  |
| `:app:assembleX86_64Debug :app:assembleX86_64DebugAndroidTest`                                              | PASS                                                                                                                                  |
| `:app:connectedX86_64DebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000`   | PASS: **67/67**, 0 failed, 0 skipped; Pixel_8_Pro x86_64 API 37                                                                       |

## Эмулятор A6

- AVD: `Pixel_8_Pro` (`emulator-5554`), ABI **x86_64**, Android 17 / **API 37**
  (`sdk_gphone16k_x86_64`), headless: `-no-window -no-audio -no-boot-anim
-gpu swiftshader_indirect -no-snapshot-load`.
- Полный `connectedX86_64DebugAndroidTest` с `uiTimeoutMillis=60000`: **67/67**,
  0 failures/errors/skipped; в том числе
  `ModularDeviceSettingsScreenUiTest.notificationSlotConfigurationIsReachableFromTheStandardClosedModeScreen`
  (закрытый экран → Settings → Notification controls → строки слотов),
  `ModularSystemSurfacesInstrumentedTest` (уведомление/виджет/плитка/read-only/
  handover), `ModularDeviceScreenLifecycleTest`, `ModularProfilesAndPresetsUiTest`.
- На JVM-хосте: 624 JUnit-теста (включая новые per-model surface-тесты и
  slot-тест) + 9 Robolectric; реальный UniFFI для D1301/D1202 — в существующих
  тестах; на эмуляторе реальный RFCOMM не поднимался (virtual A3954).
- После прогона эмулятор остановлен (`adb emu kill`), `adb devices` пуст,
  процессов `emulator.exe` нет.

## Ограничения после второго раунда

- **Телефон/#276:** аппаратная приёмка, реальный RFCOMM/ACL, 30-секундное
  восстановление с выключенным автозапуском, реальные системные нажатия в
  шторке/плитке, отзыв разрешений на лету, подписанное обновление 1.x — не
  проверялись в #431.
- **Виртуальность:** 40 кодов проверены на mock-транспортах с закоммиченными
  fixtures/state; это не независимое подтверждение физического устройства.
- **Per-model поверхности:** для всех 40 реальных подтверждённых каталогов
  выполнены presenter projection (`modularNotificationContent`/`modularWidgetRows`)
  и реальный Robolectric notification builder. Per-model Compose UI/реальный
  launcher widget на эмуляторе для каждой из 40 моделей отдельно не
  автоматизировались; UI-путь приложения и системные поверхности проверены на
  эмуляторе для репрезентативных моделей/A3954. Это ограничение метода, не
  заявка на 40 отдельных UI-прогонов.
- **Owner exceptions:** A3931/A3935 buttons, A3028/A3029 autoPowerOff, A3951
  submodes, A3955 immersiveExperience и A3909 batteryLevelLeft остаются
  owner-approved техническими/capture-ограничениями (OD-002). A3954 airplane/
  wind/detected восстановлены и подтверждены; A3909 equalizer подтверждается
  только factory preset из fresh state, custom curve — ACK-only по общему
  контракту #425.
- **Строки-исключения:** 126 exception-строк не значит, что все их возможности
  непроверены. Гейт row-scoped: 120 read-строк содержат serialNumber и потому
  помечены exception (AEXC-001), но остальные capabilities этих строк имеют
  per-model/boundary evidence. Шесть write-строк — AEXC-002…AEXC-005.
- **Нормализации общего каталога:** пресеты эквалайзера используют полную шкалу
  модели, кнопочные Select стали OptionalSelect, A3945 disabled-кнопки дают None;
  эти нормализации и восстановленный A3954 airplaneMode/wind не являются gaps.
  A3876 Lights восстановлена (wire id 14) и проверяется widget-проекцией.
- **Ревью:** независимое ревью не выполнялось; это самопроверка. CI-статус на
  итоговом SHA — см. Checks PR #464.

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
новый push (включая обновление этого отчёта) отменяет предыдущие запуски той же
ветки. Стабильные ссылки — Checks PR #464 и список запусков ветки; итоговый
статус на последнем SHA фиксируется в Checks/отчёте координатору.
