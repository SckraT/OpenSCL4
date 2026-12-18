# #428 — Android A4.4: расширенные режимы звука, LDAC и источники

Тикет: [#428](https://github.com/SckraT/OpenSCL4/issues/428), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261).

- Worktree: `D:\OpenSCL4-wt\android-428-modes`, ветка `codex/android-428-modes`.
- База: `44af175d5a7e949e0a25d591267428d82421f4b7` (`codex/android-424-screen`,
  проверенный #424 / PR #455). Draft PR открыт в `codex/android-424-screen`;
  `master` и legacy-путь по умолчанию не менялись.
- Код и тесты, на которых выполнен полный AVD-прогон:
  `bd77ca472c0e0873abc0d0a0eb0ff5be9e1d843c`. Последующий docs-коммит
  добавляет только эту запись о прогоне и не меняет код/тесты.
- Протокол не расширялся: используются существующие общие команды
  `openscl4-session` и общий каталог `lib/src/client/catalog.rs`. В Kotlin нет
  таблиц моделей, диапазонов, вариантов или доступности.

## Что подключено

### Rust boundary

- `ModularSnapshot.peers: Option<Vec<ModularPeer>>` различает отсутствующий
  подтверждённый список (`None`) и пустой список (`Some([])`). `ModularPeer`
  содержит только непрозрачный процессно-уникальный токен и `connected`;
  `ModularSnapshot`/`ModularPeer` не содержат имён, адресов, позиций или
  серийников.
- `ModularSessionService::write_peer(session_token, revision, peer_id, action)`
  принимает `Forget`, `Connect` или `Disconnect`, проверяет token сессии,
  ревизию снимка и подтверждённое состояние, затем разрешает opaque-токен в
  приватный `PeerId` сессии. Неизвестный токен — типизированный
  `Rejected(PeerNotFound)` до кадра; устаревшая ревизия/сессия и терминальное
  состояние отклоняются так же, как у `write_setting`. Результат — общий
  `ModularWriteResult` с собственными типизированными исходами сессии.
- Токен выдаётся один раз на запомненный `PeerId` и переживает перестановку
  списка; он не является позицией. Пространство токенов общее для процесса,
  поэтому токен прежнего экземпляра `ModularSessionService` не может случайно
  назвать другой источник в новом экземпляре. Сессия дополнительно проверяет
  `PeerId` по свежему подтверждённому списку и не адресует чужой источник при
  замене записи.
- Проекция источников в сервисе хранит токены только для `PeerId` текущего
  подтверждённого списка: при обновлении Ready-списка забытые записи
  отбрасываются, при подтверждённом выключении multipoint таблица очищается,
  как и при `close_session`/новом открытии. Пока multipoint подтверждён
  включённым, промежуточный Ready без готового списка не стирает токены и
  последнюю проекцию — завершение чтения сохраняет те же opaque-токены.
- Последняя подтверждённая проекция (`connected` + opaque-токены) кэшируется
  на время жизни сессии и подставляется в `last_confirmed`-снимок для
  `Reconnecting`/`Failed`/`ReadOnly`, когда ядро уже сбросило свой приватный
  список при обрыве. Список остаётся виден как последний подтверждённый,
  запись в этом состоянии типизированно отклоняется до кадра; при закрытии
  приватные идентификаторы освобождаются.
- `view_from_session` переносит в снимок только спроецированный список
  источников этой сессии; `snapshot_from_state` для результатов команд не
  подмешивает позиции или идентификаторы.

### Kotlin / штатный экран

- `ModularPilotPeer`/`ModularPilotPeerAction` и `ModularPilotSnapshot.peers`
  являются отображением типизированной границы; `ModularSessionBridge`,
  `ModularDeviceService.writePeer` и `ModularSettingsWriter.submitPeerAction`
  передают токен, ревизию и `sessionToken` показанного состояния.
  `ModularDeviceSettingsScreen` передаёт writer именно `pilotState` композиции,
  поэтому устаревший клик не может подменить сессию или ревизию.
- `ModularPeerSources` добавлен на существующую страницу «Подключения»
  (`SoundConnectionsPage`). Строки показывают только «Источник N», состояние
  «Подключён»/«Сохранён» и действия `Connect`/`Disconnect`/`Forget`; `Forget`
  требует подтверждения. Имена, адреса и позиционные идентификаторы не
  отображаются. При `Reconnecting`/`Failed`, активном запросе или
  недоступной сессии действия отключены; пустой подтверждённый список имеет
  отдельную подпись. Подтверждённое состояние меняется только следующей
  ревизией службы, без оптимистической правки списка.
- Расширенные режимы, wind, manual/adaptive, spatial и LDAC уже приходят из
  `ModularSnapshot.catalog` и рендерятся общими редакторами. `ModularDeviceSettingsContent`
  использует общие `clientSettingsPresentation`/`SettingControl` для
  `Disabled`/`Hidden` (например, `spatialAudioMode` и
  `spatialAudioMusicMode` при выключенном spatial; музыкальный профиль скрыт
  для не-`Music`). Новые строки UI переведены на EN/RU.
- `ModularSettingsWriter.awaitFreshState` сравнивает подтверждённые поля
  состояния, игнорируя projection-only `peers`: результат команды не несёт
  список источников, поэтому пакетная запись на модели с источниками
  по-прежнему ждёт свежую ревизию, а не тайм-аутит на равенстве DTO.

### Контракты для #431 и общие файлы #424

- `ModularSnapshot` получил поле `peers`; `ModularSessionService` — новый
  экспортированный метод `write_peer` и типы `ModularPeer`/`ModularPeerAction`;
  `ModularSessionBridge` — `writePeer`.
- `ModularSettingsWriter` получил `submitPeerAction` и нормализацию `peers` в
  `awaitFreshState`; `SoundConnectionsPage` — необязательный слот
  `additionalContent`; `ModularDeviceSettingsScreen` — необязательный
  `onPeerAction(displayedState, peer, action)`. Все прежние вызовы совместимы.
- Matrix: обновлены только `read-settings` и `write-settings` у A3954, A3062 и
  A3951 (6 строк, поля `newPath` и `gap.reason`). Статусы остаются `gap` до
  #431; `--strict` по-прежнему сообщает 281 блокер (194 row gap + 87
  capabilityGap), A0 зелёный. Desktop/CLI-матрица не менялась.

## Доказательства по приёмке

| Критерий #428                                                                                                          | Код / контракт                                                                                                         | Доказательство                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| ---------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Допустимые варианты по возможностям и состоянию, без таблиц протокола в Kotlin                                         | `ModularSnapshot.catalog`, `clientSettingsPresentation`, `ModularDeviceSettingsContent`                                | Rust `android/src/modular/catalog_tests.rs`: `the_confirmed_snapshot_publishes_the_shared_catalog_on_its_revision`, `a3062_submodes_come_from_its_catalog_and_a_mode_write_is_confirmed_by_fresh_state`; JVM `ModularDeviceSettingsContentTest.a3954SpatialControlsComeFromTheSharedPresentationRules`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| A3954: составная запись со свежим промежуточным чтением и смена профиля при выключенном spatial                        | `SessionCommand::SetSpatialAudioContent` → `SetSpatialAudio` (enable → fresh state → equalizer disable); общий каталог | Rust `a3954_spatial_profile_change_while_disabled_uses_a_fresh_intermediate_read` (проверяет порядок кадров enable, state read, equalizer, state read и итоговый disabled-профиль); CLI `session::execute::tests::a3954_spatial_profile_change_while_disabled_is_confirmed_by_the_cli`; JVM `ModularDeviceSettingsContentTest.a3954SpatialControlsComeFromTheSharedPresentationRules`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| A3062: различать запомненные и активные источники                                                                      | `ModularSnapshot.peers` (`connected`), `ModularPeerSources`                                                            | Rust `a3062_remembered_sources_keep_their_opaque_identity_across_reorder_and_forget`, `a3062_wind_and_ldac_are_confirmed_and_reversible_through_the_catalog`, `a3062_remembered_source_disconnects_and_reconnects_through_its_token`; Compose `a3062SourcesShowRememberedAndActiveStatesAndSubmitOpaqueTokens` (выполнен на Pixel_8_Pro AVD в полном connected-прогоне, включает Reconnecting/Failed read-only; 2.505s, PASS)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| A3062: при изменении порядка сохранить исходную цель либо отклонить; устаревший индекс не удаляет другое устройство    | Opaque token ↔ `PeerId`, `write_peer` с revision/token, серверная проверка списка, кэш last_confirmed, очистка токенов | Rust `a3062_remembered_sources_keep_their_opaque_identity_across_reorder_and_forget` (connect по токену после reorder; old revision → `StaleRevision`; Forget по исходному токену удаляет именно его); `a3062_replaced_or_unknown_source_is_refused_without_addressing_another_peer` (`PeerNotFound`, `PeerListChanged` → `Unconfirmed`, нет кадра connect); `a3062_last_confirmed_sources_survive_link_loss_and_close` (после обрыва `Failed.last_confirmed.peers` сохраняет список, действие отклоняется `Closed` без кадра, close освобождает `PeerId`, новая сессия не переиспользует токены); `a3062_remembered_source_tokens_shrink_with_the_list_and_clear_on_close`; unit `service::tests::a_lost_link_and_refresh_keep_the_last_confirmed_projection_without_swapping_tokens` (Ready refresh без списка, Reconnecting/ReadOnly, reorder, сброс при multipoint=false); JVM `ModularCatalogTest.rememberedSourcesTravelThroughTheGeneratedBindingWithOpaqueTokens` |
| LDAC: различать подтверждённую запись и потерю связи, восстановить состояние после синхронизации, не повторять команду | `catalog_tests` LDAC + shared session outcomes                                                                         | Rust `an_a3954_ldac_catalog_toggle_is_confirmed_by_fresh_state_and_reversible`, `a_link_lost_after_the_write_frame_is_confirmation_interrupted_and_keeps_the_last_confirmed_state`, `a_link_closed_after_the_write_frame_interrupts_the_confirmation`, `an_interrupted_ldac_write_is_not_repeated_after_fresh_synchronization` (общее состояние виртуального A3954, закрытие/повторное открытие: новый снимок показывает применённое устройством значение, `LDAC` write отсутствует в кадрах синхронизации, старый token получает `StaleSession`); `a_ldac_flag_with_one_earbud_is_read_only_and_refuses_before_a_frame`                                                                                                                                                                                                                                                                                                                                                  |
| LDAC: модель с целевым чтением и отказ неподдерживаемой операции до передачи                                           | A3951 `reads_ldac_state`, `catalog::setting`/`command`                                                                 | Rust `a_ldac_flag_with_a_targeted_read_is_confirmed_and_an_unsupported_setting_is_refused` (после `01 FF` есть `01 7F`; `spatialAudio` → `UnsupportedSetting`, число кадров не меняется)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Маскирование идентификаторов в DTO, типизированных результатах, ошибках и UI                                           | `PeerId`/`PeerTokens`/`ModularPeer`, UI без имён/адресов                                                               | Rust `no_device_identifier_reaches_the_catalog_snapshot`, `a3062_remembered_sources...`, `a3062_replaced_or_unknown...`, `a3062_last_confirmed_sources_survive_link_loss_and_close` (Debug снимка/результатов/ошибок без synthetic-имён и MAC-литералов); JVM `ModularCatalogTest.rememberedSourcesTravel...` (toString снимка и `writePeer`-результатов без synthetic name и MAC); `ModularPeerSources` рендерит только «Источник N», состояние и действие, без полей идентификаторов. Форматирование Rust-tracing/Android logcat отдельно не перехватывалось; секретные поля не пересекают границу и не входят в типизированные ошибки — это свойство DTO/контракта, а не проверка реального журнала.                                                                                                                                                                                                                                                                   |
| Типизированные исходы записи, availability/reasons, read-only/disabled, отмена/таймаут                                 | `ModularWriteResult`, `ClientSettingAvailability`, `LocalSettingControls`, `ModularSettingsWriter`                     | Rust `a_ldac_flag_with_a_...`, `stale_tokens_revisions_and_invalid_requests_are_refused_before_any_frame`, `a3062_wind_and_ldac_are_confirmed_and_reversible_through_the_catalog`; JVM `ModularSettingsWriterTest` (`aPeerActionUsesTheDisplayedRevisionAndOpaqueTokenAndPublishesTheTypedResult`, `aLatePeerActionResultFromAReplacedSessionIsDropped`, `aCancelledPeerActionClearsPendingAndDoesNotBlockTheNextAction`, `aTimedOutPeerActionShowsTheTypedFailureAndKeepsTheConfirmedList`, обновлённый batch-тест с `peers`), `ModularDeviceSettingsContentTest`, Compose `a3062Sources...` (read-only при Reconnecting/Failed)                                                                                                                                                                                                                                                                                                                                         |

## Команды и результаты

Все команды выполнялись из корня worktree; Gradle — из `android/` с JDK 21
(`JAVA_HOME=D:\Projects\OpenSCL4-toolchains\jdk21\jdk-21.0.12.1+1`) и Android
SDK/NDK 29.0.14206865. JVM/Robolectric-тесты и сборка выполнялись на хосте;
полный инструментальный прогон — на AVD `Pixel_8_Pro` (x86_64, Android 17/API
37, `emulator-5554`), после него эмулятор остановлен через `adb emu kill`.

| Команда                                                                                                     | Результат                                                                                                                                                                                                               |
| ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                   | PASS                                                                                                                                                                                                                    |
| `cargo test --locked -p openscq30-android -p openscl4-profiles`                                             | PASS: 107 + 4 теста (включая 10 новых Rust boundary/unit-тестов)                                                                                                                                                        |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                     | PASS: 1477 тестов, 0 failed                                                                                                                                                                                             |
| `cargo test --locked -p openscl4-diagnostics`                                                               | PASS: 57 тестов                                                                                                                                                                                                         |
| `cargo test --locked -p openscl4-protocol --test conformance`                                               | PASS: 1 тест                                                                                                                                                                                                            |
| `cargo test --locked -p openscq30-cli --lib`                                                                | PASS: 79 тестов, включая новый CLI spatial-тест                                                                                                                                                                         |
| `cargo clippy --locked -p openscq30-android --all-targets -- -D warnings`                                   | PASS                                                                                                                                                                                                                    |
| `cargo clippy --locked -p openscq30-lib --all-targets -- -D warnings`                                       | PASS                                                                                                                                                                                                                    |
| `cargo clippy --locked -p openscq30-cli --all-targets -- -D warnings`                                       | PASS                                                                                                                                                                                                                    |
| `python scripts/model_parity_surfaces.py --check`                                                           | PASS                                                                                                                                                                                                                    |
| `python scripts/model_parity_android.py --check`                                                            | PASS (A0; 281 blocking for A6: 194 row gaps + 87 capabilityGaps)                                                                                                                                                        |
| `python scripts/model_parity_android.py --check --strict`                                                   | ожидаемо FAIL: 281 блокер, без изменения относительно базы                                                                                                                                                              |
| `python -m unittest discover -s scripts/tests`                                                              | PASS: 219 тестов                                                                                                                                                                                                        |
| `ktlint 1.8.0 --format` / `ktlint 1.8.0` по изменённым Kotlin-файлам                                        | PASS                                                                                                                                                                                                                    |
| Prettier 3.9.10 по изменённым Markdown                                                                      | PASS                                                                                                                                                                                                                    |
| `:app:generate-uniffi-bindings-debug-x86_64`                                                                | PASS (привязки перегенерированы под новый `writePeer`/`ModularPeer`/`ModularPeerAction`)                                                                                                                                |
| `:buildSrc:test :app:testX86_64DebugUnitTest`                                                               | PASS: 574 JVM-теста, 0 failed; Robolectric suite — 1 тест, 0 failed                                                                                                                                                     |
| `:app:testX86_64DebugUnitTestRobolectric`                                                                   | PASS: 1 тест                                                                                                                                                                                                            |
| `:app:compileX86_64DebugAndroidTestKotlin`                                                                  | PASS (Compose-тесты скомпилированы, включая `a3062Sources...`)                                                                                                                                                          |
| `:app:assembleX86_64Debug`                                                                                  | PASS: `android/app/build/outputs/apk/x86_64/debug/app-x86_64-debug.apk`                                                                                                                                                 |
| `:app:connectedX86_64DebugAndroidTest '-Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000'` | PASS: 42 инструментальных теста, 0 failures/errors/skipped; `ModularDeviceSettingsScreenUiTest` — 9/9, включая `a3062SourcesShowRememberedAndActiveStatesAndSubmitOpaqueTokens` (2.505s, Reconnecting/Failed read-only) |

## Ограничения и что осталось

- Эмуляторный прогон выполнен на `bd77ca472c0e0873abc0d0a0eb0ff5be9e1d843c`;
  результат — 42/42 PASS, эмулятор остановлен. Вручную/в #276 остаются
  аппаратные проверки на реальных наушниках (Bluetooth/RFCOMM, реальные
  источники и LDAC), а не виртуальный транспорт AVD.
- A3062 и A3951 проверены через Rust `open_with` с виртуальными транспортами;
  production-bridge Kotlin/JVM открывает только виртуальный A3954, поэтому
  JVM-тест `rememberedSourcesTravel...` подтверждает реальные привязки и
  действия на A3954, а A3062/A3951 — на Rust boundary. Это не аппаратная
  приёмка (#276).
- Реальные Bluetooth-идентификаторы не публиковались; в тестах нет имён,
  серийников и MAC из пользовательских данных.
- Независимое ревью не входит в отчёт исполнителя; запрос на ревью и CI
  ведутся в draft PR.
