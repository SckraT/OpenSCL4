# Android: инвентаризация возможностей и матрица паритета

> [Итоговая виртуальная приёмка #431](evidence/431-android-a6-acceptance.md) — 40 кодов, 194/194 строк подтверждены. Числа предыдущих раундов ниже сохранены для истории.

После [#528](https://github.com/SckraT/OpenSCL4/issues/528) Android использует только модульную сессию.
Для сравнения с прежним клиентом в [реестре источников](model-parity-provenance.json) сохранены
точные фрагменты Kotlin из `sourceRevision`. Проверка сверяет хеш каждого фрагмента с учётом пути,
ревизии и символа. Когда исходный коммит доступен, она также сверяет строки с Git.
Архив применим только к исходному поведению (`callSites` и `legacy`).
Для подтверждения текущей реализации нужны действующие ссылки из `evidence`.

[#421](https://github.com/SckraT/OpenSCL4/issues/421) · [#420](https://github.com/SckraT/OpenSCL4/issues/420) ·
[волна #261](https://github.com/SckraT/OpenSCL4/issues/261) ·
[решение #143](https://github.com/SckraT/OpenSCL4/issues/143#issuecomment-7135073153)

Это отдельная машиночитаемая инвентаризация штатного Android на `ROOT_SHA`
`6ffbed9c3f25a13d8ee49e5377dcf43092dd2192`. Она фиксирует, что пользователь
читает, меняет и запускает в Android до переключения пути (`OpenScq30Session`),
и какой результат должен дать модульный путь. Матрица Desktop/CLI
([`model-parity-surfaces.json`](model-parity-surfaces.json), 3403 строки,
`scripts/model_parity_surfaces.py`) остаётся самостоятельной и не менялась.

## Файлы

| Файл                                                                                                          | Роль                                                                                                                             |
| ------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| [`model-parity-android.json`](model-parity-android.json)                                                      | Матрица Android: 40 моделей × операции × места вызова, 1131 возможность, 194 строки.                                             |
| [`model-parity-android-exceptions.md`](model-parity-android-exceptions.md)                                    | Единственный реестр принятых Android-исключений: capability-scoped AEXC-001 для serialNumber/caseSerialNumber (OD-001, #138).    |
| [`scripts/model_parity_android.py`](../scripts/model_parity_android.py)                                       | `--report`, `--check` (A0) и `--check --strict` (A6).                                                                            |
| [`scripts/model_parity_android_facts.py`](../scripts/model_parity_android_facts.py)                           | Сборка модельных `values`/`availability` из закоммиченной фикстуры.                                                              |
| [`scripts/tests/test_model_parity_android.py`](../scripts/tests/test_model_parity_android.py)                 | Положительные и отрицательные тесты схемы, полноты, доказательств и исключений.                                                  |
| [`scripts/tests/test_model_parity_android_fixture.py`](../scripts/tests/test_model_parity_android_fixture.py) | Пересчёт всех 160 модельных строк из фикстуры, Hidden/Disabled и MAC-проверка.                                                   |
| [`model-parity-android-baseline.json`](model-parity-android-baseline.json)                                    | Неизменяемая базовая карта #465: 40 моделей → capability → строки → доказательства; 167 verified, 27 gap, 46 блокеров A6 strict. |
| [`model-parity-android-fixtures.json`](model-parity-android-fixtures.json)                                    | Реестр фикстур виртуальной приёмки A6.1 (#465): формат и записи, которые добавляют #466–#470 вместе со своими тестами.           |
| [`scripts/model_parity_android_contract.py`](../scripts/model_parity_android_contract.py)                     | Валидатор формата фикстур/доказательств и структурированной передачи строк матрицы интегратору #471.                             |
| [`android/src/modular/parity_contract.rs`](../android/src/modular/parity_contract.rs)                         | Общий harness виртуального транспорта/моста и явный контракт отсутствующих capability по варианту состояния (#465).              |
| [`model-parity-android-legacy-demo.json`](model-parity-android-legacy-demo.json)                              | Санитизированная фикстура legacy-демо на ROOT_SHA: 40 кодов, 1131 тип/диапазон/опция.                                            |
| [Архивный тест каталога][demo-check]                                                                          | Последняя сверка фикстуры с прежними драйверами перед их удалением в #529.                                                       |
| [`model-parity-1.2.json`](model-parity-1.2.json)                                                              | Независимый источник перечня возможностей (`demoSettings`) и операций ядра.                                                      |

## Что зафиксировано на ROOT_SHA

- **40 кодов** реестра: от A3004 до D1301, включая отдельные строки D1202 и
  D1202C. Коды и порядок совпадают с `model-parity-1.2.json`.
- **1131 возможность устройства**: 367 `information`, 738 `controls`,
  26 `actions`. Каждая возможность покрыта строками своей модели.
- **160 строк моделей**: по четыре строки на модель — `read-settings` в
  `DeviceSettingsManager.settingsByCategoryFlow`, `write-settings` в
  `DeviceSettingsManager.writeSettings`, `read-settings-notification` в
  `NotificationBuilder` и `read-settings-widget` в `SettingWidget`.
  `write-settings` покрывает ровно `controls` и `actions` модели.
- **34 прикладные строки** (системные действия и хранилища), не привязанные к
  коду модели: быстрые пресеты, слоты уведомления, уведомление, виджет,
  плитка LDAC, локальные профили, миграция 1.x, выбор/связывание/подключение/
  отключение/восстановление, автоподключение и присутствие, sqlite, Room,
  SharedPreferences, Glance DataStore.
- **37 операций** (4 операции моделей и 33 прикладные), **22 места вызова**,
  **15 тикетов** (#297, #421–#431, #276, #278, #279).

Итог по статусам матрицы после третьего раунда ревью #431: `verified` 167 (99
read-строк, 34 write-строки и 34 прикладные), `gap` 27, `exception` 0 (row-level),
`unknown` 0. Единственное Android-исключение — capability-level `AEXC-001` по
OD-001 (#138): только `serialNumber` (все 40 моделей) и `caseSerialNumber`
(A3954) на read-строках, всего 123 capability-записи; остальные возможности этих
строк остаются `verified` или `gap` по собственным доказательствам. Владелец
2026-12-16 отклонил Android-исключения для пяти технических групп, поэтому 19
`capabilityGaps` и 6 write-строк — `gap` с тикетом #431; еще 21 read-строка этих
семи моделей — `gap` из-за того же неподтверждённого capability. Итого 27 gap-строк,
82 `capabilityGaps`: **63 resolved** (41 serial/case, 17 peer, 5 present),
**19 gap**. `--check` (A0) зелёный; `--check --strict` **ожидаемо красный**:
46 blocking = 27 row gap + 19 open capabilityGap. `blockingA6` не 0; PR #464
остаётся draft и не готов к merge до отдельного решения владельца.
OD-002 (#372) удалён и не используется. Desktop/CLI-исключения не наследуются.
На ROOT_SHA штатный Android ещё работал через legacy `OpenScq30Session`; на этой
интеграционной базе закрытый режим читает общий каталог #423/#424 и общие
поверхности #425–#430. Строка с не-gap возможностями становится `verified` только
с `test:`/`run:` доказательством на границе Android. Отчёт #431 —
[`docs/evidence/431-android-parity.md`](evidence/431-android-parity.md).

Типы `Setting`, диапазоны, варианты и зависимые `Hidden`/`Disabled` в полях
`values`/`availability` получены из фактического legacy-каталога Android на
ROOT_SHA и закоммичены в [`model-parity-android-legacy-demo.json`](model-parity-android-legacy-demo.json):
это санитизированная выгрузка 40 демо-устройств `demo_device_registry`
(`settingsByCategory()` — те же 1131 id, что и `demoSettings` реестра; типы,
диапазоны, варианты, `optionCount`, demo-значения Toggle/Select для контроля
зависимостей, списки `hidden`/`disabled` по общему правилу `setting_control`).
Перед удалением прежних драйверов [архивный Rust-тест](https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/tests/android_parity_demo_catalog.rs)
сверил фикстуру со всеми 40 демо-устройствами на [принятой ревизии](https://github.com/SckraT/OpenSCL4/issues/278#issuecomment-8169048203).
Чтобы воспроизвести сверку, в отдельной копии `ce7b9725052a5eb54859ada28749911bbc4c8944`
выполните `cargo test --locked -p openscq30-lib --features legacy-protocol --test android_parity_demo_catalog`
без переменной `ANDROID_PARITY_WRITE_FIXTURE`. Исходная ревизия данных ROOT_SHA остаётся прежней.
В текущем дереве [тест происхождения данных](../scripts/tests/test_model_parity_provenance.py)
проверяет SHA-256 исторической фикстуры с окончаниями строк LF и отпечаток девяти объявлений Rust.
[Проверка каталога](../scripts/tests/test_model_parity_android_fixture.py) пересчитывает
`values`/`availability` всех 160 модельных строк, `Hidden`/`Disabled` и проверяет отсутствие MAC-литералов.

Например, A3954 не содержит `HueColorPicker`/`TimeOfDay` (их нет в его
`demoSettings`), `lightsColor` с `HueColorPicker` есть только у A3876, а у
D1301 нет эквалайзера и `PresetEqualizerProfileSelect`, зато есть
`autoStopTimerDuration [1..240, шаг 1]` и два `Action` (`createAlarm`,
`resetButtonsToDefault`). Модели с одинаковым набором возможностей (например,
D1202 и D1202C) закономерно имеют одинаковые типы, но не общий шаблон.
MAC-литералы списка peer-записей A3936 заменены количеством (`3 peer-записей
(значения скрыты)`); значения в матрице не публикуются. Доступность в
`write-settings` считается только по `controls`+`actions` (например, A3954:
44 возможности записи, из них 40 `Available` после `TwsStatus=Disconnected`),
`information` в знаменатель не входит.

## Ключ, строка и статусы

Ключ строки модели — **модель + операция + место вызова**
(`code`, `operation`, `callSite`); повтор ключа внутри модели — ошибка. Ключ
прикладной строки — `operation + callSite`; прикладных строк ровно столько,
сколько перечислено в `APPLICATION_ROWS` скрипта, лишняя или удалённая строка —
ошибка.

Строка содержит:

- `operation`, `callSite`, `capabilities` (у модели — id из `demoSettings`);
- `legacy` — ссылки на источник исходного поведения (legacy-драйвер модели,
  `lib/src`, место вызова Android, `matrix:docs/model-parity-1.2.json#<code>/demoSettings/<group>`);
- `legacySha` — SHA исходного поведения, равен `sourceRevision`;
- `availability` — условия доступности настройки этой модели: конкретные id
  под `TwsStatus=Disconnected` (`controls` и `ldac` из
  `clientSettingAvailability`), `Hidden`/`Disabled` из
  `clientSettingsPresentation` для demo-снимка, `LocalSettingsReadOnly` при
  Recovering/Lost;
- `values` — фактические типы `Setting` этой модели с диапазонами и вариантами
  (для `write-settings` — только `controls` и `actions`, для
  `read-settings-widget` — отдельно редактируемые и читаемые типы) и
  результат записи (`WriteOutcome`);
- `newPath` — целевой результат модульного пути для этой модели: число
  возможностей, подтверждение shared-поверхностей, список неподтверждённых
  `capabilityGaps`, операции `coreCoverage`;
- `status` — `verified`, `gap`, `exception` или `unknown`;
- `evidence` — ссылки доказательства для `verified`/`exception`; для
  `verified` обязательны `test:` или `run:`;
- `gap` — `{ticket, reason}` для `gap`; тикет обязан быть в `tickets`, причина
  непустая;
- `exception` — id `AEXC-NNN` только для row-level `exception` (сейчас таких строк
  нет; схема сохранена для будущего решения владельца);
- `capabilityExceptions` — необязательная карта `capability -> AEXC-NNN` на
  `verified` или `gap` строке. Она сужает исключение только до названной
  возможности; все остальные возможности строки остаются под обычным контрактом
  `verified` (с обязательным `test:`/`run:` evidence) или `gap`. Гейт проверяет,
  что ключ есть в `capabilities` строки, строка не `exception`/`unknown`,
  `capabilityExceptions` не сочетается с row-level `exception`, а область
  исключения покрывает модель, эту возможность, операцию и место вызова. При
  `verified` строка всё равно обязана иметь разрешающее `test:`/`run:` evidence.

`capabilityGaps[]` содержит `capability`, `status` (`gap` или `resolved`),
`ticket`, `reason`, `sharedExceptions`; для `resolved` обязательны `evidence` с
`test:`/`run:`, для открытого `gap` доказательства не принимаются.

`unknown` не может нести доказательства. Ошибка в строке, неразрешимая ссылка
или нарушение области исключения дают exit 2 в любом режиме.

### Независимая полнота

Гейт сверяет манифест с `docs/model-parity-1.2.json`:

- набор кодов моделей равен 40 кодам реестра;
- на каждую модель обязательны ровно четыре операции со своими местами
  вызова: `read-settings` (`device-settings-read`), `write-settings`
  (`device-settings-write`), `read-settings-notification` (`notification`),
  `read-settings-widget` (`widget`);
- `capabilities` каждой строки **точно** равны членству её операции:
  `read-settings`, `read-settings-notification` и `read-settings-widget` — все
  `demoSettings` модели, `write-settings` — только `controls` и `actions`
  (добавление `information` в запись — ошибка);
- `capabilityGaps` модели **точно** совпадает с возможностями, которые не
  подтверждены на обеих shared-поверхностях `desktop-pilot` и `cli` в
  `docs/model-parity-surfaces.json` (82 возможности у 40 моделей), вместе с
  их `sharedExceptions`.

Поэтому удаление модели, строки, одного id возможности из строки или из
`capabilityGaps`, дубликат ключа, пропавшее доказательство, неверная ссылка
или несогласованное исключение ловятся тестами. Отдельный тест проверяет,
что id Desktop-исключения (`EXC-001`) не принимается в Android-строке.

### Ссылки доказательств

Грамматика та же, что у Desktop-гейта: `source:path::symbol`,
`test:path::symbol`, `doc:path::phrase`, `fixture:path`,
`matrix:docs/model-parity-1.2.json#<code>/demoSettings/<group>` и
`run:docs/evidence/<log>::PASS ...`. Файл, символ или строка проверяются
гейтом; `run:` принимает только закоммиченный лог прогона, а не обзорный
документ.

`test:` — отдельное правило, а не поиск подстроки. Файл обязан быть исходником
теста подходящего языка и тестовой зоны (`.rs` в `tests/`, `*_tests.rs` /
`*_test.rs` или с `#[cfg(test)]`; `.kt` в `src/test`, `src/androidTest` или
`src/testFixtures`; `.py` в `tests/` или `test_*.py`), а якорь — точное имя
реально определённого исполняемого теста: Rust `fn` с `#[test]`,
`#[tokio::test]` или `#[rstest]`, Kotlin `fun` с `@Test` (включая backtick-имя),
Python `def test_*` или `Class.test_*`. Понятия «комментарий», «строка»,
«обычная функция», «часть имени», «переименованный тест», «пустое имя» и
«документ» отклоняются. `source:`, `doc:` и `fixture:` сохраняют прежнее
правило anchor-подстроки, `run:` — своё правило PASS/FAIL-строки
закоммиченного лога. Ошибка `test:`-ссылки — структурная (`validate()`
непуст, exit 2), она не прикрывается `gap`-статусом,
`capabilityExceptions` или записью исключения и диагностируется отдельно
даже при текущих 46 gap-блокерах строгого режима.

### Исключения

Единственное Android-исключение — **capability-level** `AEXC-001` по owner decision
`OD-001` (#138): оно покрывает только `serialNumber` (все 40 моделей) и
`caseSerialNumber` (A3954) на read-строках, 123 capability-записи. Это не
row-level исключение: каждая read-строка имеет обычный `status` (`verified` для
моделей без других пробелов, `gap` для семи моделей с отклонёнными владельцем
группами), а `capabilityExceptions` указывает серийные возможности. Все прочие
возможности строки подтверждаются per-model/boundary тестами или остаются
собственным `gap`. Row-level `exception` в текущей матрице не используется.

Владелец 2026-12-16 **отклонил** Android-исключения для пяти групп
(`A3931`/`A3935` disabled gestures; `A3028`/`A3029` `autoPowerOff`; `A3951`
sub-modes; `A3955` `immersiveExperience`; `A3909` `batteryLevelLeft`). Эти
19 `capabilityGaps` и 6 write-строк — `status: gap` с `ticket: #431`, без
`evidence` и без `ownerDecision`/exception. Это ставит `--check --strict` в
ожидаемо красное состояние (46 blocking). OD-002 (#372, Desktop/CLI-исключения)
удалён и для Android не используется. `AEXC-001` и `OD-001` остаются в
[`model-parity-android-exceptions.md`](model-parity-android-exceptions.md) и
верхнеуровневом `ownerDecisions`.

Чтобы строка стала row-level `exception` в будущем, нужна запись в
реестре с областью (модели, возможности, операции, места вызова), причиной и
доказательством, а `Decision` должна называть `OD-NNN` из `ownerDecisions`.
Запись `ownerDecisions` содержит `owner`, `decidedAt` (ГГГГ-ММ-ДД), `reference`
(ссылку на конкретный комментарий issue/pull GitHub с якорем `#issuecomment-…` или
`#discussion_r…`) и `summary`. Произвольный `#NNN` или простая ссылка на issue
решением владельца не считаются; гейт отклоняет неизвестный, неуказанный или
неиспользованный `OD-NNN`. Неиспользованное исключение, устаревшая область,
строка вне области — ошибки гейта. Для capability-level исключений действуют те
же требования плюс проверка области по каждой названной capability.

## Системные действия и хранилища

Прикладные строки перечисляют фактические точки Android:

- **Быстрые пресеты**: `DeviceSettingsManager` (`activate`, `create`, `delete`,
  `toggleField`, слоты), `DeviceService.ACTION_QUICK_PRESET` в уведомлении,
  `OpenSCQ30Root.onQuickPresetLoadCurrentSettings` (на ROOT_SHA это тот же
  `createQuickPreset(preset.name)`, то есть перезапись пресета, а не отдельная
  загрузка текущих настроек), таблица `quick_preset` в legacy sqlite.
- **Уведомление и слоты**: `NotificationBuilder`, `DeviceService`
  (`featuredSettingIds`, `ACTION_QUICK_PRESET`), Room-таблицы
  `QuickPresetSlot` и `FeaturedSettingSlot`.
- **Виджет**: `SettingWidget.updateConnectionStatus` / `widgetSettings` /
  `actionSetSettingValue` → `DeviceService.ACTION_SET_SETTING_VALUE`;
  конфигурация в `SettingWidgetConfigurationActivity`; состояние в Glance
  DataStore (`settingIdsKey(model)`, `COMPACT_LAYOUT_KEY`).
- **Плитка LDAC**: `LdacTileService` и `DeviceService.ldacState` +
  `clientSettingAvailability`; запись legacy-ветки идёт broadcast-действием
  `ACTION_SET_SETTING_VALUE("ldac")`, модульная ветка пилота — через
  `ModularDeviceService.setLdac` только при `ModularPilotTile.state`.
- **Локальные профили**: `DeviceSettingsScreen` / `SoundEqualizerProfiles`
  (`importCustomEqualizerProfiles`, `exportCustomEqualizerProfiles*`,
  `shareProfiles`), `DeviceSettingsManager.migrateLegacyEqualizerProfiles`,
  Room `LegacyEqualizerProfile`, `LegacyProfileMigration.start()` при старте
  приложения (`profiles.json`, `profiles-migration.json`, резервная копия
  `legacy-profiles.sqlite`).
- **Устройство и связь**: `DeviceSelectionViewModel`
  (`listDevicesWithBackends` / `listDemoDevices` / `pair`),
  `OpenSCQ30RootViewModel.onDeviceUnpaired`, `DeviceService` +
  `DeviceConnectionController` (`connectWithBackends`, `ACTION_DISCONNECT`,
  `ACTION_RETRY`, `Lost`-удержание 5 минут, `linkReceiver`),
  `ConnectionBackends.AndroidRfcommConnectionBackendImpl`.
- **Автоподключение**: `AutoConnectService`, `AutoConnectReconciler`,
  `CompanionPresenceService` (присутствие, Android 12+),
  `AutoConnectPresence` / `AutoConnectStart` (загрузка и обновление).
- **Хранилища**: `OpenSCQ30SessionModule` открывает
  `dataDir/openscq30_lib.sqlite` (`OpenSCQ30Database`: `paired_device`,
  `quick_preset`, `equalizer_profile` — эти три таблицы создаёт
  `lib/src/storage/migrations/0.sql`); Room `AppDatabase` версии 13
  (`custom_equalizer_profile` — отдельно от sqlite `equalizer_profile` — и
  слоты); `SharedPreferences("preferences")` (`autoConnect`, `theme`,
  `dynamicColor`, `earbudsColor`, `lastDeviceMacAddress`, `soundModesView`,
  `showOneEarbudBadge`, `systemBatteryMode`, legacy `systemBattery`,
  `overviewLayout.*`, `quickToggles.*`); отдельный
  `SharedPreferences("whats-new")` (`version2BreakingChangesMessageShown`);
  резервная копия `dataDir/legacy-profiles.sqlite`; Glance DataStore виджета.

### Особые модели

- **A3954 (Liberty 4 Pro)**: 59 возможностей (15 `information`, 43 `controls`,
  1 `action`), у модели 4 строки матрицы. Пробелы
  `capabilityGaps`: `airplaneMode` и `windNoiseSuppression` (EXC-012),
  `caseSerialNumber` (EXC-002), `dualConnectionsDevices` (EXC-003),
  `serialNumber` (EXC-001), `windNoiseDetected` (EXC-005). Это shared-решения
  других поверхностей; Android-исключений нет, они остаются пробелами #431.
  Доступность учитывает `twsStatus` (EQ/LDAC по `RequiresBothEarbuds`).
- **A3062 (Space One Pro)**: 32 возможности (7/25/0), пробелы
  `dualConnectionsDevices` (EXC-003) и `serialNumber` (EXC-001). Запись и
  чтение идут через legacy-драйвер `lib/src/devices/soundcore/a3062.rs`;
  сохранение EQ при смене режима — цель #425. #428 подключил расширенные
  подрежимы, wind, LDAC и список источников к общему Android boundary: источники
  публикуются только непрозрачными токенами с active/remembered флагами,
  операции адресуют исходный PeerId, а stale revision или заменённый источник
  отклоняются до кадра. В матрице это уточнение `write-settings` и
  `read-settings`; общий capabilityGap `dualConnectionsDevices` остаётся из-за
  shared-поверхностей до #431.
- **A3949 (P20i/P25i/R50i)**: 23 возможности (10/12/1), единственный пробел —
  `serialNumber` (EXC-001). В матрице есть `presetEqualizerProfile`,
  `volumeAdjustments`, `gamingMode`, кнопки и TWS-статус; 22 заводских
  пресета, отказ custom EQ и работа с одной половиной TWS — приёмка #425/#427.
  Общая форма состояния в 88 байт пересекается с A3951, но A3949 выбирается по
  измеренному серийному префиксу `3949` этого состояния, а не по подсказке
  модели (Rust `identify_state`, Android boundary
  `a3949_catalog_contains_only_its_own_rows_and_keeps_the_read_only_curve`).
- **A3951 (Liberty Air 2 Pro)**: 29 возможностей (10/18/1). A3951 имеет
  отдельный ответ идентичности `01 05`, а состояние без него не выбирает
  драйвер; 88-байтная форма не становится A3949 без его серийного префикса.
  Подрежимы `noiseCancelingMode`, `transparencyMode` и `customNoiseCanceling`
  не входят в Android-каталог: у separate-identity сессии нет подтверждённой
  команды выбора (shared EXC-011), протокол без доказательства не расширяется;
  `serialNumber` также не публикуется. Владелец закрытия этих строк или
  согласованного исключения — #431. Android boundary
  `a3951_is_distinct_from_a3949_and_publishes_only_its_shared_catalog`.
- **D1301 (Sleep A30)**: 25 возможностей (7/16/2). Матрица фиксирует единицы
  минут и границы: `autoStopTimerDuration` — 1..240 шаг 1, время будильника —
  0..1439 минут после полуночи, громкость — 0..100, snooze — 0..10, выбор сна —
  `KeepAudio|PauseAudio|PlayLocalAudio`, повтор — дни Sunday..Saturday. Штатный
  Android-путь #429 читает целевой `Readout` (`15 03` таймер и `14 01` список
  будильников) на той же подтверждённой ревизии, что и bulk-состояние; пишет
  через общий каталог (`15 85` с сохранённым неизвестным байтом, `14 81`/`14 82`,
  state-backed флаги) и публикует исходы `AutoStopTimer`/`Alarms` новой
  ревизией. `autoSwitchOnceAsleep` использует общую двухкомандную оркестрацию
  `write_sleep_audio`; `SleepAudioPartial`/`SleepAudioMismatch` не выдаются за
  применение. Пробелы shared-поверхностей: `serialNumber` (EXC-001) — не
  публикуется, Android-исключение не согласовано; `noiseCanceling` (EXC-013) —
  Android-путь #429 читает и подтверждает запись в общем каталоге, но решение
  о строке/исключении остаётся #431. Ограничение списка: при пяти подтверждённых
  будильниках действие `createAlarm` не предлагается, а его запись отклоняется
  до кадра; неизвестный enable-байт таймера скрывает и таймер, и его duration.
  Подтверждённый targeted readout при обрыве после `15 03`/`14 01` остаётся на
  `last_confirmed` той же сессии; новая сессия начинает с пустого readout.
  Boundary-тесты покрывают кнопки, prompt-флаги, `SleepAudioMismatch`, таймаут
  отчёта и неизвестный флаг; реальный JVM-сценарий через сгенерированные
  UniFFI-привязки — `ModularSleepEndToEndTest.d1301CatalogIsReadAndWrittenThroughTheGeneratedUniffiBinding`.
- **D1202 и D1202C**: два отдельных кода с одинаковым набором из 45
  возможностей (13/31/1) и общим legacy-драйвером
  `lib/src/devices/soundcore/d1202.rs`. Пробелы у обоих: `dualConnectionsDevices`
  (EXC-003), `serialNumber` (EXC-001), `windNoiseDetected` (EXC-005). На
  ROOT_SHA legacy Android берёт вариант из сохранённой записи `PairedDevice` и
  выбирает первый Soundcore vendor UUID (или `RFCOMM_UUID`), поэтому UUID
  текущего соединения вариант не различает. В #429 новый путь выбирает
  публичный код по UUID текущего соединения (`D1202_SERVICE_ID` /
  `D1202C_SERVICE_ID`), а не по сохранённой модели; противоречивые оба
  записанных UUID всё ещё открывают реальный family-сервис, но помечают цель
  `ambiguousModel`, поэтому Rust не получает подсказку модели и возвращает
  `ReadOnly(AmbiguousModel)` без каталога и записи (SPP или другой vendor-сервис
  не нужны). При восстановлении UUID читается заново, старый UUID не
  переиспользуется; демо-цель A3954 по-прежнему не читает RFCOMM UUID. Реальный
  JVM-сценарий через сгенерированный UniFFI:
  `ModularSleepEndToEndTest.d1202cToD1202RecoveryUsesTheCurrentUuidThroughTheRealSessionBinding`.
  Владелец закрытия строк и `capabilityGaps` (`dualConnectionsDevices`,
  `windNoiseDetected`, `serialNumber`) или согласованных Android-исключений —
  #431; `windNoiseDetected` не имеет подтверждённого detection bit, а
  `dualConnectionsDevices` не расширяется в #429 без opaque-проекции источников.

### Потребители legacy для согласования с Ф0

Ниже приведены потребители на исходной ревизии ROOT_SHA до перехода на модульное ядро.
В [реестре происхождения](model-parity-provenance.json) раздел `androidSources`
сохраняет девять ссылок на объявления функций в удалённых `lib/src/api/device.rs`,
`quick_presets.rs` и `session.rs`. Проверка использует их только для исходных
строк и мест вызова. Ссылки на действующие настройки и тесты проверяются по текущим файлам.

- **`OpenScq30Session`** (`android/src/api.rs`, `lib/src/api/session.rs`) —
  `pair`/`unpair`/`paired_devices`, `list_devices_with_backends`,
  `connect_with_backends`, `quick_preset_handler`; Kotlin-потребители:
  `DeviceService`, `DeviceSelectionViewModel`, `SettingWidget`,
  `OpenSCQ30RootViewModel`. Открывается в `OpenSCQ30SessionModule` над
  `dataDir/openscq30_lib.sqlite`.
- **`OpenScq30Device`** (`android/src/device.rs`, `lib/src/api/device.rs`) —
  `settings_by_category`, `setting`, `set_setting_values`,
  `watch_for_changes`, `connection_status`, `session_status`; его реализуют
  legacy-драйверы `lib/src/devices` (`demo_device_registry` для демо).
  Потребители: `DeviceConnectionManager`, `DeviceSettingsManager`,
  `NotificationBuilder`, `SettingWidget`, `LdacTileService`,
  `DeviceService`.
- **DTO и UniFFI** (`android/src/serializable.rs`, `android/src/client.rs`,
  `android/src/quick_presets.rs`, `android/src/connection.rs`,
  сгенерированные привязки) — `Setting`, `Value`, `SettingId`,
  `SettingWriteOutcome`, `QuickPreset`, `PairedDevice`,
  `ConnectionDescriptor`, `AvailabilityReason`; значения пересекают границу
  JSON-записью. `android/src/client.rs` отдаёт общие правила
  `lib/src/client` (`clientSettingAvailability`, `clientSettingsPresentation`,
  `clientDisplayedSettings`, `clientGroupSettings`, батареи, шкала режимов,
  профили) — их нельзя дублировать в Kotlin.
- **Каталог и ядро**: `lib/src/client/catalog.rs` — новый общий каталог,
  который #423 выводит через UniFFI в `ModularSnapshot.catalog` и типизированную
  команду `ModularSessionService.writeSetting`; штатный Android его пока не читает.
  `docs/model-parity-1.2.json` (`demoSettings`, `coreCoverage`) и
  `docs/model-parity-surfaces.json` — вход и источник полноты матрицы.
- **Хранилища**: `OpenSCQ30Database` (`lib/src/storage/`, sqlite
  `paired_device`, `quick_preset`, `equalizer_profile`; ровно эти три таблицы
  создаёт `lib/src/storage/migrations/0.sql`, а `profile_migration` — не
  таблица, а Rust-модуль миграции) разделяется с Desktop/CLI по формату; Room
  `AppDatabase` версии 13 (`custom_equalizer_profile`, слоты),
  `SharedPreferences("preferences")`, `SharedPreferences("whats-new")` и бэкап
  `legacy-profiles.sqlite` — Android-локальные; миграция 1.x
  `LegacyProfileMigration` вызывает общий UniFFI `mergeLegacyProfileStore`
  (`android/src/modular/profiles.rs` → `merge_legacy_profiles`).
  `docs/android-interface.md` описывает уже существующий модульный пилот
  (`android/src/modular/`, `features/modular/`, `ModularDeviceService`),
  потребляющий `SessionHandle` отдельно от штатных экранов.

Эти владельцы общих контрактов — вход для #422/#423/#426 и согласования с
Desktop (#420): Android-код не дублирует правила `lib/src/client`, а
хранилища 1.x и их миграцию нельзя менять до #426/#278.

## Команды

```sh
# Сводка и пробелы (exit 0 для структурно корректного документа)
python scripts/model_parity_android.py --report
python scripts/model_parity_android.py --report --json

# A0: структура и полнота; отслеживаемые gap с тикетом допустимы
python scripts/model_parity_android.py --check

# A6 (#431): gap и unknown блокируют, принимаются только verified/exception
python scripts/model_parity_android.py --check --strict

# Отрицательные тесты и весь Python-набор
python -m unittest scripts.tests.test_model_parity_android -v
python -m unittest scripts.tests.test_model_parity_android_fixture -v
python -m unittest discover -s scripts/tests

# Desktop/CLI-проверка сохраняется без изменений (3403 строки)
python scripts/model_parity_surfaces.py --check

# Проверка исторического каталога и значений всех модельных строк
python -m unittest discover -s scripts/tests -p test_model_parity_provenance.py
python -m unittest discover -s scripts/tests -p test_model_parity_android_fixture.py
```

В CI #431 обязательна строгая команда `--check --strict` (шаг
`.github/workflows/test-android.yml`): она проверяет структуру, полноту, все
ссылки доказательств и отсутствие открытых `gap`/`capabilityGap`. На итоговой
ревизии `--check` (A0) зелёный, а `--check --strict` ожидаемо красный: 46
blocking = 27 row gap + 19 open capabilityGap (167 `verified`, 0 row-level
`exception`, 27 `gap`, 82 `capabilityGaps`: 63 resolved / 19 gap, 123
capability-level записи AEXC-001). Там же запускаются Python-тесты
скриптов (включая отрицательные мутации копии матрицы), Rust boundary-тесты
Android и корпус 503 кадров.

### Отрицательные тесты

`scripts/tests/test_model_parity_android.py` проверяет: удаление модели,
строки (включая `read-settings-notification` и `read-settings-widget`) и
отдельной возможности (из строки и из `capabilityGaps`), дубликат модели,
ключа и прикладной строки, неизвестные операцию/место вызова/поле, добавление
`information` в `write-settings`, потерю `control` из записи, неверное место
вызова операции, gap без тикета или причины и с неизвестным тикетом,
`verified` без доказательства или только с `source:`, несуществующий файл,
отсутствующий символ, неверный `matrix:`-якорь, недопустимый `run:`-лог,
`legacy` без источника/matrix и с чужим SHA, статус/доказательство
`capabilityGaps` и блокировку строгого режима открытыми `capabilityGaps`.
Проверяются также модельно-специфичные типы/диапазоны и различия строк,
хранилища (`whats-new`, `equalizer_profile`, `legacy-profiles.sqlite`,
ключи `preferences`), исключения (необъявленное, Desktop-id `EXC-001`, вне
области модели/возможности/операции/места вызова, неиспользованное, дубликат,
причина/доказательство, id на строке не со статусом `exception`, решение
владельца только через `OD-NNN` и `ownerDecisions`) и структурно неверные
типы JSON, которые обязаны давать exit 2 без traceback. Он также ловит
MAC-литерал в строке. `test_model_parity_android_fixture.py` независимо
пересчитывает все 1131 тип/диапазон/опцию по закоммиченной фикстуре,
проверяет `hidden`/`disabled` по общему правилу и отсутствие MAC в фикстуре
и манифесте. `scripts/model_parity_surfaces.py` и его тесты в этом PR не
менялись (эталонный `--check`: 3403/3403).

## Как обновлять в #425–#430 и #431

Меняйте только строки своей модели/семейства: `newPath`, `evidence`,
`status`, `gap`. `verified` ставится с `test:` или `run:` на границе Android
(не по одному чтению исходника); `gap` остаётся с тикетом и причиной.
Открытый `capabilityGap` закрывается переводом `status` в `resolved` с
`evidence` (`test:`/`run:`); без этого он блокирует A6.
Исключение возможно только после решения владельца в
`model-parity-android-exceptions.md` и записи `ownerDecisions` в JSON. При изменении
`docs/model-parity-1.2.json` или `docs/model-parity-surfaces.json` обновите
`capabilities`, `capabilityGaps` и `sharedExceptions` тем же изменением:
гейт назовёт точную модель и строку. На A6 открытых `gap`, `unknown` и
открытых `capabilityGaps`, неподтверждённых строк быть не должно; отдельно
согласованные исключения перечисляются вместе с числом подтверждённых строк.

## Ограничения A0

Матрица фиксирует исходное поведение и целевой результат. На ревизии третьего
раунда 194 строки: 167 `verified`, 27 `gap`, 0 row-level `exception`; 82
`capabilityGaps`: 63 resolved и 19 gap. `--check` (A0) зелёный, `--check --strict`
красный с 46 blocking (27 row gap + 19 open capabilityGap) — это честный список
ожидающих владельческого решения/независимого подтверждения, а не приёмка.
Это виртуальная приёмка, она не заменяет аппаратную #276.
Виртуальные доказательства не заменяют аппаратную приёмку #276; UIA и
эмулятор в #421 не требуются. В матрице нет MAC, серийников, имён источников
и их байтовых представлений.

## Состояние после #424

#424 подключил штатный экран закрытого режима к `DeviceService.modularPilotState` и общему
`ModularSnapshot.catalog`: карточка показывает заряд, прошивку и доступные строки, редакторы
меняют режимы через `writeSetting` с токеном и ревизией, а A3062/A3949 используют свои строки
каталога. Шесть строк `read-settings`/`write-settings` для A3954, A3062 и A3949 получили
обновлённые причины `gap` с этими доказательствами (`ModularDeviceSettingsContentTest`,
`ModularSettingsWriterTest`, `OpenSCQ30RootViewModelTest`, `catalog_tests`,
`ModularDeviceSettingsScreenUiTest`, `ModularDeviceScreenLifecycleTest`). Статусы строк не
менялись: каждая строка описывает всю операцию модели, а семейные проверки #425–#429, общие
поверхности #430 и полный прогон всех 40 кодов #431 ещё впереди. Поэтому `verified` не
добавлялись, открытых `capabilityGaps`/`gap` не уменьшалось, A0 по-прежнему зелёный, а A6 strict
остаётся ожидаемо красным с 268 блокирующим элементом. Строки Desktop/CLI и
`model-parity-surfaces.json` не менялись; #424 не наследует их исключения.

## Состояние после #426

#426 подключил локальные профили эквалайзера и быстрые пресеты к versioned `ProfileStore`,
`Readout.profiles` и `Command::Local`: сохранение/удаление/импорт/экспорт профилей, создание,
изменение, применение и удаление сохранённых пресетов идут через одну модульную сессию с токеном и
ревизией; удаление пишет tombstone в versioned store, поэтому повторный merge 1.x не воскрешает
удалённое. Штатный экран получил страницу «Мои профили» (импорт/экспорт, ручной перенос Room-профилей,
сохранение/удаление/применение) и страницу/редактор быстрых пресетов; частичная остановка пресета
возвращает `PresetStopped` с подтверждённым снимком и причиной. Обновлены только 14 прикладных строк
#426: 13 переведены в `verified` с Rust/JVM/Compose-доказательствами (`local-profile.storage`,
`profiles.migration`, `storage.quick-presets`, `storage.equalizer-profiles`,
`storage.profile-backup`, а также UI-строки `quick-preset.activate`, `quick-preset.save`,
`quick-preset.delete`, `quick-preset.toggle-field`, `quick-preset.load-current`,
`local-profile.import`, `local-profile.export`, `local-profile.legacy-migrate` — после исполненного
полного `connectedX86_64DebugAndroidTest` на `Pixel_8_Pro` API 37 с
`ModularProfilesAndPresetsUiTest`: меню/маршруты, импорт/экспорт, legacy-баннер, создание/редактор/
load-current/удаление пресета, `PresetStopped`, RU и крупный шрифт). Строка
`quick-preset.slot-config` остаётся `gap` с тикетом #430 (настройка слотов уведомлений относится к
системным поверхностям; сохранение Room-слотов, их разрешение по модели и имени и очистка обоих
написаний при удалении покрыты #426). Открытых строк-пробелов стало 181, `capabilityGaps` — 87
(268 блокирующих элементов для A6 strict). Строки моделей, Desktop/CLI и
`model-parity-surfaces.json` не менялись; аппаратная приёмка и подписанное обновление остаются в
#276. Подробный протокол до/после и владельцы записей —
[`docs/evidence/426-android-profiles.md`](evidence/426-android-profiles.md).

## Состояние после #427

#427 подключил кнопки, жесты и обычные настройки наушников через тот же общий каталог и
`writeSetting`: добавлены проверки адаптера для всех 40 кодов, включая набор строк
кнопок/жестов/настроек наушников у каждой применимой модели, одно-/двухкадровые назначения
(`DoublePress`, семейные, парные и dual-кнопки), скрытие disabled/неизвестных действий, ACK
сброса без автоматического повтора и потерю ACK (`android/src/modular/catalog_tests.rs`).
Сторону одноушного A3949 определяет общий каталог (`lib/src/client/catalog/buttons.rs`):
отсутствующая сторона и жесты при неизвестном host не попадают в его строки, тогда как
не-A3949 модели сохраняют обе стороны и принимают запись (проверено для A3954 с host Right и
неизвестным host). Kotlin не дублирует это правило: `SoundControlsPage` только группирует
полученные строки. Опции общих селектов локализуются в общем каталоге через библиотечный Fluent
(`catalog/labels.rs`), английские display-строки сохранены; UI по-прежнему рисует
`localizedOptions`. Фабричные пресеты эквалайзера остаются в зоне #425 и не менялись.

Два подтверждённых state-ряда отсутствуют в legacy-инвентаре A0 (`docs/model-parity-1.2.json`):
`voicePrompt` у A3116 (целевая команда) и `gamingMode` у A3959 (прошивка ≥1.60). Они явно
описаны как дополнительные ряды вне точного legacy-набора, их чтение и запись проверены
adapter-тестом; схема A0-строк и `capabilityGaps` ими не расширяется. Для D1301 adapter-тест
проверяет `buttonsEnabled`, четыре prompt-флага и `resetButtonsToDefault` (ACK-only).
`ModularCatalogTest` проходит реальные привязки UniFFI для обратимого жеста A3954 и `Accepted`
сброса; Compose-тесты на AVD — страницу управления A3949 на одном наушнике, отсутствие host,
явное подтверждение сброса и русские подписи открытого селекта жестов.

Причины `gap` обновлены у 78 строк (`read-settings` и `write-settings` для 39 применимых
моделей; у A3004 нет строк #427). Статусы, `capabilityGaps`, исключения и строки
Desktop/CLI не менялись: `--check` зелёный, `--check --strict` остаётся ожидаемо красным
с 268 блокирующим элементом до общей приёмки #431. Доказательства и ограничения —
[`docs/evidence/427-android-buttons.md`](evidence/427-android-buttons.md).

## Состояние после #429

#429 подключил специальные настройки сна D1301 и различение вариантов моделей.
Android-адаптер `android/src/modular/` читает целевой `Readout` таймера и
будильников того же соединения и публикует каталог одной подтверждённой
ревизией; целевые записи `SetAutoStopTimer`/`SetAlarm`/`DeleteAlarm` применяют
подтверждённый отчёт, обновляют кэш и публикуют новую ревизию без ожидания
state-записи, а устаревшая ревизия отклоняется до кадра. Общая
`catalog::setting` больше не предлагает `createAlarm` при полном списке из пяти
записей и не публикует duration при неизвестном enable-байте таймера.
`ModularWriteResult` для `AutoStopTimer`/`Alarms` формируется из подтверждённого
отчёта и свежего снимка; неожиданный diagnostic `Probe` не выдумывает значение
и остаётся `UnsupportedOutcome` (каталог не подаёт probe-команды). Шесть строк
`read-settings`/`write-settings` D1301, D1202 и D1202C получили обновлённые
`newPath`/`gap.reason` с Rust- и JVM-доказательствами, а причины специальных
`capabilityGaps` D1301, D1202, D1202C, A3949 и A3951 называют владельца #431
или границу согласованного исключения. Статусы не менялись: это по-прежнему
`gap` до общей приёмки #431, поэтому A0 зелёный, а A6 strict остаётся ожидаемо
красным с 268 блокирующим элементом. Строки A3949/A3951 не переписывались в
JSON, чтобы не дублировать изменения #425–#428; их различение и владельцы
зафиксированы здесь и в [отчёте #429](evidence/429-android-sleep.md).

## Состояние после #430

#430 согласовал системные поверхности закрытого режима с одной сессией: уведомление, виджет и
плитка LDAC читают тот же `AutoConnectCoordinator.pilotState`, что и штатный экран, а
`DeviceService` в closed mode больше не публикует legacy-уведомление. Обновлены причины `gap` у
всех 80 модельных строк `read-settings-notification`/`read-settings-widget` (общий механизм по
`ModularSnapshot.catalog`; доказательства — `ModularSystemSurfacesTest`, `ModularPilotActionTest`)
и 11 прикладных строк `quick-preset.activate`/`notification-action`, `featured-setting.*`,
`widget.*`, `ldac-tile.*`, `storage.preferences`, `storage.widget-state`,
`storage.whats-new`. Тикет `gap` этих строк — `#431`: построчное подтверждение на границе
клиента для всех 40 кодов остаётся обязательной приёмкой A6. Статусы строк, `verified`,
`capabilityGaps`, исключения и Desktop/CLI-матрица не менялись; A0 по-прежнему зелёный
(181 row gap + 87 open capabilityGap), A6 strict остаётся ожидаемо красным с 268 блокирующим
элементом. Для `ldac-tile.write` обновлена ссылка на `modularService.writeSetting` вместо
прежнего `setLdac`: клик плитки теперь передаёт ревизию снимка вместе с токеном сессии.

На эмуляторе `Pixel_8_Pro` (x86_64, API 37) `ModularSystemSurfacesInstrumentedTest` (8 тестов;
полный набор 49/49, базовый прогон до них 41/41) проверил на виртуальном A3954 закрытый
foreground-`DeviceService`, одно модульное уведомление и его смену с новой ревизией, избранный
заряд из каталога, `PendingIntent` уведомления (включая отказ устаревшим sequence/viewRevision/
поколению сессии), остановку службы по Disconnect и повторный выбор устройства, Glance-строки
из каталога и запись `settingIntent`→`writeSetting`, состояние плитки LDAC и запись с ревизией,
а также `Reconnecting`/read-only через реальный presenter/sink. Остальные коды, реальный RFCOMM
и ручные системные нажатия остаются #431/#276; статусы строк не менялись.

После первого независимого ревью (эмуляторный прогон выше — на исправленном head `4f84e070e`):
Disconnect получил типизированный `DisconnectOutcome` и останавливает службу только после
подтверждённого разрыва своей ревизии/сессии; `applyStoredQuickPreset`/Rust
`apply_stored_quick_preset` повторно проверяют токен и `expectedRevision` до кадра
(`StaleRevision`); recovering-виджет показывает read-only строки последнего каталога, а
`INFORMATION`-строки всегда являются значением без контроля; неизвестная библиотека пресетов
скрывает кнопки. Добавлены Robolectric-тесты на канал/уведомление, гейты POST_NOTIFICATIONS для
BOOT_COMPLETED/MY_PACKAGE_REPLACED и отказ BLUETOOTH_CONNECT без demo-подмены. Усиленный
`ModularSystemSurfacesInstrumentedTest` прошёл на эмуляторе 48/48 на head `4f84e070e`, а после
P2-фикса и добавления теста closed→legacy — 49/49. Статусы строк по-прежнему не менялись.

Повторное ревью P2: `OpenSCQ30RootViewModel` больше не снимает binding по `Closed` +
`wasExplicitlyDisconnected()` — на живом сервисе `switchToLegacy` освобождает modular-сессию и
подключает legacy, не отцепляя UI. `DeviceService` при `ACTION_DISCONNECT` публикует
`isRunning=false` до `stopSelf()`, поэтому явный Disconnect из уведомления/виджета по-прежнему
освобождает binding и даёт сервису дойти до `onDestroy`. JVM-тесты:
`aClosedToLegacyHandoverKeepsTheBoundServiceAndShowsTheLegacyConnection` и
`aServiceStopStillUnbindsTheClosedModeScreen`, а на эмуляторе —
`closedToLegacyHandoverKeepsTheLiveServiceBoundAndShowsTheLegacyConnection` (49/49 после P2-фикса).

## Состояние после третьего раунда ревью #431

Третий раунд ревью вернул два P1 по истинности owner decisions и широте
исключения. Владелец 2026-12-16 **не утвердил** Android-исключения для пяти
технических групп («Не утверждаю — оставить gap»). Поэтому `OD-002` (#372) и
`AEXC-002…AEXC-005` удалены, 19 `capabilityGaps` и 6 write-строк пяти групп
оставлены `gap` с тикетом #431; без GitHub owner-decision anchor они не записаны
как owner decisions. `--check --strict` снова красный: **46 blocking =
27 row gap + 19 open capabilityGap** (167 verified, 0 row-level exception,
27 gap, 123 capability-level AEXC-001, 82 capabilityGaps = 63 resolved + 19 gap).
`--check` (A0) зелёный только как структурный/advisory режим, не как приёмка.

`OD-001` (#138) остался единственным owner decision. `AEXC-001` стал
capability-scoped: в строке новое поле `capabilityExceptions: {"serialNumber":
"AEXC-001", ...}`, только для serialNumber/caseSerialNumber; гейт валидирует
область по каждой capability, запрещает неизвестные/вне-строчные ключи, сочетание
с row-level exception и требует обычное `test:`/`run:` evidence для `verified`
строки. `exception` row-level больше нет; 120 read-строк имеют обычный статус
`verified`/`gap`. Добавлены negative-мутации на область capability, неизвестный
id, unknown-строку, evidence и application-row; Python-набор — 103 теста в
модуле и [полный набор прогоняется в evidence](evidence/431-android-parity.md).

Shared-слой и Desktop/CLI матрица приведены в согласованность: A3954
`airplaneMode`/`windNoiseSuppression`/`windNoiseDetected` и D1202/D1202C
`windNoiseDetected` реально публикуются общим каталогом, поэтому 10 клеток
`desktop-pilot`/`cli` переведены из исключений в `verified` с CLI/Desktop
тестами, а устаревшие `EXC-005` и `EXC-012` удалены; знаменатель остался
**3403/3403**, `model_parity_surfaces.py --check` зелёный. Desktop-матрица
изменена только ради истинности shared-изменений, не ради Android-гейта.

A3909 preset restore исправлен: `presetEqualizerProfile` принимает
`optionalString null` и переводит его в custom preset с текущей кривой; для
нулевой custom-кривой свежее состояние подтверждает `Applied` (ненулевая
остаётся ACK-only `Accepted`). Тест всегда отправляет null для исходного `None`
и проверяет `Applied` + точное равенство исходному снимку. A3954-тест теперь
проверяет значение `windNoiseDetected` до/после записей airplane/wind, а не только
наличие типа. Системные поверхности второго раунда (два слота, refresh, 40
каталожных JVM/Robolectric проекций) не менялись. A3876 `Lights` и UI слотов
остаются описанными как найденные parity-дефекты в scope PR.

Команды, результаты, точный список 19 gap-capability + 6 gap-строк и
owner/hardware ограничения — в [`docs/evidence/431-android-parity.md`](evidence/431-android-parity.md).

## Состояние после четвёртого раунда ревью #431 (Codex S2/S3/S4)

Четвёртый раунд не менял owner-решение: strict по-прежнему честно красный
(**46 blocking = 27 row gap + 19 open capabilityGap**, 167 verified, 27 gap,
0 row-level exception, 123 capability-level AEXC-001, 82 capabilityGaps =
63 resolved + 19 gap). Исправлены три находки Codex:

- **S2 (airplaneMode read-back mismatch).** После отправленного кадра `06 81`
  расхождение контрольного чтения больше не превращается в
  `Model(InvalidSoundModeWrite)` → `Rejected(UnsupportedSoundMode)`. Сессия
  возвращает типизированный `CommandError::AirplaneModeMismatch { requested,
observed }`, а Android-мост (`From<CommandError>`) относит его к
  `Unconfirmed` → `ModularWriteResult::Failed { failure: Unconfirmed }`.
  Последнее подтверждённое состояние (свежее чтение со старым airplane byte)
  сохраняется; отдельный отказ до кадра остаётся `Rejected`. Покрыто
  тестами SessionHandle и прямого вызова Rust-моста, включая записанный кадр и повторную
  попытку после одноразового mock-сценария
  `VirtualSoundcoreDevice::with_first_airplane_mode_mismatch`.
- **S3 (полное 4-байтное тело A3954).** Тест обратимости использует
  фиксированное состояние с ненулевыми соседними полями
  (`VirtualSoundcoreDevice::with_a3954_sound_mode_controls([0x00, 0x08, 0x01,
0x03])`: NoiseCanceling, позиция 8, AutomaticUpdate, wind suppression +
  detection) и сверяет все четыре байта обеих записей по независимым
  литералам: `[00 08 01 00]`, `[00 08 01 01]`, `[00 08 00 01]`,
  `[00 08 01 01]`. Контрольные ответы берутся из эталонного кадра с заранее
  заданными значениями четырёх полей. Для каждого варианта соседних полей
  отдельно проверяются `Applied` и точное тело единственного кадра записи.
- **S4 (`test:`- ссылки).** Валидатор требует точное определение
  исполняемого теста в тестовой зоне подходящего языка (Rust `#[test]`/
  `#[tokio::test]`, Kotlin `@Test`/backtick, Python `def`/`Class.method`), а не
  подстроку в документе или комментарии. Все действительные `test:`-ссылки
  матрицы (их 88 после добавления 6 ссылок на новые A3954-тесты) и ссылки
  реестра исключений разрешаются; отрицательные примеры #421 и мутации
  падают с exit 2 независимо от 46 gap-блокеров (`validate()` непуст,
  `blockingA6` остаётся 46). В `test-android.yml` шаги Python/Rust/Gradle
  после строгого гейта получили `if: ${{ !cancelled() }}`, поэтому
  negative-тесты реально исполняются в CI, хотя strict-гейт остаётся красным.

Подробности, точные команды и результаты — в
[`docs/evidence/431-android-parity.md`](evidence/431-android-parity.md).

## Решение владельца 17.12.2026 и контракт A6.1 (#465)

Хронология сохранена: **16.12.2026** владелец отклонил Android-исключения для
пяти технических групп («Не утверждаю — оставить gap»), поэтому `OD-002` и
`AEXC-002…AEXC-005` удалены, а 19 `capabilityGaps` и 27 строк остаются `gap` с
тикетом `#431`. **17.12.2026** владелец в
[комментарии к #431](https://github.com/SckraT/OpenSCL4/issues/431#issuecomment-7800235061)
уточнил доказательную базу для этих семи моделей (A3028, A3029, A3909, A3931,
A3935, A3951, A3955):

1. **Виртуальная приёмка.** Допустимы проверенные реализации legacy
   OpenSCL4/OpenSCQ30 и независимо подготовленные протокольные фикстуры без
   обязательного физического захвата. Указываются источник, версия,
   преобразования и границы доказательства; реконструкции маркируются явно.
   Ожидаемые байты и результат имеют проверяемое основание вне кода под
   тестом; изменяемый mock или кодек под тестом не является единственным
   oracle. Синтетический ответ не выдаётся за аппаратный замер.
2. **Условная доступность.** Паритет засчитывается при совпадении с legacy во
   всех вариантах состояния, включая отсутствие поля, прошивку, TWS и
   отключённые жесты. Проверяются положительная ветвь и отказ; при отказе до
   отправки управляющий кадр не отправляется.
3. **A3955 Immersive Experience.** Разрешена ACK-only запись существующей
   командой без вымышленного read-back. Фактическое значение неизвестно, в том
   числе после ACK: успех — `Accepted`, потеря подтверждения после отправки —
   `Unconfirmed`, `Applied`/`AlreadyInState` из кэша не выводятся. Чтение на
   экране, в уведомлении и виджете показывает отсутствие подтверждённого
   значения; отметка последнего принятого действия допустима только в текущей
   сессии и сбрасывается при смене цели/переподключении.

Это решение **не является Android-исключением** и не переводит `gap` в
`verified` автоматически. Единственное исключение остаётся capability-level
`AEXC-001` по `OD-001` (#138): приватность серийных номеров сохраняется
полностью, включая запрет на их публикацию в `SessionView`, каталоге,
уведомлении и виджете. Desktop/CLI-исключения не наследуются. До фактического
закрытия пробелов модельными тикетами `#466–#470` и сведения `#471` матрица не
меняется: `--check` (A0) зелёный, `--check --strict` по-прежнему exit 1 с
**46 blocking = 27 строк gap + 19 открытых capabilityGap**, `blockingA6=46`.
Знаменатель Desktop/CLI остаётся `3403/3403` и в этой работе не меняется.

### Базовая карта на контрактном SHA

Полная карта «модель → capability → строки → доказательства» зафиксирована в
[`docs/model-parity-android-baseline.json`](model-parity-android-baseline.json)
(контрактный BASE SHA `a99bef6b27600aa73ad2cc84cb3f943760656cf9`, ревизия
legacy-снимка `6ffbed9c3f25a13d8ee49e5377dcf43092dd2192`). Для каждой из 40
моделей в `models[code].capabilities[capability]` перечислены строки
`operation/callSite`, а в `models[code].rows[operation/callSite]` — статус,
`evidence`, `capabilityExceptions` и `gap`/причина; `capabilityGaps` хранит
открытые/закрытые пробелы возможностей, `application` — 34 прикладные строки.
Базовая карта неизменяема: `#471` добавляет новые доказательства в матрицу и
отчёт, но не переписывает исторический снимок.

Исходные числа: **40 кодов**, **194 строки** = 160 модельных + 34 прикладные,
**167 verified** = 99 read + 34 write + 34 прикладные, **27 gap** = 21 read +
6 write, row-level `exception` 0, `unknown` 0. `capabilityGaps`: **82** =
63 resolved + **19 gap**; capability-level `AEXC-001` — **123** записи
(120 `serialNumber` + 3 `caseSerialNumber` на read-строках A3954), `OD-001` —
единственное owner decision. `blockingA0=0`, `blockingA6=46 = 27 + 19`.

Семь зависимых моделей дают ровно **27 строк gap** и **19 открытых
capabilityGaps** (46 блокеров strict; числа блокеров в тикетах #466–#470
считают строки и открытые capabilityGaps вместе):

| Тикет     | Модели        |                                      Gap-строки |                                              Открытые capabilityGaps | Блокеры strict |
| --------- | ------------- | ----------------------------------------------: | -------------------------------------------------------------------: | -------------: |
| #466      | A3028, A3029  |                 4 + 4 = 8 (по 3 read + 1 write) |                                           1 + 1 = 2 (`autoPowerOff`) |     5 + 5 = 10 |
| #467      | A3909         | только 3 read-строки; write-settings `verified` |                                               1 (`batteryLevelLeft`) |              4 |
| #468      | A3931, A3935  |                                       4 + 4 = 8 |                                  6 + 6 = 12 (six gestures на модель) |   10 + 10 = 20 |
| #469      | A3951         |                                               4 | 3 (`noiseCancelingMode`, `transparencyMode`, `customNoiseCanceling`) |              7 |
| #470      | A3955         |                                               4 |                                            1 (`immersiveExperience`) |              5 |
| **Итого** | **7 моделей** |                                          **27** |                                                               **19** |         **46** |

A3909 в базовой карте имеет только три read-строки (`read-settings`,
`read-settings-notification`, `read-settings-widget`) с gap по
`batteryLevelLeft`; запись A3909 уже `verified` и в объём #467 не входит.
A3955 в базе — четыре gap-строки (чтения и запись); контракт #470 требует,
чтобы после реализации чтения подтверждали именно неизвестное состояние (без
вымышленного значения), а запись работала ACK-only с `Accepted`/`Unconfirmed`.
Остальные 33 модели дают 132 verified модельные строки; вместе с A3909 write
(1) и 34 прикладными строками это 167 verified.

### Формат фикстуры и доказательства

Реестр [`docs/model-parity-android-fixtures.json`](model-parity-android-fixtures.json)
имеет `schemaVersion: 1` и массив `fixtures`. Запись добавляется вместе с
реализующим её тестом и путём `test:путь::символ`; валидатор —
`scripts/model_parity_android_contract.py::validate_fixture_record` и
`validate_fixture_registry`. Поля записи:

- `id` — стабильный идентификатор вида `a3028.autoPowerOff.67b-reconstruction`;
  `model` — публичный код из реестра; `capability` — id из `demoSettings`.
- `state` — явный вариант состояния: `variant` (текстовое имя варианта),
  `lengthBytes` — длина **тела** декодированного ответа `01 01`, без 5-байтного
  заголовка, 2-байтной команды, 2-байтного поля длины кадра и 1-байтной
  контрольной суммы (10 байт overhead), `firmware`, `tws`
  (`connected|disconnected|mixed|unknown|absent|not_reported`), непустой
  объект `flags` (TWS/включённость кнопок/признаки полей) и список
  `unknownOrAbsent` (какие поля неизвестны или отсутствуют, включая `0xFF`).
  Полная длина кадра хранится отдельно в самом кадре (little-endian поле на
  байтах 7–8) и не подставляется в `lengthBytes`: например,
  `a3955-pilot-state.bin` — полный 165-байтный кадр с 155-байтным телом,
  `a3947-pilot-state.bin` — 169-байтный кадр с 159-байтным телом; у `12 81`
  однобайтное тело и 11-байтный полный исходящий кадр. `bytesReference`
  ссылается на закоммиченный бинарный state-oracle и обязателен для моделей с
  таким oracle (A3909, A3951, A3955). Валидатор независимо декодирует
  `bytesReference` как полный `01 01` кадр (заголовок `09 FF 00 00 01`, команда,
  поле полной длины, аддитивная контрольная сумма) и требует, чтобы длина
  декодированного тела совпадала с `lengthBytes`. Намеренно неверная длина в
  копии записи (например, 165 вместо 155 для A3955) отклоняется; бинарные
  oracle-байты под фикстуру не изменяются.
- `provenance` — `kind` один из `legacy_reference`, `independent_reference`,
  `reconstruction`, `hardware_capture`; `legacySource` с `path` (только
  `lib/src/devices/…`), `symbol`, `revision` и `link` (`https://…`);
  `origin` (происхождение state и байт: модель, ревизия источника, прошивка и
  вариант, граница measured/legacy/reconstruction) и `masking` (какие
  идентификаторы заменены синтетическими значениями и какие тела/кадры их не
  содержат; без реальных serial/MAC и локальных путей); непустой `basis` из
  проверяемых ссылок вне кода под тестом; для `hardware_capture` обязателен
  `captureReference`. Запись с реконструкцией в `origin` обязана иметь
  `kind: "reconstruction"`; синтетические и legacy-derived данные не выдаются
  за новый аппаратный захват.
- `expected` — `availability` (`Available|ReadOnly|Unavailable|Absent`, для
  не-`Available` обязательна причина), `read` (`present|absent|unknown|not_applicable`;
  значение только при `present`), `write` (`available|refused|not_applicable`,
  `command`, `outboundBody`, `outcome: Applied|AlreadyInState|Accepted|Unconfirmed|RejectedBeforeFrame|Unavailable|NotApplicable`,
  `stateAfter`) и непустой `basis` ожидаемых байт/результата. Правила
  согласованности: `Unavailable` требует `read` `absent`/`not_applicable` и
  `write` `refused`/`not_applicable` с `Unavailable`/`RejectedBeforeFrame`/
  `NotApplicable` и без тела; `Absent` — `read` `absent`/`not_applicable` и
  `write` `not_applicable`/`refused` без тела; `ReadOnly` — `read: present` и
  `write` не `available` (только `not_applicable` или явный отказ до кадра).
  Для `Available` control нужен `read: present`, для `information` запись
  `not_applicable` и `read: present`, для `action` чтение `not_applicable`.
  **ACK-only** (`Accepted`/`Unconfirmed`, без `stateAfter`) и `read: unknown`
  разрешены только для A3955 `immersiveExperience`, причём при
  `availability: Available` (или `write.state: available`) для неё обязательны
  `read: unknown` и только `Accepted`/`Unconfirmed`; при `Unavailable`,
  `ReadOnly` или `Absent` у A3955 допустимы `read: absent|not_applicable` и
  соответствующий отказ/`not_applicable` без выдуманного значения (при
  `ReadOnly` — `absent`/`not_applicable`, не `present`). Все остальные
  доступные записи требуют `Applied`/`AlreadyInState` с полным телом,
  командой и непустым `stateAfter` (подтверждение чтением или независимым
  измеренным ответом) либо явного `refused` без тела. `stateAfter` допустим
  только для `Applied`/`AlreadyInState`; для отказа до отправки тело обязательно
  `null`/пусто. Отрицательные сценарии других моделей (например, потерянный
  ACK или неизвестное значение) проверяются обычными unit-тестами и не
  описываются как ACK-only/`unknown` fixture этого формата; fixture не
  выставляет статус `verified` и не ослабляет приёмку.
- `evidenceBoundary` — явная граница: что фикстура доказывает и чего не
  доказывает. Для не-`hardware_capture` обязательно явно указано, что это не
  аппаратный захват; синтетика не выдаётся за замер. `test` — реальный
  исполняемый тест (`test:android/...::symbol`; для фикстуры — из
  `android/`, `lib/`, `core/` или `transports/`, не из `scripts/`/`docs/`), который использует запись.

`basis` обеих частей проверяется по фактическим файлам и **точным** якорям:
допустимы `source:` только из legacy `lib/src/devices/`; `doc:` только из
зафиксированного allowlist трёх независимых protocol/legacy-документов
(`core/data/README.md`, `docs/device-development.md`,
`docs/history/upstream.md`) с якорем — точным заголовком или полной строкой
(не подстрокой); `fixture:` только из зафиксированного на BASE
(`a99bef6b27600aa73ad2cc84cb3f943760656cf9`) allowlist 92 существующих файлов
`core/data/` и `docs/model-parity-android-legacy-demo.json` с якорем — точным
ключом верхнего уровня JSON (или полной строкой текста; бинарные файлы не
принимают произвольный substring), и `matrix:docs/model-parity-1.2.json#…`.
Новые oracle-файлы в `core/data/` или docs не может добавить модельный тикет:
они допускаются только интегратором/ревью через изменение allowlist. Документы,
изменяемые или создаваемые этим же PR (`docs/model-parity-android.md`,
`docs/evidence/*` и т.п.), произвольные `docs/*`, моки `transports/mock/`, код
под тестом (`lib/src/client/`, `core/crates/`, `android/`, `scripts/`) и
двусмысленные якоря вроде `::the` отклоняются: тикет не может сам стать
oracle. Записи не содержат MAC-литералов, serial-подобных литералов (16
символов upper alnum) и локальных абсолютных путей; fixture для
`serialNumber`/`caseSerialNumber` запрещён — они остаются под приватностью
AEXC-001. В #465 реестр поставляется пустым (формат и валидатор проверены
отрицательными тестами); #466–#470 добавляют в него свои записи, не меняя
чужие и не регистрируя capability как verified в общей матрице.

### Общий путь проверки и границы файлов

Общий путь: **виртуальный транспорт** (`openscl4-transport-mock`/
`RecordingProvider`/`RewriteProvider` в тесте) → **`ModularSessionService` →
`SessionRunner`/`SessionHandle`** → **Rust-мост** (`ModularSessionService.open_with`,
`write_setting`, снимок и запись кадров) → **UniFFI-привязки/ Kotlin** (JVM-тесты
`ModularCatalogTest`, `ModularSleepEndToEndTest` и др. через
сгенерированный `ModularSessionService`) → штатные Compose/уведомление/виджет.
Rust-тест границы вызывает методы моста напрямую в процессе и не является
проверкой сгенерированных Kotlin-привязок; JVM-тест с реальными привязками,
Robolectric/Compose и инструментальный тест — разные уровни доказательства.
Второй транспорт, парсер в Kotlin и обход `SessionHandle` запрещены.

`android/src/modular/parity_contract.rs` — общий тестовый harness для #466–#470:
`open_case_with`/`open_recording` открывают реальный `ModularSessionService` над
виртуальным провайдером с временным profile store; `RecordingProvider`/
`RewriteProvider` записывают исходящие кадры и позволяют независимо подменить
ответ; `write_setting`, `wait_for`, `snapshot_of`, `catalog_entry`, JSON-хелперы
и `OpenCase` переиспользуются. Для доступности по состоянию:
`SnapshotVariant::new(model, variant, expected_absent)` +
`with_presentation_omitted(...)` и `validate_catalog_absence`/
`assert_catalog_absence`. Функция **не имеет** глобального списка разрешённых
пропусков по коду модели: она принимает конкретный именованный вариант
состояния и явный `expected_absent`, требует, чтобы каждая отсутствующая в
каталоге capability была объяснена либо этим списком, либо явным
presentation-исключением, и одновременно отклоняет появление заявленной
отсутствующей capability. Базовый снимок использует только вариант
`baseline-legacy-demo-v1` (`baseline_snapshot_variant` в `parity_tests.rs`);
новые состояния (60/67/70 байт, TWS, включённые/смешанные жесты, прошивка,
unknown/absent) передают собственный `SnapshotVariant`. Негативные тесты
harness проверяют пропуск без объявления, появление «отсутствующей» capability,
неизвестный id, пустое имя варианта и двусмысленное объяснение.

Границы владения (контракт #465, до #471):

- **Каждая модельная ветка #466–#470** меняет только код и тесты своей
  модели/семейства и добавляет свой новый Android-модуль тестов:
  `parity_a3028_a3029_tests.rs` (#466), `parity_a3909_tests.rs` (#467),
  `parity_a3931_a3935_tests.rs` (#468), `parity_a3951_tests.rs` (#469),
  `parity_a3955_tests.rs` (#470); в `android/src/modular/mod.rs` — только одну
  строку `#[cfg(test)] mod ...;`. В общий Rust-код (`lib/src/client/…`,
  `core/crates/…`, `transports/mock/src/virtual_device.rs`) ветка вносит только
  минимальные изменения своей модели; если файл нужен нескольким веткам,
  координатор назначает одного владельца общей правки. Запись фикстуры своей
  модели добавляется в `docs/model-parity-android-fixtures.json` (append-only,
  без правки чужих записей).
- **Только интегратор #471** меняет `docs/model-parity-android.json`,
  `docs/model-parity-android-exceptions.md`, `ownerDecisions`, глобальные
  счётчики, baseline/progress-тесты `scripts/tests/test_model_parity_android.py`,
  `scripts/model_parity_android.py`, `scripts/model_parity_android_contract.py`,
  `docs/model-parity-android-baseline.json`, `docs/model-parity-android.md`,
  `docs/evidence/431-android-parity.md`, общий harness
  `android/src/modular/parity_contract.rs` и базовые ожидания
  `android/src/modular/parity_tests.rs`. Сгенерированный
  `android/app/src/test/resources/android-parity-snapshots.json` пересобирает
  интегратор после сведения (`A6_WRITE_SURFACE_FIXTURE=1`); ветки могут
  перегенерировать его локально только для своих прогонов и не правят его
  вручную. Поле `sourceRevision` в нём фиксирует ревизию legacy-поведения
  (`ROOT_SHA`, равный `sourceRevision` матрицы `docs/model-parity-android.json`),
  а не ревизию генерации, и сверяется с матрицей тестом; сам снимок —
  характеризующий, независимый эталон — `docs/model-parity-android-legacy-demo.json`.
  Исключения и счётчики авансом не меняются.
- **Передача изменений строк и доказательств**: каждая модельная ветка
  прикладывает к PR/тикету JSON вида
  `{"ticket":"#466","contractSha":"<40 hex>","models":[{"code":"A3028","rows":[{"operation":"…","callSite":"…","status":"verified","evidence":["test:…::…"]}],"capabilityGaps":[{"capability":"autoPowerOff","status":"resolved","evidence":["test:…::…"]}]}],"fixtures":["<id>"]}`.
  Валидатор — `validate_handoff` в `scripts/model_parity_android_contract.py`:
  ключ строки обязан существовать, целевая строка обязана быть сейчас `gap`
  (переход только `gap → verified`), целевой capabilityGap — `gap` (переход
  только `gap → resolved`); дубли модели, строки или capabilityGap в одном
  handoff и повторное применение уже `verified`/`resolved` цели отклоняются.
  Доказательства только `test:`/`run:` с существующими символами тестов
  Android/lib/core/transports (не `scripts` и не `docs`), id фикстур объявлены
  в реестре, `ticket` — только #466–#470 (тикет матрицы вроде #431 не
  принимается), `contractSha` — 40 hex. Интегратор #471 применяет изменения по
  ключам, пересчитывает матрицу/счётчики, прогоняет baseline- и progress-тесты
  (которые остаются зелёными при закрытии пробелов), обновляет отчёт и фиксирует
  новые доказательства в `docs/evidence/431-android-parity.md`.

### Тесты baseline и прогресса

`scripts/tests/test_model_parity_android.py` разделён на слои:

- `BaselineSnapshotTest` читает неизменяемую
  `docs/model-parity-android-baseline.json` и проверяет точные 40/194/167/27/46,
  82/63/19, 123 записи `AEXC-001`, единственный `OD-001`, карту capability →
  строки → доказательства и раскладку семи моделей (включая три read-строки
  A3909 и 4 строки A3955). Он не перечитывает текущую матрицу, поэтому закрытие
  пробелов в #471 не делает его красным; его отрицательные тесты портят копию
  baseline (пропуск строки/возможности, ссылка на документ, неверная карта,
  счётчик) и требуют ошибку.
- `CurrentProgressTest` проверяет **текущую** матрицу по существу: структурную
  валидность, неизменный состав 40 кодов/194 строк/1131 возможностей, отсутствие
  неизвестных/row-level исключений, сохранение `AEXC-001` ровно в 123 записях и
  `OD-001`, монотонные переходы `gap→verified` и `gap→resolved` только с
  разрешающимися `test:`/`run:`, запрет регрессии verified/resolved и запрет
  новых исключений/оправданий. Живой `--check --strict` должен быть красным с
  точным фактическим числом, пока есть gap/открытые capabilityGaps, и зелёным
  при нуле; `--check` A0 зелёный всегда. На контрактном SHA это 46 (27+19), а
  после #471 те же тесты ожидаемо зелёные без правки baseline.
- `FixtureContractTest`/`HandoffContractTest` проверяют формат фикстур,
  декодирование бинарных state-oracle по `state.bytesReference` и точное
  совпадение `lengthBytes` с длиной тела, отрицательный тест с намеренно
  неверной длиной на изменённой копии реестра, запрет mock/кода под тестом как
  oracle, явную маркировку реконструкции, отсутствие поддельных ссылок и
  структуру передачи; `InvalidDocumentTest` и
  `TestEvidenceReferenceTest` продолжают мутировать копии текущей матрицы на
  пропуск строки/возможности, неверную/обманную ссылку, необоснованное
  исключение и отсутствие доказательства. Знаменатель Desktop/CLI проверяется
  отдельным `model_parity_surfaces.py --check` и остаётся 3403/3403.

## Итог A6.1 после #471: сведение #465–#470

База интеграции — `CONTRACT_SHA f88cc080e1807a891b0cffd1379e66639417b695`
(ветка `codex/android-465-a61-contract`, содержит #464
`a99bef6b27600aa73ad2cc84cb3f943760656cf9`). Ветка
`codex/android-471-a61-integration` собирает пять проверенных вершин обычными
merge-коммитами без force; история сохранена:

| Тикет | Проверенная вершина                        | Merge-коммит                               | PR   |
| ----- | ------------------------------------------ | ------------------------------------------ | ---- |
| #466  | `048efce322f9753332e9a739062a6c99e378caea` | `e48e8b0e19bd2415a928d186464f38bc98dcce5b` | #473 |
| #467  | `8e8aca1e0338a56a9201740b3003a420e0ff0f5f` | `9edd2eb01a9d0473f43e0a75bdee9b115428b6a2` | #477 |
| #468  | `fb8cd898f329bd97e301b02fe92c693ce17daeb0` | `994e26b6471222c5a58ba6422e6132e92a192427` | #475 |
| #469  | `8f611756c34bbccf35e342c474efddc60cc12c90` | `086ebb136a61fb1bfed163421845b6e7b96538e9` | #474 |
| #470  | `a653d74a1bb7ee0ae8b73d4571f065bac4ef07a5` | `e6279990c24f26b967b8b477415059906357a879` | #476 |

#471 уже включает #465, поэтому PR #472 повторно не применяется; модельные PR
остаются draft. Конфликты разрешены по смыслу: `android/src/modular/mod.rs` —
все пять `mod parity_*`; реестр фикстур — объединение append-only записей
(59 = 7 + 8 + 36 + 4 + 4); `parity_tests.rs` — обе записи
`SHARED_CATALOG_ADDITIONS` (A3951 и A3955), `baseline_expected_absent` сведён к
73 записям (40 serial + 1 caseSerial + 17 peer + 15 оставшихся gap-возможностей),
`open_entries` — к 15, а A3951/A3955 больше не входят в таблицу отсутствий;
Robolectric/UI-тесты и фильтры `build.gradle.kts` сохраняют обе стороны
(#467/#468/#469/#470), импорт `toWidgetState` из #470.
`android-parity-snapshots.json` пересобран штатным генератором
`A6_WRITE_SURFACE_FIXTURE=1`: 40 моделей, 1079 записей каталога против 1075 на
контракте (+3 A3951 и +1 A3955), тест
`all_forty_models_match_the_reference_snapshot_availability_and_publish_the_surface_fixture`
зелёный.

`validate_handoff` принял все пять handoff-файлов #466–#470 без ошибок; ровно
один раз применены 27 строк (`gap → verified`) и 19 capabilityGaps
(`gap → resolved`) с `test:`-доказательствами. Baseline-карта
[`model-parity-android-baseline.json`](model-parity-android-baseline.json) не
переписывалась.

| Показатель                      |           Baseline (#465) |                    Итог #471 |
| ------------------------------- | ------------------------: | ---------------------------: |
| Модельные коды                  |                        40 |                           40 |
| Строки                          |            194 (160 + 34) |               194 (160 + 34) |
| `verified`                      |                       167 |                      **194** |
| `gap` / `exception` / `unknown` |                27 / 0 / 0 |                **0 / 0 / 0** |
| `capabilityGaps`                | 82 = 63 resolved + 19 gap | **82 = 82 resolved + 0 gap** |
| capability-level `AEXC-001`     |                       123 |                          123 |
| `ownerDecisions`                |                    OD-001 |                       OD-001 |
| `blockingA0` / `blockingA6`     |                    0 / 46 |                    **0 / 0** |
| `--check` / `--check --strict`  |                     0 / 1 |                    **0 / 0** |
| Desktop/CLI surfaces            |                 3403/3403 |      3403/3403 (не менялись) |

Новых row-level исключений и owner decisions нет; `AEXC-001` (privacy, `OD-001`)
остаётся единственным исключением. Реестр фикстур
[`model-parity-android-fixtures.json`](model-parity-android-fixtures.json) — 59
записей (21 `legacy_reference`, 38 `reconstruction`): A3028 4, A3029 3,
A3909 8, A3931 18, A3935 18, A3951 4, A3955 4. Шестнадцать записей (A3909 8,
A3951 4, A3955 4) ссылаются через `state.bytesReference` на закоммиченные
бинарные state-oracle; их `lengthBytes` (36/84/155) совпадает с длиной
декодированного тела, а полные кадры (46/94/165) учитываются отдельно.

| Тикет | Модели       | Строки |                                                       CapabilityGaps |     Фикстуры | Доказательства                                                                                                                                                                                                                                                                                                                                                                                                              |
| ----- | ------------ | -----: | -------------------------------------------------------------------: | -----------: | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| #466  | A3028, A3029 |  4 + 4 |                                               1 + 1 (`autoPowerOff`) |    4 + 3 = 7 | `parity_a3028_a3029_tests.rs`, `ModularA3028A3029AutoPowerOffTest.kt`, `ModularA3028A3029RobolectricTest.kt`; 67-байтный masked legacy-пример A3028, реконструкция A3029, отрицательные 60/70-байтные варианты, `01 86` и свежий `01 01`                                                                                                                                                                                    |
| #467  | A3909        | 3 read |                                               1 (`batteryLevelLeft`) |            8 | `parity_a3909_tests.rs`, `ModularA3909BatteryTest.kt`, `a3909_battery.rs`, Robolectric-поверхности; исходный disconnected capture с левым `0xFF`, реконструкции обоих/только правого/только левого/отсутствия, переходы без устаревших значений; write-строка уже была verified; `separate_identity_family.rs` — late ACK `02 81` не подтверждает следующую запись, live deadline и сброс ambiguity новым сеансом/reconnect |
| #468  | A3931, A3935 |  4 + 4 |                                                        6 + 6 (жесты) | 18 + 18 = 36 | `parity_a3931_a3935_tests.rs`, `A3931A3935GesturesEndToEndTest.kt`, `a3931_family.rs`; исходный disabled snapshot, enabled/mixed реконструкции, `04 81 → 04 83`, TWS-половина, потерянное подтверждение                                                                                                                                                                                                                     |
| #469  | A3951        |      4 | 3 (`noiseCancelingMode`, `transparencyMode`, `customNoiseCanceling`) |            4 | `parity_a3951_tests.rs`, `ModularA3951SubmodesTest.kt`, `ModularA3951SubmodesRobolectricTest.kt`, `a3951_submodes.rs` (models/session), CLI-тесты; `06 81` по свежему снимку, ANC Transport/Outdoor/Indoor/Custom 0–10, FullyTransparent/VocalMode, `0xFF`, сохранение EQ и соседей                                                                                                                                         |
| #470  | A3955        |      4 |                                            1 (`immersiveExperience`) |            4 | `parity_a3955_tests.rs`, `ModularA3955ImmersiveTest.kt`, `A3955ImmersiveExperienceEndToEndTest.kt`, `ack_ambiguity.rs`, `a3955_interruption.rs`, `ModularSettingsWriterTest.kt`; `Setting::ActionSelect`, `12 81` тела 0/1/2, ACK→`Accepted`, потеря ACK/EOF→сессия `Unconfirmed`→Android `ConfirmationInterrupted`, поздний ACK→`AcknowledgementAmbiguous` до кадра, неизвестное текущее значение на всех поверхностях     |

`EXC-011` (Desktop/CLI exception для трёх A3951 sub-mode) после #469 технически
устарел: общая сессионная команда появилась, а общий каталог публикует эти три
настройки и в CLI/desktop-pilot (это видно по обновлённым CLI-тестам #469).
Матрицы Desktop/CLI и `docs/model-parity-surfaces.json` в #471 не менялись,
Desktop-приёмка не объявляется; вопрос о снятии `EXC-011` остаётся владельцу
Desktop/CLI. Android-гейт на это не опирается.

Подробный отчёт A6.1 (base/head, конфликты, тесты, CI, AVD/ABI/API, ограничения,
регрессии S2–S4, #276) — в
[`docs/evidence/431-android-parity.md`](evidence/431-android-parity.md).

## Исправления по независимому ревью Codex

Ревью Codex PR #478 нашло P1 (неоднозначность пустого ACK A3955/A3909), P2 (EOF
после отправленной записи должен быть typed Unconfirmed), P2 (не хватало e2e
через реальные сгенерированные Kotlin/UniFFI-привязки) и P3 (длины и
маскирование A3955-фикстур, валидатор длин, документация). Исправления сведены
из проверенных вершин A/B/C в проверенную функциональную интеграционную
ревизию `c11adfc7f95e07e41dbba5d750825241531a2194`; A1-доработка области EOF
выполнена в `16430c9538490deeea59b005e3155107e89755ae` (RED-тесты —
`347b7a0c9`) на ветке `codex/android-471-a61-integration`; последующие
test/docs-only коммиты проверяются PR CI на финальном head (self-referential
SHA не заявляется).
Счётчики матрицы не менялись: **40 моделей, 194 verified, 1131 возможность,
0 gap, 82 resolved capabilityGaps, 123 AEXC-001, OD-001**; `--check`,
`--check --strict` и `model_parity_surfaces.py --check` (3403/3403) зелёные.

- **P1 — ACK ambiguity.** Причина: пустой ACK не содержит request id, поэтому
  поздний ACK таймаутнувшей ACK-only записи `12 81` (A3955
  `immersiveExperience`) или `02 81` (A3909 custom EQ/custom preset selection)
  мог подтвердить следующую запись с тем же opcode. Исправление: connection-scoped
  `ambiguous_ack_commands` в `SessionMachine`; совпадающий ACK игнорируется для
  неоднозначного opcode, а следующая ACK-only запись с ним после fresh pre-read
  отклоняется `CommandError::AcknowledgementAmbiguous` до отправки кадра.
  `Input::Opened` (новый сеанс или internal reconnect) очищает набор; live A3909
  EQ ждёт собственный deadline, factory preset читает read-back, несвязанные
  opcode работают. Android получает отдельный
  `ModularCommandFailure::AcknowledgementAmbiguous` /
  `ModularPilotCommandFailure.AcknowledgementAmbiguous` с сообщением «Not
  sent… Reconnect…» (EN/RU), не generic unconfirmed и без retry.
  Тесты: `ack_ambiguity.rs` (7), 6 A3909-тестов в
  `separate_identity_family.rs` (1 новый
  `a_late_a3909_custom_preset_selection_ack_does_not_confirm_the_next_curve`,
  5 существующих остаются зелёными), bridge/Kotlin mapping и Robolectric
  сообщение, Kotlin e2e lost-ACK сценарий. RED на базе:
  `a_late_p40i_ack_does_not_confirm_the_next_different_action` получал
  `Ok(Accepted)` вместо `AcknowledgementAmbiguous` (`p1-red.txt`); GREEN:
  `ack_ambiguity` 7/7, `a3947_a3955` 46/46, A3909 `separate_identity_family`
  12/12, полный `openscl4-session` 872 passed.
- **P2 / A1 — EOF и границы Unconfirmed.** Причина: для A3955 Immersive
  Experience уже отправленный `12 81` при EOF до ACK возвращал голый
  `Disconnected`. Исправление: явная операционная политика
  `ActiveWrite::link_loss_keeps_unconfirmed` (только A3955 Immersive Experience
  после возможной передачи) даёт `CommandError::Unconfirmed(failure)` с точными
  stage/cause; `command_error_for` сохраняет исходный `Disconnected` для всех
  прочих операций, а `interrupted_commands` при internal recovery сохраняет
  typed error только для частичного preset и A3955 Immersive. Peer, auxiliary,
  live EQ, read-back, D1301, A3951, A3954, A3909, power off, составные и
  очередные неотправленные команды сохраняют исходный контракт; EOF до отправки
  остаётся `Disconnected`, ACK до EOF — `Accepted`, автоповтора нет. Android
  отображает A3955 `Unconfirmed` в `ModularCommandFailure::ConfirmationInterrupted`
  с точным cause. A1 RED: `a1-red-core.txt`/`a1-red-other.txt`; GREEN: полный
  `openscl4-session` 888 passed, `parity_a3955_tests` 10 passed, Android catalog
  71 passed, CLI/Desktop regression-тесты PASS. Тесты A3955: `a3955_interruption.rs`
  (8), три RFCOMM-теста `parity_a3955_tests.rs`, late-ACK/Kotlin e2e. Тесты A1:
  `a3951_submodes.rs::a3951_link_loss_before_the_fresh_read_back_is_disconnected`,
  `reconnect.rs` (включая `a_completed_mode_write_stays_applied_when_the_link_later_fails`),
  A3909 custom/live EOF в `separate_identity_family.rs`, peer pre/post в
  `a3062_parity.rs`, power-off EOF в `a3116.rs`, machine peer/aux и internal
  recovery, а также восстановленные ожидания CLI/Desktop/catalog-тестов.
- **P2 — Kotlin/UniFFI e2e.** Новый
  `A3955ImmersiveExperienceEndToEndTest.kt` (5 тестов) проходит
  `ModularSessionService.openReal` и сгенерированные привязки со скриптованным
  platform RFCOMM-connector из закоммиченных masked frame/literal: ActionSelect
  без значения, `12 81` тела 00/01/02 и `Accepted`, invalid value до кадра,
  потерянный ACK → `ConfirmationInterrupted(Timeout Receive)`, поздний ACK →
  `AcknowledgementAmbiguous` без повторной отправки, EOF после отправки →
  `ConfirmationInterrupted(Transport Receive Disconnected)` и reconnect,
  проекции widget/notification без вымышленного значения, A3947 без действия.
  GREEN C (Gradle x86_64Debug): E2E **5/5**, `ModularPilotMappingTest`
  **13/13**, `features.modular.*` **185/185**, Robolectric **17/17**, cargo
  `openscq30-android` **217/217**; UniFFI bindgen/ktlint/fmt PASS. Это
  виртуальный скриптованный RFCOMM-тест, не hardware и не эмулятор.
- **P3 — фикстуры, валидатор, docs.** Четыре A3955-записи исправлены на
  `lengthBytes: 155` (тело) с `bytesReference: core/data/a3955-pilot-state.bin`
  и явным различением 165-байтного полного кадра, 1-байтного тела `12 81` и
  11-байтного полного outbound-кадра; происхождение/маскирование описывают
  legacy-источник, ревизию `1791f151…`, firmware `01.61` и замену serial на
  синтетический. Восемь A3909-записей получили `bytesReference`; A3028/A3029
  masking уточнён. Все 59 записей (21 `legacy_reference`, 38 `reconstruction`)
  проверены; `state.bytesReference` валидируется как полный `01 01` кадр
  (header, command, frame length, checksum) и должен давать ровно
  `state.lengthBytes`; negative-тест на копии реестра с A3955 165 вместо 155 и
  другими неверными длинами падает. Оракулы не изменялись.
- **Границы и не исправленное.** ResetButtons (`04 82`) и PowerOff (`01 85`,
  A3116) имеют аналогичный риск пустого ACK (поздний ACK может быть принят
  следующей такой же командой), но `leaves_ambiguous_ack` на них намеренно не
  расширялся; нужно отдельное решение/тесты. Слабая OR-проверка A3028/A3029
  (`Disconnected | ConfirmationInterrupted` в
  `parity_a3028_a3029_tests.rs`) не усиливалась. Физической приёмки, hardware
  capture или эмулятора в этой части нет; проверенная функциональная ревизия с
  A1-доработкой — `16430c9538490deeea59b005e3155107e89755ae`, последующие
  test/docs-only коммиты проверяются PR CI на финальном head.

Полные причины, исправления, RED/GREEN-результаты, списки тестов и ограничения —
в [`docs/evidence/431-android-parity.md`](evidence/431-android-parity.md#исправления-по-независимому-ревью-codex).

[demo-check]: https://github.com/SckraT/OpenSCL4/blob/ce7b9725052a5eb54859ada28749911bbc4c8944/lib/tests/android_parity_demo_catalog.rs
