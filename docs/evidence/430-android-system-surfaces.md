# #430 — системные поверхности закрытого режима: отчёт самопроверки

Тикет: [#430](https://github.com/SckraT/OpenSCL4/issues/430), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261).

- Worktree: `D:\OpenSCL4-wt\android-430-system`, ветка `codex/android-430-system`.
- База: `44af175d5a7e949e0a25d591267428d82421f4b7` (`codex/android-424-screen`, PR #455);
  целевая ветка PR — `codex/android-424-screen`. Legacy-путь по умолчанию, `master` и
  Desktop/CLI-матрица не менялись.
- Эмулятор: `Pixel_8_Pro` x86_64, API 37, AVD; слот получен после первого JVM-прогона.
  `connectedX86_64DebugAndroidTest` выполнен, к существующим 41 тесту добавлены 8
  инструментальных тестов #430 (`ModularSystemSurfacesInstrumentedTest`).

## Что изменено

- **Один снимок службы.** `ModularPilotSurface.Ready`/`Reconnecting` несут `revision` и `catalog`
  той же подтверждённой ревизии; `ModularPilotSurfaceRevision` несёт `viewRevision`;
  `ModularLdacTileState` — `viewRevision`. Compose (через `DeviceService.modularPilotState`),
  уведомление, виджет и плитка читают один `AutoConnectCoordinator.pilotState`.
- **Уведомление.** Вынесен общий `ModularDeviceNotification`: закрытый режим строит им
  foreground-уведомление `DeviceService`, а `AndroidModularPilotSurfaceSink` публикует его же на
  каждой ревизии. В closed mode legacy `NotificationBuilder.sendNotification()` больше не пишет
  (единый издатель, один id и канал; название канала — общий ресурс
  `modular_pilot_notification_channel`). `DeviceService.onStartCommand` после
  `startForeground` вызывает `ModularPilotSurfacePresenter.refresh()`, который без новой
  подписки перепубликует текущую ревизию с настроенными слотами. Уведомление показывает
  подтверждённые режим/LDAC, избранные настройки из `ModularSnapshot.catalog` (включая заряд
  `batteryLevel*`, если он в слоте) и кнопки быстрых пресетов из сохранённых слотов модели.
  Кнопка пресета есть только на свежей записываемой `Ready`-ревизии и только для существующего
  пресета; слот, удалённый из пресетов, отбрасывается с сохранением индексов остальных. Если
  библиотеку пресетов прочитать нельзя (имена неизвестны), кнопки пресетов не показываются.
- **Типизированные действия.** `ModularPilotActionRequest` получил `viewRevision`, `settingId`,
  `value`, `presetModel`, `presetName` и отдельные `QUICK_PRESET`/`SET_SETTING`; у каждого
  адресного действия свой `identityKey` (уникальный data URI PendingIntent). `ModularPilotActionHandler`
  отклоняет запрос с устаревшей `sequence`, `viewRevision` или с чужим поколением сессии, а
  `ModularDeviceService.writeSetting` повторно проверяет токен сессии и ревизию до кадра.
  Быстрый пресет передаёт `expectedRevision` и токен в `ModularDeviceService.applyStoredQuickPreset`
  → Rust `apply_stored_quick_preset(session_token, revision, ...)`: под write-lock до чтения store
  и до любого кадра проверяются `StaleSession`/`StaleRevision`, отказ приходит типизированным
  `Rejected` с `omitted_fields=0`. `ModularPilotActionReceiver` применяет быстрый пресет и запись
  настройки виджета, ловит типизированные отказы/ошибки и показывает существующий toast. Явный
  Disconnect проходит через `disconnectSurfaceSession`: `AutoConnectCoordinator.disconnectSession`
  возвращает `DisconnectOutcome` (`DISCONNECTED`/`STALE_REVISION`/`STALE_SESSION`, проверки
  ревизии и поколения сессии до закрытия), и только `DISCONNECTED` останавливает closed-mode
  `DeviceService` (broadcast `ACTION_DISCONNECT` + `stopService`). `DeviceService` при
  `ACTION_DISCONNECT` публикует `isRunning=false` до `stopSelf()`, поэтому
  `OpenSCQ30RootViewModel` отпускает binding только по фактической остановке службы, а не по
  `Closed`-ревизии: штатный переход closed→legacy на живом сервисе (`switchToLegacy`) освобождает
  modular-сессию и подключает legacy на той же службе, оставляя UI привязанным. Устаревший
  Disconnect не закрывает новую сессию и не останавливает службу.
- **Виджет.** `SettingWidgetState.Modular` хранит `viewRevision` и `rows`. `modularWidgetRows`
  строит строки из каталога того же снимка по сохранённым `settingIds` конкретного виджета
  (`settingIdsKey` с прежним legacy-ключом модели), применяет общие правила
  `settingsPresentation`/доступности, скрывает зависимые строки и показывает read-only причину.
  `entry.kind` учитывается: `INFORMATION` всегда становится `WidgetSetting.Information`
  (значение без контроля), недоступный/read-only `ACTION` — `Blocked`, редактируемыми могут быть
  только доступные `CONTROL`/`ACTION` на записываемом `Ready`. В `Ready` контрольные строки
  редактируемы, у read-only/незаписываемого снимка — только read-only значение; `Reconnecting`
  показывает строки каталога последнего подтверждённого снимка как read-only (без контролов) до
  свежего `Ready`. `SettingWidget.updateState` обновляет строки, читая `settingIds` каждого
  `glanceId`; запись идёт через `ModularPilotActionReceiver.settingIntent` с `sequence`, токеном
  и `viewRevision`. `SettingWidgetConfigurationActivity` при владении modular-поверхностями берёт
  список настроек из `ModularSnapshot.catalog` (`widgetConfigurationSource`), сохраняя прежний
  ключ слотов и legacy-ветку, когда поверхности принадлежат legacy-службе.
- **Плитка LDAC.** Клик пишет `ldac` через `ModularDeviceService.writeSetting` с токеном и
  `viewRevision` снимка (раньше — `setLdac` только с токеном); при `Reconnecting`/read-only
  плитка остаётся незаписываемой. Показанная причина недоступности сохранена.
- **Приватность представлений.** `ModularPilotSurface.Ready`/`Reconnecting.toString()` печатает
  только число записей каталога, а не значения; JSON виджета, строки и уведомление строятся только
  из выбранных id и слотов. JVM-тест подаёт в каталог MAC, серийник и имя источника и проверяет их
  отсутствие в JSON/представлениях; на эмуляторе использованы адрес сохранённого устройства и
  серийник demo.
- **Матрица/документация.** Обновлены причины `gap` у 80 модельных строк
  `read-settings-notification`/`read-settings-widget` и 11 прикладных строк, тикетированных
  `#430` (тикет остаётся `#431` — построчная приёмка A6); для `ldac-tile.write` ссылка на
  evidence обновлена с `setLdac` на `writeSetting`. Статусы/`verified`/`capabilityGaps`/
  исключения не менялись; A0 зелёный, A6 strict по-прежнему 281 блокирующий элемент
  (194 row gap + 87 open capabilityGap).

## Эмуляторный прогон (#430) — после P2 unbind-фикса

Прогон выполнен после P2-исправления unbind и добавления instrumentation-теста живого перехода
closed→legacy; `ModularSystemSurfacesInstrumentedTest` содержит 8 тестов. Предыдущие исправления
первого ревью (типизированный Disconnect, ревизия пресета, Reconnecting-строки виджета,
Robolectric-гейты) входят в тот же прогон.

Команда: `.\gradlew.bat :app:connectedX86_64DebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000`
на `Pixel_8_Pro(AVD) - 17` (x86_64, API 37), Hilt-приложение теста. До новых тестов на том же AVD
прошёл исходный набор: **41/41**. После добавления `ModularSystemSurfacesInstrumentedTest` полный
прогон: **49/49** (41 прежний + 8 новых), 0 failures/errors/skipped. Новый closed→legacy тест
отдельно — 1/1 (10.05s), затем полный 49/49. Эмулятор остановлен после прогона.

`ModularSystemSurfacesInstrumentedTest` использует реальный `DeviceService`/`ModularDeviceService`
закрытого режима и виртуальный A3954. Hilt-тестовое приложение не выполняет
`OpenSCQ30Application.onCreate`, поэтому presenter поверхностей запускается тестом явно
(`ensureStarted()`), как это делает production-приложение при старте процесса.

1. `closedModeForegroundNotificationUsesTheSharedSnapshotAndOnePublisher` — реальный closed-mode
   `DeviceService` в foreground: активно ровно одно device-уведомление с id 1 на канале
   `DeviceService.NOTIFICATION_CHANNEL_ID`; заголовок — модульный `Connected to A3954`, не legacy
   `Awaiting Connection`; текст содержит подтверждённые Mode/LDAC; MAC/серийник отсутствуют.
   После подтверждённой записи режима через `ModularSettingsWriter` то же единственное
   уведомление показывает новую ревизию, второго уведомления не появляется.
2. `notificationRendersConfiguredFeaturedSettingsFromTheSameCatalog` — в реальный Room
   `FeaturedSettingSlotDao` пишется слот `batteryLevelLeft` для `SoundcoreA3954`; уведомление
   содержит локализованную строку `setting_id_with_value` с подтверждённым зарядом из каталога
   того же снимка. Слот удаляется в `finally`.
3. `notificationActionsRequireTheCurrentSequenceAndViewRevisionAndDisconnectStopsTheService` —
   берётся фактический `PendingIntent` действия Disconnect активного уведомления.
    - после подтверждённой записи режима (новая `sequence`) старый `PendingIntent` отправляется
      через `PendingIntent.send()`: сессия жива, сервис работает, состояние `Ready`
      (устаревшая sequence отклонена);
    - `disconnectIntent` с текущей sequence, но `viewRevision - 1`: отклонён;
    - с текущими sequence/viewRevision, но чужим поколением сессии: отклонён (новый token-check);
    - свежий Disconnect текущего уведомления: сессия закрывается, `DeviceService.isRunning=false`,
      состояние `Closed`, уведомление удаляется;
    - обычный повторный выбор сохранённого устройства (`viewModel.selectDevice(savedAddress)`)
      снова поднимает foreground-сервис, открывает новую сессию с новым токеном и одной новой
      подпиской, уведомление появляется снова.
      UI-нажатие в шторке не эмулировалось: путь проверен через реальный PendingIntent
      уведомления → manifest receiver → handler → coordinator/service.
4. `glanceWidgetReadsTheSharedCatalogAndWritesWithTheSessionRevision` — синтетический
   `AppWidgetId(430430)` в реальном Glance DataStore: предварительно записывается
   `settingIdsKey("SoundcoreA3954") = {ambientSoundMode, ldac, batteryLevelLeft}`, затем
   вызывается реальный `SettingWidget.updateState(context, glanceId, surface, revision)`.
   Сохранённый `SettingWidgetState.Modular` несёт `sequence`, `viewRevision`, поколение токена и
   строки из `ModularSnapshot.catalog` (Editable с подтверждённым значением). Проверены
   `widgetConfigurationSource` (ключ модели и категории содержат эти настройки) и запись:
   отправляется реальный `ModularPilotActionReceiver.settingIntent` для `ambientSoundMode=Normal`;
   сессия подтверждает новую ревизию, повторный `updateState` показывает `Normal` в строке.
   Это не launcher-размещённый виджет и не проверка RemoteViews/UI конфигуратора.
5. `ldacTileStateAndWriteUseTheSessionRevisionAndRefuseStaleSnapshots` — реальный
   `ModularPilotTile.state` после Ready: `enabled`, `writable`, `viewRevision`, токен совпадают со
   снимком; запись `ldac` через `ModularDeviceService.writeSetting(settingId, value,
expectedRevision, expectedSession)` (тот же вызов, который делает `LdacTileService.onClick`)
   подтверждается и меняет состояние плитки; запись со старой ревизией даёт
   `Rejected(STALE_REVISION)` и не меняет состояние; возврат исходного значения выполнен.
   UI плитки в шторке и binding `TileService` не нажимались.
6. `reconnectingAndReadOnlyProjectionsKeepTheLastValuesWithoutAWrite` — синтетическая проекция
   `Reconnecting` (последний подтверждённый снимок + typed failure) и `ReadOnly` подаётся через
   реальный `ModularPilotSurfacePresenter`/Android sink: уведомление становится
   `Reconnecting to A3954` с причиной, плитка сохраняет последнее значение, но
   `writable=false` с новым `viewRevision`; read-only снимок оставляет значение без записи;
   `refresh()` возвращает реальное подтверждённое состояние. Это проверка Android-поверхностей
   для таких состояний, а не реальный обрыв RFCOMM.
7. `closedModeSessionSurvivesBackgroundAndActivityRecreationWithOneNotification` — Activity
   переводится в `CREATED` на 500 мс: сервис жив, сессия открыта, подписка не добавлена,
   уведомление остаётся; после `RESUMED` токен/sequence/подписка прежние; после
   `scenario.recreate()` — тот же токен/sequence/подписка и одно уведомление.

8. `closedToLegacyHandoverKeepsTheLiveServiceBoundAndShowsTheLegacyConnection` — живой переход
   closed→legacy на том же `DeviceService`: подключён demo A3954 в closed mode, затем
   `preferences.modularSession=false`, через session API добавлен второй demo A3062, и
   `viewModel.selectDevice(secondAddress)` вызывает реальный
   `DeviceServiceConnections.switchToLegacy` (освобождение modular-сессии, затем `legacy.connect`).
   Проверено: `connectionStatusFlow` = `Connected(secondAddress)`, `modularScreenState=null`,
   `deviceSettingsManager != null`, `DeviceService.isRunning=true`, `modularDeviceService.isOpen=false`;
   второй demo удалён в `finally`, сервис остановлен в `@After`.

После P2-фикса полный `connectedX86_64DebugAndroidTest` на текущем head прошёл: **49/49**
(41 прежний + 8 новых), 0 failures/errors/skipped, 2m55s; эмулятор остановлен после прогона. В
усиленных тестах проверены: ожидание записи `ignored a stale pilot action:
STALE_REVISION`/`STALE_SESSION` в logcat вместо `Thread.sleep`; канал уведомления, один активный
элемент на канале и `postTime` обновления; реальный адрес сохранённого устройства и demo-серийник
в privacy-проверках UI/JSON; типизированные `DisconnectOutcome` (`STALE_REVISION`/`STALE_SESSION`
не закрывают сессию и не останавливают службу, свежий Disconnect — `DISCONNECTED`); read-only
строки виджета в `Reconnecting` (без `Editable`) и отказ записи по синтетической ревизии;
отсутствие кнопок пресетов в `Reconnecting`; живой closed→legacy handover на той же службе с
`legacy.connect`, без unbind (тест 8).

## JVM-доказательства по критериям

- **Одна подписка, один подтверждённый снимок, запуск из фона.**
  `ModularSystemSurfacesTest.anOsEventOpensTheSessionAndEverySurfaceWithoutAScreen` — без экрана
  системное событие с `closedMode=true` открывает demo-сессию; `subscribeCount == 1`,
  `ModularDeviceService.subscriptionCount == 1`; наблюдатель `coordinator.pilotState` и sink
  получают одну sequence/viewRevision. `refreshRedeliversTheCurrentRevisionWithoutANewSubscription`
  и `refreshLeavesAnInactiveSurfaceAlone` — перепубликация после перестройки
  foreground-уведомления без новой сессии/подписки. `ModularPilotSurfaceTest` — порядок
  sequence, отбрасывание запаздывающей ревизии, retry sink, reset stale-состояния.
- **Заряд, пресет, LDAC, устаревшие кнопки.** `aNewConfirmedRevisionUpdatesTheConfiguredBatteryRow`,
  `quickPresetButtonsNeedAFreshWritableRevisionAndAnExistingPreset`,
  `anOlderViewRevisionActionNeverReachesTheNewerRevision`,
  `anActionOfAnotherSessionGenerationNeverRuns`,
  `theNewActionIntentsAreIncompleteWithoutTheirTargetAndRevision`,
  `theWidgetStateKeepsTheSessionRevisionAndRowsWithoutAnIdentifier`,
  `aReadOnlySurfaceKeepsConfiguredValuesWithoutAControl`,
  `configuredWidgetRowsUseTheSharedCatalogAvailabilityAndPresentation`,
  `theTileKeepsTheLastConfirmedValueButNotTheWriteDuringRecovery`,
  `aStaleDisconnectNeverStopsTheServiceAndAFreshOneStopsTheSession`,
  `aStoredPresetWhoseRevisionMovedOnSendsNoFrame`,
  `aRecoveringWidgetShowsReadOnlyRowsFromTheLastConfirmedCatalog`,
  `privacyProjectionDoesNotCarryUnselectedSensitiveCatalogValues`; `ModularPilotActionTest`.
  Переход closed→legacy на живом сервисе —
  `OpenSCQ30RootViewModelTest.aClosedToLegacyHandoverKeepsTheBoundServiceAndShowsTheLegacyConnection`
  (closed active, `modularSession=false`, `Closed` + `wasExplicitlyDisconnected=true`, затем
  legacy Connecting/Connected: binding не снимается, UI видит legacy settings manager, сервис не
  останавливается); явная остановка службы —
  `aServiceStopStillUnbindsTheClosedModeScreen` (`isRunning=false` освобождает binding).
  Явное отключение/повтор orchestration — существующие
  `DeviceServiceConnectionsTest.explicitDisconnectReleasesTheModularSessionSubscriptionQueueAndSocket`,
  `AutoConnectCoordinatorRecoveryTest`, `ModularPilotSessionReplacementTest`,
  `AutoConnectCoordinatorTargetTest`; на эмуляторе путь действия проверен выше.
- **Восстановление/окно/автозапуск/разрешения.** Запись открывается только на свежем `Ready`:
  `ModularPilotSurface.toSurface()`, `ModularPilotTile` (`writable=false` в `Reconnecting`),
  `SettingWidget.updateState` (строки для `Ready` и read-only `Reconnecting`), `LdacTileService` (`!writable` не
  пишет). Существующие `AutoConnectCoordinatorRecoveryTest`, `AutoConnectCoordinatorTargetTest`,
  `AutoConnectSystemEventRoutingTest`, `AutoConnectReconcilerTest`,
  `BluetoothConnectionReceiverTest`, `AutoConnectStartTest` (включая отсутствие
  POST_NOTIFICATIONS), `DeviceServiceConnectionsTest` не менялись. Stale modular-состояние
  виджета сбрасывается при старте процесса
  (`thePresenterClearsStaleModularSurfacesBeforeTheFirstRevision`), действие старого процесса
  отклоняется по `processId`.
- **Приватность / слоты / матрица.** `privacyProjectionDoesNotCarryUnselectedSensitiveCatalogValues`,
  новые и существующие тесты
  (`theProjectionNeverCarriesADeviceIdentifier`, `theTypedFailureJournalCarriesNoDeviceIdentifier`,
  `anUnknownModelFallsBackWithoutAnIdentifier`, `theWidgetStateKeeps…`) подтверждают отсутствие
  MAC/SN/имени источника в проекции и JSON виджета; `settingIdsKey` и слоты не переименованы.
  На эмуляторе отсутствие MAC/SN в заголовке/тексте уведомления и состоянии виджета проверено в
  тестах 1–2.

## Robolectric (host JVM)

`ClosedModeSystemSurfacesRobolectricTest` (SDK 33, plain `Application` без Hilt/UniFFI: native
sandbox-load в `OpenSCQ30Application` не нужен) — 5 тестов:

- `theClosedModeNotificationBuildsOnTheDeviceChannelFromTheSharedSurface` — реальный
  `ModularDeviceNotification` строит и публикует уведомление с id 1 на канале DeviceService с
  общим названием канала, Mode/LDAC и удаляет его на Inactive; Suppressed ничего не публикует;
- `theNotificationPermissionGateAppliesToBootAndPackageReplacedStarts` и
  `noBootOrUpdateStartWithoutNotificationPermissionOrAutoconnect` — `handleAutoStart` (общая
  логика `AutoStartReceiver`) для `BOOT_COMPLETED`/`MY_PACKAGE_REPLACED` стартует
  `AutoConnectService` только при autoConnect и POST_NOTIFICATIONS, не стартует без разрешения
  или при выключенном autoConnect и игнорирует посторонний action;
- `turningOffAutoconnectWithoutNotificationPermissionIsTheForegroundRecovery` — отзыв
  POST_NOTIFICATIONS выключает autoConnect при входе в приложение (существующий recovery-путь);
- `missingBluetoothConnectPermissionRefusesARealTargetWithoutSimulatorFallback` — без
  BLUETOOTH_CONNECT реальный `AndroidRfcommServiceDiscovery` возвращает `PermissionDenied`, а
  `ModularTargetResolver` — типизированный `Failed(Transport(CONNECT, ACCESS_DENIED))` без
  demo-подмены.

Это Robolectric, а не устройство: реальный перезапуск процесса/системы, фактическая доставка
BOOT_COMPLETED/MY_PACKAGE_REPLACED и отзыв разрешений на лету остаются ручными/#276.

## Проверки

| Команда                                                                                                     | Результат                                                                                                                 |
| ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                   | PASS                                                                                                                      |
| `cargo test --locked -p openscq30-android -p openscl4-profiles`                                             | PASS: 98 + 4                                                                                                              |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                     | PASS                                                                                                                      |
| `cargo test --locked -p openscl4-diagnostics`                                                               | PASS: 57                                                                                                                  |
| `cargo test --locked -p openscl4-protocol --test conformance`                                               | PASS: 1                                                                                                                   |
| `cargo clippy --locked -p openscq30-android -p openscq30-lib -p openscq30-cli --all-targets -- -D warnings` | PASS                                                                                                                      |
| `python -m unittest discover -s scripts/tests`                                                              | PASS: 219                                                                                                                 |
| `python scripts/model_parity_surfaces.py --check`                                                           | PASS (green)                                                                                                              |
| `python scripts/model_parity_android.py --check`                                                            | PASS (A0 green, 281 blocking for A6)                                                                                      |
| `python scripts/model_parity_android.py --check --strict`                                                   | ожидаемо FAIL: 194 row gap + 87 capabilityGap                                                                             |
| ktlint 1.8.0 по изменённым Kotlin-файлам                                                                    | PASS                                                                                                                      |
| Prettier 3.9.10 по изменённым Markdown                                                                      | PASS                                                                                                                      |
| `:app:generate-uniffi-bindings-debug-x86_64`                                                                | PASS (сигнатура `apply_stored_quick_preset` изменена, Kotlin bindings перегенерированы)                                   |
| `:buildSrc:test :app:testX86_64DebugUnitTest`                                                               | PASS: 586 JVM (21 новый: 19 в `ModularSystemSurfacesTest` + 2 в `OpenSCQ30RootViewModelTest`) + 6 Robolectric; buildSrc 4 |
| `:app:assembleX86_64Debug` / `:app:compileX86_64DebugAndroidTestKotlin`                                     | PASS                                                                                                                      |
| `:app:connectedX86_64DebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000`   | PASS после P2-фикса: 49/49 (41 прежний + 8 новых), 2m55s, `Pixel_8_Pro` x86_64 API 37                                     |

## Ограничения и что остаётся ручным/непроверяемым на эмуляторе

- Реальный RFCOMM, потеря связи при активном ACL, 30-секундное окно восстановления и запись после
  свежей синхронизации на устройстве — только #276; на эмуляторе Reconnecting/ReadOnly проверены
  через реальный presenter/sink с синтетической проекцией, без реального транспорта.
- `BOOT_COMPLETED`/`MY_PACKAGE_REPLACED`, гейты POST_NOTIFICATIONS и отсутствие
  BLUETOOTH_CONNECT проверены Robolectric-тестами выше; реальный перезапуск процесса/системы,
  системные broadcast на устройстве и отзыв разрешений на лету остаются ручными/#276. Сброс
  stale modular-состояния виджета при старте процесса покрыт JVM-тестом presenter.
- Нажатие кнопки в шторке уведомления через SystemUI и нажатие плитки LDAC в Quick Settings не
  автоматизированы: проверены реальные `PendingIntent` действия уведомления (через `send()`),
  `BroadcastReceiver`, `writeSetting` с токеном/ревизией и состояние `ModularPilotTile`. Сами
  `TileService.onClick`/`qsTile` и отрисовка RemoteViews launcher-ом не проверялись.
- Glance-виджет проверен через реальный `SettingWidget.updateState`/DataStore для синтетического
  `AppWidgetId`, без размещения на launcher и без UI-конфигуратора
  `SettingWidgetConfigurationActivity`; список настроек конфигуратора проверен через его pure
  источник `widgetConfigurationSource` на реальном снимке сессии.
- Кнопка быстрого пресета уведомления на эмуляторе не нажималась: её контракт и фильтрация слотов
  покрыты JVM-тестами; итоговая интеграция профилей и пресетов — #426/#431.
- В Hilt-тестах `HiltTestApplication` не выполняет `OpenSCQ30Application.onCreate`, поэтому
  `ModularPilotSurfacePresenter.ensureStarted()` вызван тестом; production-путь старта
  приложения не отличался от #424 и проверен чтением кода.
- Существующие тесты #422/#424 не переписывались; новые JVM-тесты — в
  `ModularSystemSurfacesTest.kt`, инструментальные — в `ModularSystemSurfacesInstrumentedTest.kt`.
- MAC, серийники, имена источников и байтовые представления в отчёт не включались.
