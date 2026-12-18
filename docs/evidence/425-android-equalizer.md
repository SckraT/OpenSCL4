# #425 — эквалайзер и заводские пресеты в штатном экране: отчёт самопроверки

Тикет: [#425](https://github.com/SckraT/OpenSCL4/issues/425), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261).

- Worktree: `D:\OpenSCL4-wt\android-425-eq`, ветка `codex/android-425-eq`.
- База: `44af175d5a7e949e0a25d591267428d82421f4b7` (`codex/android-424-screen`,
  проверенный #424); целевая ветка draft PR — `codex/android-424-screen`. `master` и
  релизный путь не менялись.
- Тикет #425 не добавляет новых Activity, destination или клиента: используется
  существующий маршрут `equalizer` экрана `ModularDeviceSettingsScreen`.

## Что подключено

- **UniFFI-мост.** `ModularSessionService.setEqualizerLive(sessionToken, revision,
valueJson)` принимает значение `volumeAdjustments` общего каталога (тот же
  `i16Vec` JSON, что опубликован в подтверждённом снимке) и привязывает его к
  показанным токену сессии и ревизии. Общий код каталога (`catalog::value_is_valid`,
  `catalog::command`) проверяет тип, число полос, пределы, дискретность, масштаб
  (целые децибелы A3116, десятые у остальных) и правило пользовательской кривой
  (запрет A3949, собственный маркер A3116, ack-only A3909) и строит измеряемую
  `EqualizerSetting`. Затем вызывается существующий
  `SessionHandle::set_eq_live_in_generation` с показанным поколением: сессия сама
  объединяет быстрые значения и упорядочивает их относительно принятых команд.
  `ModularLiveEqualizerOutcome::Queued` — только допуск, не подтверждение:
  подтверждённый результат приходит следующим подтверждённым снимком.
  Отказ до кадра — типизированный `Rejected { reason }` (`StaleSession`,
  `StaleRevision`, `NotReady`, `ReadOnly`, `Closed`, `UnsupportedSetting`,
  `UnavailableSetting`, `InvalidValue`).
- **Kotlin.** `ModularSessionBridge`/`UniFfiModularSessionBridge` и
  `ModularDeviceService.setEqualizerLive` передают значение через сгенерированные
  привязки; `ModularPilotModel` добавляет `ModularPilotLiveEqualizerOutcome`.
  `ModularSettingsWriter.submitLiveEqualizer` публикует значение с токеном и
  ревизией показанного снимка, не ставит pending-маркер каталога и не меняет
  подтверждённый снимок; отказ показывается существующей обратной связью записи.
  Публикации и типизированные записи сериализуются одним `Mutex` в порядке
  отправки: live-значение, отправленное до записи, не может прийти после неё.
  Таймера debounce в Kotlin нет — только интервал самой сессии.
- **Экран.** `ModularEqualizerPage` (маршрут `equalizer` существующего
  `ModularDeviceSettingsScreen`) берёт всё из строк `presetEqualizerProfile` и
  `volumeAdjustments` подтверждённого каталога: чипы заводских пресетов из
  `select.options/localizedOptions`, число полос, частоты, диапазон, точность,
  read-only и причину недоступности из `Setting.Equalizer`/availability. Плитка
  пресета — одна типизированная запись каталога. Полоса при движении публикуется
  live-каналом сессии, отпускание коммитит ту же кривую одной типизированной
  записью; подтверждённая кривая — только подтверждённый снимок, локальный драг и
  pending-значение — наложенные маркеры ожидания. Числовой ввод и сброс кривой
  используют существующие общие компоненты эквалайзера. Локальные профили и
  импорт/экспорт (#426) не предлагаются.
- **Модели.** A3949: 22 заводских пресета, read-only кривая, отказ произвольной
  кривой и разъединённой пары до кадра. A3909: ACK пользовательской кривой
  (`Accepted`) против подтверждения заводского пресета свежим состоянием
  (`Applied`). A3116: девять полос в целых децибелах. A3954/A3062: сохранение
  кривой после смены режима, отказ, потеря ответа, повторное открытие без
  автоматического повтора записи.

## Доказательства по критериям

### Эталон исходящей команды

`catalog_tests::a3062_custom_equalizer_body_is_the_captured_frame_and_a_fresh_state_confirms_it`
открывает виртуальный A3062 через `ModularSessionService::open_with` с
записывающим провайдером и пишет видимую кривую `[30, -30, 60, 0, -60, 20, 0, -20]`
через `writeSetting("volumeAdjustments")`. Тело исходящего кадра `03 87` сверяется с
независимым захватом `core/data/a3062-eq-write.bin`: заголовок, команда, длина и
тело совпадают побайтно; общие правила каталога выставляют два скрытых десятого и
девятого диапазонов в нулевой байт усиления (`0x78`), поэтому ожидаемое тело —
захваченное тело с двумя скрытыми полосами `0x78` (захват писал скрытую полосу
`-120`). Свежий ответ устройства подтверждает запрошенную кривую (`Applied`).
Тот же проход сверяет A3949/`02 81` (заводской пресет `00 00`, пользовательская
кривая `fe fe`) и `Applied`/`Accepted` A3909.

### Live EQ, порядок с пресетом, подтверждение

- `catalog_tests::a3062_live_equalizer_positions_coalesce_into_one_confirmed_curve`:
  три быстрых `setEqualizerLive` с одной ревизией дают один кадр `03 87`;
  подтверждённый снимок содержит последнюю кривую.
- `catalog_tests::a_live_equalizer_value_submitted_after_a_preset_applies_last`:
  заводской пресет `presetEqualizerProfile` подтверждён свежим состоянием, затем
  live-значение пишется после него и подтверждается последним.
- `catalog_tests::a_factory_preset_submitted_after_a_pending_live_value_supersedes_it`:
  живое значение, ещё не записанное, вытесняется пресетом; после 300 мс лишнего
  кадра `03 87` нет, в состоянии пресет.
- `catalog_tests::a_live_equalizer_requires_the_displayed_token_revision_and_a_well_formed_curve`
  и `a_live_equalizer_before_the_first_confirmed_state_is_not_ready`: устаревший
  токен/ревизия, битый JSON, неверный тип, 7 полос, выход за предел — типизированный
  отказ до кадра; до первого снимка `NotReady`, после явного закрытия `NotOpen`.
- `ModularSettingsWriterTest.aLiveEqualizerPublicationUsesTheDisplayedTokenAndRevisionAndQueuesWithoutConfirming`
  и `aRefusedLiveEqualizerShowsItsTypedReasonAndKeepsTheConfirmedCurve` (JVM):
  показанные токен/ревизия/JSON, `Queued` ничего не подтверждает и не ставит
  pending, отказ показывает типизированную причину и сохраняет подтверждённую
  кривую.
- `ModularCatalogTest.aLiveEqualizerValueOverTheGeneratedBridgeIsConfirmedByAFreshSnapshot`
  (JVM, настоящие сгенерированные привязки): живое значение A3954 проходит мост и
  подтверждается свежим снимком; исходная кривая возвращается типизированной
  записью. `aLiveEqualizerPublicationUsesTheShownTokenRevisionAndJsonAndRefusesAReplacedSession`
  проверяет передачу токена/ревизии/JSON и отказ заменённой сессии до моста;
  `ModularCatalogTest.theLiveEqualizerOutcomeMapsQueuedAndRejected` — маппинг
  результата.

### A3949 — 22 пресета, отказ произвольной кривой и разъединённой пары

`catalog_tests::a3949_offers_22_factory_presets_and_refuses_a_custom_or_split_pair_curve_before_a_frame`:
каталог публикует 22 опции и 22 кривые; произвольная live-кривая отклоняется
`UnavailableSetting` без кадра. Для разъединённой пары TWS-байт состояния
переписан в 0: строка `volumeAdjustments` отсутствует, preset-строка —
`Unavailable(RequiresBothEarbuds)`, live-кривая — `UnsupportedSetting`, запись
пресета — `UnavailableSetting`; оба пути не отправляют ни одного кадра.
`catalog_tests.a3949_catalog_contains_only_its_own_rows_and_keeps_the_read_only_curve`,
`a_read_only_a3949_equalizer_is_read_only_with_the_shared_reason_and_sends_no_frame`
и Compose-тест `ModularDeviceSettingsScreenUiTest.a3949ShowsNoForeignModeOrLdacAndKeepsItsCurveReadOnly`
остаются зелёными: 22 пресета/read-only кривая/отсутствие чужих строк и импорта. На
эмуляторе также прошёл `unavailableEqualizerShowsTheSharedReasonAndDisablesItsFactoryPresets`
(фикстура разъединённой пары: preset-строка `Unavailable(RequiresBothEarbuds)`
показывает общую причину, чипы отключены, карточки кривой нет).

### A3909 — ACK пользовательской кривой против подтверждения пресета

`catalog_tests::a3909_acknowledges_a_custom_equalizer_curve_while_a_factory_preset_confirms_from_state`
открывает виртуальный A3909 с TWS-байтом «пара соединена» (иначе общее правило
одного наушника помечает обе строки эквалайзера `Unavailable(RequiresBothEarbuds)`
— это зафиксировано отдельным тестом #423 на захваченной фикстуре). Заводской
пресет `SoundcoreSignature` (id 0, плоская кривая состояния) даёт `Applied` по
свежему чтению; пользовательская восьмиполосная кривая — `Accepted` (ack-only,
усиление из состояния не читается) и кадры `02 81`: сначала `00 00`, затем
`fe fe`. Захваченная фикстура A3909 сообщает разъединённую пару, поэтому на ней
срабатывает общее правило доступности; ACK-путь использует то же виртуальное
устройство с переписанным TWS-флагом. Это ограничение общей availability-rule, а
не отдельная ветка записи в Android.

Шкала A3909 исправлена в общем источнике (`lib/src/client/catalog/equalizer.rs`):
`equalizer_scale` публикует целые децибелы `-12..12` (`fractionDigits=0`), а
`user_curve`/`state_curve` переводят десятые доли ядра ↔ целые дБ. Поэтому
`Setting::Equalizer`, `PresetEqualizerProfileSelect`, `value_is_valid` и
`catalog::command` согласованы: значения 3.1 и 13.4 дБ в бывшей шкале десятых
(31 и 134) теперь дают `InvalidValue` до кадра и для live, и для `writeSetting`.
Отдельный `lib/tests/preset_labels.rs::a3909_publishes_whole_decibel_scale_values_and_localized_factory_preset_names`
фиксирует шкалу, целые пресеты (`Acoustic = [4,1,2,2,4,4,4,2]`) и локализацию
имён. Основной путь на захваченной разъединённой паре —
`catalog_tests::a3909_captured_disconnected_pair_refuses_both_equalizer_rows_before_a_frame`:
оба ряда `Unavailable(RequiresBothEarbuds)`, live и preset отклоняются
`UnavailableSetting` без кадров.

### A3116 — девять полос

`catalog_tests::a3116_offers_nine_whole_decibel_bands_and_refuses_other_shapes_before_a_frame`:
`volumeAdjustments` даёт 9 полос, `fractionDigits=0`, диапазон `-6..6`; 8-полосный
вектор и значение 7 отклоняются `InvalidValue` без кадров; живая кривая
`[1,0,0,0,0,0,0,0,0]` подтверждается снимком, а `ModularSnapshot.equalizer`
сообщает десятые доли (`gains_tenths=[10,0,...]`), тогда как каталог остаётся в
целых децибелах.

### A3954/A3062 — сохранение кривой, отказ, потеря ответа, переподключение

- `catalog_tests::a_custom_curve_survives_a_mode_change_on_a3954_and_a3062`:
  пользовательская кривая подтверждена, затем `ambientSoundMode` (Normal для
  A3954, Transparency для A3062) подтверждён свежим состоянием; кривая в
  подтверждённом каталоге сохраняется.
- `catalog_tests::a_lost_equalizer_confirmation_is_typed_and_a_reconnect_does_not_repeat_the_write`:
  после кадра `03 87` связь рвётся (`TransportError::Disconnected`) — результат
  `Failed`, последний подтверждённый снимок сохраняет прежнюю кривую; после
  явного закрытия и повторного `open_with` новый сеанс не отправляет ни одного
  кадра `03 87` и публикует только свежепрочитанную кривую.
- `catalog_tests::a3954_live_equalizer_and_equalizer_write_loss_do_not_replay_after_reconnect`:
  A3954 — живое значение уходит в кадр и теряется вместе с обрывом (`Failed`,
  `last_confirmed` хранит прежнюю кривую), новое явное открытие не шлёт `03 87`;
  затем типизированная запись `volumeAdjustments` теряет подтверждение
  (`Failed`), её `last_confirmed` тоже прежний, повторное открытие также без кадра
  и с исходной считанной кривой.
- A3062 `a3062_side_tone_is_a_different_catalog_setting_confirmed_by_fresh_state`,
  существующие #424-тесты отказов до кадра и `ModularSettingsWriterTest` (ошибки
  `Unconfirmed`, `Disconnected`, `ConfirmationInterrupted`) остаются зелёными.

### Эмулятор: экран EQ, ползунки, числовой ввод, pending/подтверждение

AVD `Pixel_8_Pro` (x86_64, API 37, Android 17), headless; на SHA
`684b510d37deef10ee8daa5efce64724c46acfd6` полный
`:app:connectedX86_64DebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000`
прошёл 47/47 тестов (0 failures, 0 errors, 0 skipped), включая:

- `ModularDeviceSettingsScreenUiTest.equalizerPageShowsItsFactoryProfilesAndBandsFromTheCatalogAndPublishesALiveBandChange`
  (эмулятор): чипы/полосы из каталога, клик пресета — типизированная запись
  `presetEqualizerProfile`, `SemanticsActions.SetProgress` на ползунке — live-вызов
  `setLiveEqualizer` и коммит `volumeAdjustments` с ожидаемым вектором.
- `equalizerNumericEntryAndResetPublishTypedCurveWrites`: числовой ввод в bottom
  sheet (`3.0` → 30 десятых) и сброс публикуют `Value.I16VecValue` кривой.
- `equalizerPendingAndAcceptedValuesNeverReplaceTheConfirmedCurve`: pending
  показывает запрошенную кривую только как маркер (контролы и кнопки disabled,
  reconnect-текста нет), `Accepted` не меняет подтверждённую кривую, `Applied`
  вместе со свежим снимком показывает новую; `sound_profile_connection_read_only`
  и скрытие кнопок появляются только в состоянии Reconnecting.
- `unavailableEqualizerShowsTheSharedReasonAndDisablesItsFactoryPresets`:
  недоступность из общего правила показывает причину и отключает пресеты.
- `equalizerChipsUseLocalizedRussianPresetNamesAndKeepLargeFontSemantics`:
  RU-названия пресетов («Фирменное звучание Soundcore», «Акустика») при
  стабильных кодах записи, 2x шрифт, content descriptions полос и графика,
  клик по русскому чипу шлёт `presetEqualizerProfile=Acoustic`.
- `ModularDeviceScreenLifecycleTest.a3954EqualizerPresetLiveBandAndModeChangeStayConfirmedOnOneSession`
  (реальный `DeviceService`/`ModularDeviceService` + виртуальный A3954 на
  эмуляторе, один токен сессии и одна подписка): заводской пресет → подтверждён
  свежим состоянием и текстом `Applied`; ползунок → live EQ + типизированный
  коммит → подтверждённая кривая; следующий заводской пресет после live-кривой
  применяется последним; смена режима `Normal` сохраняет подтверждённую кривую.

Первый прогон на `9210e861d` выявил, что новый RU-тест ждал несуществующую на
этой фикстуре кнопку `sound_overview_customize` (таймаут 60 с); ожидание заменено
на ссылку `equalizer` в `684b510d3`, после чего полный набор прошёл 47/47.

Это UI/сервисные проверки на эмуляторе; они не подменяют Rust-эталон тела кадра и
не доказывают физический RFCOMM/прошивку (см. #276).

## Команды и результаты

| Проверка                                                                                            | Результат                                                                                           |
| --------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                           | PASS                                                                                                |
| `cargo test --locked -p openscq30-lib`                                                              | PASS: 396 unit + интеграционные, включая новый `preset_labels` (1 тест)                             |
| `cargo test --locked -p openscq30-android -p openscl4-profiles`                                     | PASS: 110 + 4 тестов (34 в `catalog_tests`, из них 13 новых)                                        |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`             | PASS                                                                                                |
| `cargo test --locked -p openscl4-diagnostics`                                                       | PASS: 19 тестов                                                                                     |
| `cargo test --locked -p openscl4-protocol --test conformance`                                       | PASS: 1 тест                                                                                        |
| `cargo clippy --locked -p openscq30-android --all-targets -- -D warnings`                           | PASS                                                                                                |
| `cargo clippy --locked -p openscq30-lib --all-targets -- -D warnings`                               | PASS                                                                                                |
| `cargo clippy --locked -p openscq30-cli --all-targets -- -D warnings`                               | PASS                                                                                                |
| `cargo test --locked -p openscq30-cli --lib`                                                        | PASS: 78 тестов                                                                                     |
| `cargo test --locked -p openscq30-cli --test device`                                                | PASS: 63 теста (обновлены ожидания локализованных имён и шкалы A3909)                               |
| `python -m unittest discover -s scripts/tests`                                                      | PASS: 219 тестов                                                                                    |
| `python scripts/model_parity_surfaces.py --check`                                                   | PASS (green)                                                                                        |
| `python scripts/model_parity_android.py --check`                                                    | PASS (A0 green; 281 блокирующий элемент для A6)                                                     |
| `python scripts/model_parity_android.py --check --strict`                                           | ожидаемо FAIL: 194 row gap + 87 capabilityGap, как до #425                                          |
| ktlint 1.8.0 по изменённым Kotlin-файлам                                                            | PASS                                                                                                |
| Prettier по изменённым Markdown                                                                     | PASS (JSON в lint-набор Prettier не входит; базовая разметка JSON не Prettier-совместима и на base) |
| `:app:generate-uniffi-bindings-debug-x86_64`                                                        | PASS (новая поверхность `ModularLiveEqualizerOutcome`/`setEqualizerLive`)                           |
| `:buildSrc:test :app:testX86_64DebugUnitTest`                                                       | PASS: 570 JVM-тестов (было 565)                                                                     |
| `:app:compileX86_64DebugAndroidTestKotlin`                                                          | PASS                                                                                                |
| `:app:compileX86_64DebugKotlin`                                                                     | PASS                                                                                                |
| `:app:assembleX86_64Debug`                                                                          | PASS (APK собран, артефакт не коммитится)                                                           |
| `:app:connectedX86_64DebugAndroidTest` (AVD `Pixel_8_Pro`, x86_64, API 37, `uiTimeoutMillis=60000`) | PASS: 47/47 на `684b510d3` (including 13 UI + 3 lifecycle modular tests)                            |

Логи запуска хранятся вне репозитория в `D:\OpenSCL4-target\android-425-eq`; в отчёт
и PR попали только команды, результаты и обезличенные имена тестов. MAC, серийники и
имена источников не публикуются. Сгенерированные привязки не коммитятся: их
собирает штатная задача Gradle из изменённого Rust-кода.

## Матрица

Изменены только десять пояснений `gap` у строк `read-settings`/`write-settings`
(A3954, A3062, A3949, A3909, A3116) в `docs/model-parity-android.json`; статусы
остаются `gap`, `ticket` — `#431`, `capabilityGaps`, исключения, Desktop/CLI-матрица
и `model-parity-surfaces.json` не менялись. `verified` не добавлялись, A6 strict
остаётся красным (281 элемент), как и требует #431.

По итогам ревью P3 также исправлены строки `local-profile.import`/`local-profile.export`
(call site `equalizer-page`): их тикет и причина переведены с `#425` на `#426`;
это локальные профили, не входящие в объём #425.

## Ограничения

- Эмулятор `Pixel_8_Pro` (x86_64, API 37) запускался только для instrumentation
  прогонов; после прогона остановлен. Телефон и наушники не использовались.
  Аппаратная приёмка (реальный RFCOMM, прошивка, восстановление при выключенном
  экране) остаётся в #276.
- На эмуляторе реальный сервис открывает только виртуальный demo A3954: реальные
  сценарии A3949/A3909/A3116 (и отказ/потеря ответа/переподключение с реальным
  координатором) на AVD не исполняются и подтверждены Rust-мостом,
  JVM-тестами и Compose-фикстурами. Для A3949/A3909/A3116 нужен телефонный
  прогон #276 или отдельный виртуальный demo-режим соответствующей модели —
  второй demo-режим в этом PR не добавлялся.
- `TalkBack`-сервис на эмуляторе не запускался; проверены семантические свойства
  Compose-узлов (теги, content descriptions, disabled/selected), как в #424.
- A3909: на захваченной фикстуре с разъединённой TWS-парой общее правило
  доступности #423 помечает equalizer-строки `Unavailable(RequiresBothEarbuds)` до
  кадра; ACK против пресета проверены на том же виртуальном устройстве с TWS-флагом
  «соединена». Если #431 решит, что A3909 должен быть доступен и при разъединённой
  паре (легаси-регистрация не выставляет `twsStatus`), это отдельное изменение
  общей availability-rule и его тестов.
- Шкалы A3116 и A3909 — целые децибелы из общего `catalog::equalizer_scale`
  (`-6..6` и `-12..12`), UI/валидатор/команда согласованы; прежнее расхождение
  A3909 (`fractionDigits=1`, `-120..134` при модельном шаге 10 десятых) устранено
  тестами на 31/134 → `InvalidValue` до кадра.
- Независимое ревью и приёмка организуются координатором отдельно; эта
  самопроверка не является независимым ревью.
