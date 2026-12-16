# #430 — системные поверхности закрытого режима: отчёт самопроверки

Тикет: [#430](https://github.com/SckraT/OpenSCL4/issues/430), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261).

- Worktree: `D:\OpenSCL4-wt\android-430-system`, ветка `codex/android-430-system`.
- База: `44af175d5a7e949e0a25d591267428d82421f4b7` (`codex/android-424-screen`, PR #455);
  целевая ветка PR — `codex/android-424-screen`. Legacy-путь по умолчанию, `master` и
  Desktop/CLI-матрица не менялись.
- Эмулятор в этом прогоне не запускался: слот эмулятора у координатора. Ниже явно разделены
  JVM-доказательства и сценарии, которые остаются для эмулятора/#276.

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
  пресета; слот, удалённый из пресетов, отбрасывается с сохранением индексов остальных.
- **Типизированные действия.** `ModularPilotActionRequest` получил `viewRevision`, `settingId`,
  `value`, `presetModel`, `presetName` и отдельные `QUICK_PRESET`/`SET_SETTING`; у каждого
  адресного действия свой `identityKey` (уникальный data URI PendingIntent). `ModularPilotActionHandler`
  отклоняет запрос с устаревшей `sequence` или `viewRevision`, а `ModularDeviceService.writeSetting`
  и `StoredQuickPresetLibrary.apply` повторно проверяют токен сессии и ревизию до кадра.
  `ModularPilotActionReceiver` применяет быстрый пресет и запись настройки виджета, ловит
  типизированные отказы/ошибки и показывает существующий toast, а явный Disconnect также
  останавливает closed-mode `DeviceService` (broadcast `ACTION_DISCONNECT` + `stopService`).
  `OpenSCQ30RootViewModel` отпускает binding, когда координатор явно опубликовал `Closed`, поэтому
  остановленный сервис доходит до `onDestroy`.
- **Виджет.** `SettingWidgetState.Modular` хранит `viewRevision` и `rows`. `modularWidgetRows`
  строит строки из каталога того же снимка по сохранённым `settingIds` конкретного виджета
  (`settingIdsKey` с прежним legacy-ключом модели), применяет общие правила
  `settingsPresentation`/доступности, скрывает зависимые строки и показывает read-only причину.
  В `Ready` они редактируемы, у read-only/незаписываемого снимка — только read-only значение, у
  `Reconnecting` строк нет (запись закрыта до свежего `Ready`). `SettingWidget.updateState`
  обновляет строки, читая `settingIds` каждого `glanceId`; запись идёт через
  `ModularPilotActionReceiver.settingIntent` с `sequence`, токеном и `viewRevision`.
  `SettingWidgetConfigurationActivity` при владении modular-поверхностями берёт список настроек
  из `ModularSnapshot.catalog` (`widgetConfigurationSource`), сохраняя прежний ключ слотов и
  legacy-ветку, когда поверхности принадлежат legacy-службе.
- **Плитка LDAC.** Клик пишет `ldac` через `ModularDeviceService.writeSetting` с токеном и
  `viewRevision` снимка (раньше — `setLdac` только с токеном); при `Reconnecting`/read-only
  плитка остаётся незаписываемой. Показанная причина недоступности сохранена.
- **Матрица/документация.** Обновлены причины `gap` у 80 модельных строк
  `read-settings-notification`/`read-settings-widget` и 11 прикладных строк, тикетированных
  `#430` (тикет остаётся `#431` — построчная приёмка A6); для `ldac-tile.write` ссылка на
  evidence обновлена с `setLdac` на `writeSetting`. Статусы/`verified`/`capabilityGaps`/
  исключения не менялись; A0 зелёный, A6 strict по-прежнему 281 блокирующий элемент
  (194 row gap + 87 open capabilityGap).

## Доказательства по критериям

### Одна подписка, один подтверждённый снимок, запуск из фона

- `ModularSystemSurfacesTest.anOsEventOpensTheSessionAndEverySurfaceWithoutAScreen` — без экрана
  (только application-scoped presenter и координатор) системное событие с `closedMode=true`
  открывает demo-сессию; `subscribeCount == 1`, `ModularDeviceService.subscriptionCount == 1`;
  наблюдатель Compose-пути (`coordinator.pilotState`) и sink получают одну `sequence`/
  `viewRevision`, `surface.revision` совпадает с ревизией снимка. Это JVM-доказательство
  фонового запуска на уровне оркестрации; реальный BOOT_COMPLETED/ACL-путь и Android-сервис
  требует эмулятора/#276 (см. ограничения).
- `ModularSystemSurfacesTest.refreshRedeliversTheCurrentRevisionWithoutANewSubscription` —
  `DeviceService` после перестройки foreground-уведомления перепубликует ту же ревизию без новой
  подписки/сессии; `refreshLeavesAnInactiveSurfaceAlone` не воскрешает уведомление закрытой
  сессии.
- `ModularPilotSurfaceTest` (существующие) — порядок sequence, отбрасывание запаздывающей
  ревизии, повтор после сбоя sink, один `resetStaleSurfaces` при старте процесса.
- Гонка издателей уведомления устранена в `DeviceService`: в closed mode `startForeground` и
  `sendNotification` используют `ModularDeviceNotification`, а legacy-ветка `sendNotification`
  выходит до `NotificationManager.notify`. `DeviceService` больше не создаёт собственное
  legacy-уведомление в closed mode.
- `ModularPilotActionTest` (существующие) — устаревшая sequence/другой процесс игнорируются,
  медленное действие ограничено бюджетом, у каждой ревизии свой identity.

### Заряд, быстрый пресет, LDAC, отключение/повтор, устаревшие кнопки

- `ModularSystemSurfacesTest.aNewConfirmedRevisionUpdatesTheConfiguredBatteryRow` — новая
  подтверждённая ревизия меняет заряд в строке виджета, взятой из `catalog`.
- `ModularSystemSurfacesTest.quickPresetButtonsNeedAFreshWritableRevisionAndAnExistingPreset` —
  кнопки пресетов есть только для свежего writable `Ready` и существующих пресетов; удалённый
  слот отбрасывается с сохранением индексов; `Reconnecting`/read-only — без записи.
- `ModularSystemSurfacesTest.anOlderViewRevisionActionNeverReachesTheNewerRevision` — пресет и
  запись настройки с устаревшей `viewRevision` отклоняются, с текущей — доходят до callback.
- `ModularSystemSurfacesTest.theNewActionIntentsAreIncompleteWithoutTheirTargetAndRevision` —
  контракт extras: без цели/ревизии запрос не строится; уникальные identity для разных
  пресетов/настроек/значений.
- `ModularSystemSurfacesTest.theWidgetStateKeepsTheSessionRevisionAndRowsWithoutAnIdentifier` —
  состояние виджета хранит `viewRevision`/`rows`, проходит JSON-цикл, не содержит MAC/SN.
- `ModularSystemSurfacesTest.aReadOnlySurfaceKeepsConfiguredValuesWithoutAControl` — read-only
  снимок не даёт контроля записи; `configuredWidgetRowsUseTheSharedCatalogAvailabilityAndPresentation`
  — скрытие зависимой строки, read-only причина и blocked-причина из каталога.
- `ModularSystemSurfacesTest.theTileKeepsTheLastConfirmedValueButNotTheWriteDuringRecovery` —
  плитка сохраняет последнее значение, но `writable=false` и несёт `viewRevision`; запись
  привязана к ревизии (`writeSetting`). `ModularPilotSurfaceTest.aReadyRevisionMapsTheSameValuesForEverySurface`
  и `aReadOnlyLdacFlagKeepsTheTileValueAndItsReason` обновлены под `viewRevision`.
- Явное отключение и повтор сценария восстановления уже покрыты #422/#424:
  `DeviceServiceConnectionsTest.explicitDisconnectReleasesTheModularSessionSubscriptionQueueAndSocket`,
  `AutoConnectCoordinatorRecoveryTest`, `ModularPilotSessionReplacementTest`,
  `AutoConnectCoordinatorTargetTest`. В #430 явный Disconnect из уведомления/виджета дополнительно
  проходит через `ModularPilotActionReceiver` → `AutoConnectCoordinator.disconnectSession` и
  останавливает closed-mode службу; `OpenSCQ30RootViewModel` отпускает binding по явному
  `Closed`. Сам Android-путь PendingIntent → receiver → `stopService` проверяется эмулятором.

### Восстановление, окно, автозапуск, перезапуск, загрузка/обновление, разрешения

- Проекция сохраняет последний подтверждённый снимок в `Reconnecting`, а запись открывается
  только на свежем `Ready`: `ModularPilotSurface.toSurface()` (carries `catalog`+`revision`),
  `ModularPilotTile` (`writable=false` в `Reconnecting`), `SettingWidget.updateState`
  (строки только для `Ready`), `LdacTileService` (клик не пишет при `!writable`).
- Существующие JVM-тесты оркестрации: `AutoConnectCoordinatorRecoveryTest`,
  `AutoConnectCoordinatorTargetTest`, `AutoConnectCoordinatorOrderingTest`,
  `AutoConnectSystemEventRoutingTest`, `AutoConnectReconcilerTest`,
  `BluetoothConnectionReceiverTest`, `AutoConnectStartTest` (включая отсутствие
  POST_NOTIFICATIONS и отказ фонового старта), `DeviceServiceConnectionsTest` (handover,
  явное отключение, отмена). Они не менялись в #430.
- Перезапуск процесса: `ModularPilotSurfaceTest.thePresenterClearsStaleModularSurfacesBeforeTheFirstRevision`
  (только stale modular-состояние виджета, legacy-список сохраняется);
  `ModularPilotSurfacePresenter` сбрасывает поверхности при старте приложения
  (`OpenSCQ30Application`). Старое действие другого процесса отклоняется по `processId`.
- События загрузки/обновления обрабатывает существующий `AutoStartReceiver` →
  `startAutoConnectServiceIfEnabled` → `AutoConnectService` → app-scoped координатор
  (`requestSessionSystemEvent`); путь из фона без экрана — JVM-тест выше. На устройстве
  BOOT_COMPLETED/MY_PACKAGE_REPLACED не запускались (эмуляторный слот).

### Приватность, слоты и привязки, матрица

- `ModularSystemSurfacesTest.theWidgetStateKeepsTheSessionRevisionAndRowsWithoutAnIdentifier` и
  существующие `ModularPilotSurfaceTest.theProjectionNeverCarriesADeviceIdentifier` /
  `theTypedFailureJournalCarriesNoIdentifier` / `anUnknownModelFallsBackWithoutAnIdentifier`:
  проекция/состояние виджета не содержат MAC, серийника и имени источника; fallback — строковый
  ресурс.
- `SettingWidgetConfigurationActivity`/`SettingWidget.updateState` используют тот же
  `settingIdsKey(legacyDeviceModelKey(model))`, поэтому сохранённые привязки настроек виджета и
  слоты уведомлений не переименованы и не очищаются; `resetStaleModularState` заменяет только
  `SettingWidgetState.Modular`, legacy-состояние не трогает.
- Матрица: обновлены 80 модельных и 11 прикладных строк (причины `gap`, тикет `#431`), статусы
  не менялись. `python scripts/model_parity_android.py --check` — green A0, 281 блокирующий
  элемент A6 strict (без изменения счётчика).

## Проверки

| Команда                                                                                 | Результат                                            |
| --------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| `cargo fmt --all --check`                                                               | PASS                                                 |
| `cargo test --locked -p openscq30-android -p openscl4-profiles`                         | PASS: 97 + 4                                         |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock` | PASS                                                 |
| `cargo test --locked -p openscl4-diagnostics`                                           | PASS: 57                                             |
| `cargo test --locked -p openscl4-protocol --test conformance`                           | PASS: 1                                              |
| `cargo clippy --locked -p openscq30-android --all-targets -- -D warnings`               | PASS                                                 |
| `cargo clippy --locked -p openscq30-lib -p openscq30-cli --all-targets -- -D warnings`  | PASS                                                 |
| `python -m unittest discover -s scripts/tests`                                          | PASS: 219                                            |
| `python scripts/model_parity_surfaces.py --check`                                       | PASS                                                 |
| `python scripts/model_parity_android.py --check`                                        | PASS (A0); strict остаётся red: 281                  |
| ktlint 1.8.0 по изменённым Kotlin-файлам                                                | PASS                                                 |
| Prettier 3.9.10 по изменённым Markdown                                                  | PASS                                                 |
| `:app:generate-uniffi-bindings-debug-x86_64`                                            | PASS (UniFFI-поверхность не менялась)                |
| `:buildSrc:test :app:testX86_64DebugUnitTest`                                           | PASS: 579 JVM (14 новых) + 1 Robolectric; buildSrc 4 |
| `:app:assembleX86_64Debug` / `:app:compileX86_64DebugAndroidTestKotlin`                 | PASS                                                 |

## Ограничения и что остаётся на эмулятор/#276

- Эмулятор не запускался (слот у координатора): `:app:connectedX86_64DebugAndroidTest` и
  реальные системные действия (PendingIntent уведомления, кнопки Glance-виджета, `TileService`,
  старт/останов foreground-службы, перезапуск процесса, BOOT_COMPLETED/MY_PACKAGE_REPLACED,
  отзыв POST_NOTIFICATIONS/BLUETOOTH_CONNECT, TL; системный UI) не проверялись в этом прогоне.
  JVM-тесты покрывают владение, порядок ревизий, контракт запросов и маппинг; Android-компоненты
  (`ModularPilotActionReceiver`, `DeviceService`, `SettingWidgetConfigurationActivity`,
  `LdacTileService`) требуют инструментального прогона.
- Телефон #276: реальный A3954/RFCOMM, потеря RFCOMM при активном ACL, восстановление с
  выключенным экраном, LDAC и подтверждённая запись после свежей синхронизации; здесь только
  виртуальный/сессионный уровень.
- Интеграция с итоговыми профилями (#426) и LDAC-семействами (#428) повторяется в #431.
- Существующие тесты #422/#424 не переписывались; новые JVM-тесты — в
  `android/app/src/test/java/com/oppzippy/openscq30/features/modular/ModularSystemSurfacesTest.kt`.
- MAC, серийники, имена источников и байтовые представления в отчёт не включались.
