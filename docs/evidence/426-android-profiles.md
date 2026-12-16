# #426 — профили, быстрые пресеты и данные пользователя при переходе с 1.x: отчёт самопроверки

Тикет: [#426](https://github.com/SckraT/OpenSCL4/issues/426), часть
[#420](https://github.com/SckraT/OpenSCL4/issues/420), волна
[#261](https://github.com/SckraT/OpenSCL4/issues/261).
Решения: [#139](https://github.com/SckraT/OpenSCL4/issues/139), [#274](https://github.com/SckraT/OpenSCL4/issues/274).

- Worktree: `D:\OpenSCL4-wt\android-426-profiles`, ветка `codex/android-426-profiles`.
- База: `44af175d5a7e949e0a25d591267428d82421f4b7` (проверенный #424, ветка
  `codex/android-424-screen`); draft PR направлен в `codex/android-424-screen`.
  `master`, релизное значение по умолчанию и legacy-путь не менялись.
- Соседняя ветка #425 (`codex/android-425-eq`) в эту ветку не включалась: её `setEqualizerLive`,
  `ModularEqualizerPage` и параметр `setLiveEqualizer` отсутствуют. Точки пересечения и порядок
  интеграции перечислены ниже.

## Владельцы записей после перехода с 1.x

| Запись                                                   | Владелец после перехода                                                                                                  | Правило и изоляция                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Профили EQ (`equalizer_profile`)                         | Общий versioned `ProfileStore` (`profiles.json`, schema 1)                                                               | Ключ — модель + точное имя. Известные 1.x имена моделей (`SoundcoreA3954`) нормализуются общей функцией `stored_model_code` в публичный код (`A3954`); неизвестный код сохраняется дословно. Кривая хранится в шкале модели (десятые дБ, A3116 — целые дБ). Импорт из 1.x — только недостающие ключи; записи store и удалённые ключи (tombstone) не перезаписываются и не воскрешаются.                                                                                                                                                                                          |
| Быстрые пресеты (`quick_preset`)                         | Тот же `ProfileStore` (`quick_presets`)                                                                                  | Ключ — модель + точное имя. Сохраняются порядок и повторяющиеся `settingId`, отключённые поля и поля вне проекции пилота; при применении неподдержанные включённые поля остаются в store и считаются в `omitted_fields`. Создание/перезапись снимает все writable-не-action контролы подтверждённого каталога (кроме import/export), по умолчанию выключенными; перезапись сохраняет `is_enabled` и отсутствующие сейчас поля. Включение одного EQ-поля выключает остальные (`presetEqualizerProfile`, `customEqualizerProfile`, `volumeAdjustments`). Удаление пишет tombstone. |
| Сохранённые устройства (`paired_device`)                 | Платформенный Android-клиент: совместимая таблица `paired_device` в `openscq30_lib.sqlite`                               | Миграция читает исходник только read-only и не меняет таблицу. Два устройства одной модели — две разные записи по адресу и две разные цели (`ModularRfcommTarget`: адрес + UUID выбранного сервиса); общая библиотека профилей/пресетов принадлежит модели по #139, а не адресу, поэтому профили разных устройств одной модели не смешиваются по модели, а цели/сессии — по сохранённой записи.                                                                                                                                                                                  |
| Слоты быстрых пресетов уведомления                       | Room `QuickPresetSlot` (Android)                                                                                         | Слот хранит `deviceModel` + `name`; разрешение идёт по модели и имени через `stored_model_code`, поэтому слот 1.x (`SoundcoreA3954`) и слот после перехода (`A3954`) указывают на один пресет. Удаление сохранённого пресета очищает слоты `deleteByName`. UI настройки слотов остаётся #430.                                                                                                                                                                                                                                                                                    |
| Слоты избранных настроек и уведомление                   | Room `FeaturedSettingSlot`, `NotificationBuilder` (Android)                                                              | Не изменяются миграцией; UI/системные поверхности относятся к #430.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| Конфигурация виджетов, плитка LDAC, настройки приложения | Glance DataStore (`setting_widget.preferences_pb`), `SharedPreferences("preferences")`, `SharedPreferences("whats-new")` | Остаются владением Android; миграция не открывает, не переписывает и не удаляет эти файлы; повторный запуск и слияние их не трогают. Системные поверхности — #430.                                                                                                                                                                                                                                                                                                                                                                                                               |
| Старые профили EQ в Room (`LegacyEqualizerProfile`)      | Room (Android)                                                                                                           | Не переносятся автоматически и не удаляются. Ручной перенос доступен баннером на странице «Мои профили»: выбранные записи кодируются прежним форматом документа и импортируются общим путём `importCustomEqualizerProfiles` в versioned store.                                                                                                                                                                                                                                                                                                                                   |
| Снимок 1.x `legacy-profiles.sqlite`                      | Миграция (retained backup)                                                                                               | Копия исходной БД через SQLite backup API (включая зафиксированные WAL-обновления), создаётся до публикации store и затем не изменяется. Повтор после прерывания использует именно этот снимок. Исходная `openscq30_lib.sqlite` не изменяется.                                                                                                                                                                                                                                                                                                                                   |
| Маркер завершения `profiles-migration.json`              | Миграция Android (`LegacyProfileMigration`)                                                                              | Schema 2; пишется только после успешной публикации store. Отмечает завершённый перенос; потеря store за живым маркером восстанавливается из снимка, повреждённый store не перезаписывается.                                                                                                                                                                                                                                                                                                                                                                                      |

## Что изменено

### Rust: общий store и мост

- **`core/crates/profiles`.** В тот же версионированный файл store добавлены необязательные
  tombstone-списки `deletedEqualizerProfiles` / `deletedQuickPresets` (в конверте рядом со
  `snapshot`, старые файлы без них читаются). `ProfileLibrary`/`load_library`/`replace_library`
  позволяют удалять запись и фиксировать её ключ одной атомарной заменой; живая запись всегда
  очищает свой tombstone; `load()`/`replace()` остались совместимыми для Desktop.
- **`lib/src/storage/profile_migration.rs`.** `merge_legacy_profiles` пропускает ключи, которые
  уже есть в store или помечены удалёнными. Повторный merge не создаёт дубликатов, не перезаписывает
  более свежие значения и не воскрешает удалённое; счётчик `imported` считает только реально
  добавленные записи.
- **`android/src/modular/profiles.rs`.** Чтение `Readout.profiles` подключённой модели из
  versioned store; атомарные операции `save/delete/import` профилей с полной валидацией документа
  общими `ProfileConstraints`/`validate_profile` до записи; захват полей быстрого пресета из
  подтверждённого каталога (`quick_preset_fields_from_catalog`), сохранение/перезапись с
  сохранением флагов и недоступных полей, переключение поля с EQ-исключением, удаление с tombstone;
  экспорт `storedQuickPresetsJson` в формате существующего Kotlin `QuickPreset`/`Value`.
- **`android/src/modular/types.rs`, `catalog.rs`, `service.rs`.** Добавлены
  `snapshot_from_state_with_readout`/`view_from_session_with_readout` и
  `catalog_from_state_with_readout` (старые функции сохранены для совместимости с #425).
  `ModularSessionService.setProfileStore(store)` включает readout; `writeSetting` исполняет
  `Command::Local` (save/delete/import профилей и выбор экспорта), проверяя токен, границу ревизии,
  строку каталога, доступность и значение общими правилами. Локальная запись не трогает транспорт и
  публикует новую границу ревизии через `revision_offset` (ревизии устройства остаются строго
  новее). Добавлены `saveStoredQuickPreset`, `toggleStoredQuickPresetField`,
  `deleteStoredQuickPreset` (токен + ревизия + проверка модели). `PresetMismatch`/`PresetInterrupted`
  больше не сворачиваются в общий `Unconfirmed`: результат несёт
  `ModularCommandFailure.PresetStopped { confirmed, reason }` с подтверждённым снимком и типизированной
  причиной (`ReadBackMismatch` / `ConfirmationInterrupted { mayHaveWritten, failure }`).

### Kotlin: штатный экран и миграция

- **`ModularDeviceService`/`ModularSessionBridge`.** Обёртки новых операций с токеном/ревизией;
  production-конструктор с `Context` настраивает `setProfileStore` на
  `LegacyProfilePaths.forAppDataDir(...).destination` (`profiles.json`). Конструктор без контекста
  (тесты и прежние сценарии) store не настраивает, поэтому каталог без профильных строк не меняется.
- **`StoredQuickPresets`.** Чтение сохранённых пресетов с полями (`storedQuickPresetsJson` через
  сгенерированные привязки, декодирование в существующий `QuickPreset`), сохранение, переключение
  поля и удаление через общую сессию.
- **`OpenSCQ30RootViewModel`.** Состояние `modularStoredPresets` (модель, список, ошибка чтения,
  применённый пресет, типизированный отзыв), загрузка при смене модели/обновлении store, действия
  apply/save/toggle/delete; при удалении очищаются Room-слоты; `modularLegacyEqualizerProfiles`
  отдаёт Room-профили для ручного переноса. Статус «applied» ставится только по подтверждённому
  исходу (`Applied`/`AlreadyInState`) и сбрасывается при уходе с `Ready`.
- **UI штатного экрана.** В меню действий устройства добавлены «Быстрые пресеты» и «Мои профили».
  `SoundPresetsPage`/`SoundPresetEditorPage` работают на подтверждённом каталоге: создание/редактор/
  применение/удаление; «Загрузить текущие настройки» в редакторе использует существующий путь
  перезаписи (`saveStoredQuickPreset`), отдельной команды load-current нет. `ModularProfilesPage`:
  сохранение/применение/удаление/шаринг профилей, импорт с предпросмотром/файлом/буфером, экспорт
  выбором/шарингом/файлом/буфером и баннер ручного переноса Room-профилей. Обобщённая карточка
  результата показывает `PresetStopped` с причиной остановки, подтверждёнными режимом и кривой и
  числом неприменённых сохранённых полей. Строки `equalizerImportExport` не попадают в общие
  редакторы, а передаются отдельной странице (`ModularDeviceSettingsContent.localProfileEntries`).
- **Строки EN/RU** добавлены для новых карточек/причин остановки.

## Исправления по итогам ревью (раунд 2)

- **P1 — alias модели в tombstone/живых ключах.** `merge_legacy_profiles` сравнивает ключи через
  `stored_model_code` с обеих сторон (`same_profile_key`), поэтому живой raw-ключ
  `SoundcoreA3954` и удалённый raw-ключ блокируют нормализованный legacy-ключ `A3954`. Добавлены
  тесты `lib/tests/profile_migration.rs::merge_matches_raw_1_x_model_keys_for_live_and_deleted_records`
  и `profile_tests::deleting_raw_1_x_key_records_blocks_the_normalized_merge`.
- **P2 — `lastApplied` при смене подключения/устройства той же модели.** `ModularStoredPresetsUiState`
  хранит `sessionToken` и `generation`; отметка и отзыв сбрасываются при смене любого из них, даже
  если модель совпадает, а поздний ответ старой сессии отбрасывается. Тест
  `OpenSCQ30RootViewModelTest::appliedPresetMarkClearsOnANewGenerationOrSessionOfTheSameModel`.
- **P2 — общие правила пресетов по ADR-0001.** Выделен `lib/src/client/quick_presets.rs`:
  `captures_preset_field`, `merge_captured_preset_fields`, `conflicting_equalizer_preset_fields`,
  `apply_preset_field_toggle`. И legacy `api/quick_presets.rs`, и Android-адаптер
  `android/src/modular/profiles.rs` вызывают эти общие функции; локальные копии правил удалены.
  Модульные тесты общих правил — в `lib/src/client/quick_presets.rs`.
- **P2 — ошибка чтения профилей больше не выглядит пустой библиотекой.** В `ModularSnapshot`
  добавлено типизированное поле `profile_store_failure` (`Unreadable` / `UnsupportedVersion` /
  `InvalidData`); сервис сохраняет причину в `ServiceState` и публикует её в подтверждённом
  снимке и во всех производных снимках. Kotlin отображает её баннером EN/RU. Тест
  `profile_tests::an_unreadable_profile_store_publishes_a_typed_failure_instead_of_an_empty_library`
  и `ModularPilotMappingTest::aStoppedPresetAndAProfileStoreFailureKeepTheirTypedCause`.
- **P2 — `ProfileStore::replace` не глотает ошибку чтения.** Замена читает существующий store и
  пробрасывает `Io`/`Json`/`UnsupportedVersion`/`InvalidData`/`MissingModel` вместо перезаписи;
  тест `profile_store::replacing_an_unreadable_or_unsupported_store_reports_the_cause_and_keeps_the_file`
  (повреждённый JSON, новая версия с tombstone, невалидный снимок — файл не меняется).
- **P2 — UI-строки матрицы.** Compose-тесты `ModularProfilesAndPresetsUiTest` добавлены (меню,
  маршруты «Мои профили»/«Быстрые пресеты»/редактор, сохранение/применение/импорт с предпросмотром
  из буфера/экспорт/копирование/ручной перенос legacy-баннера, создание/редактирование/
  load-current/удаление пресета, карточка `PresetStopped` с подтверждёнными полями и причиной,
  баннер ошибки store, RU + крупный шрифт). После исполненного полного
  `connectedX86_64DebugAndroidTest` (47 тестов, 0 падений; 6 тестов нового класса) все 8 UI-строк
  переведены в `verified` с `test:`-ссылкой на `ModularProfilesAndPresetsUiTest`.
- **P3 — Room-очистка слотов и legacy-перенос.** `clearQuickPresetSlots` удаляет слоты для
  `Soundcore<model>` и `<model>`; ошибка очистки больше не глотается, а показывается типизированным
  `LOCAL_STORAGE_UNAVAILABLE`. Тесты:
  `OpenSCQ30RootViewModelTest::deletingStoredPresetClearsNotificationSlotsOfBothModelSpellings`,
  `aFailedNotificationSlotCleanupIsReportedInsteadOfSwallowed`,
  `MigratedRoomQuickPresetSlotTest::deletingAStoredPresetClearsRoomSlotsOfBothModelSpellings`.
  Для нового пути legacy-баннера добавлен `legacyProfilesImportDocument` и
  `ModularStoredProfileActionsTest::legacyRoomProfilesDocumentImportsThroughTheSharedCatalogPath`.
- **Также:** `SoundEqualizerProfiles.kt` больше не дублирует `ProfileTransferSection` и
  `SaveEqualizerDialog` — страница «Мои профили» использует общий `ProfileTransferSection`
  (с `enabled`/`reportImportCount`) и `SaveEqualizerDialog` из `SoundEqualizerPage.kt`.

## Протокол обновления до/после (обезличенная фикстура)

Фикстура — синтетическая тестовая база 1.x, создаваемая через legacy session API
(`LegacyProfileFixture.create`, демо-устройство A3954, имя профиля/пресета и кривая — тестовые; MAC,
серийники и имена реальных источников не используются). Рядом в каталоге создаются плейсхолдеры
существующих платформенных файлов (`datastore/setting_widget.preferences_pb`,
`shared_prefs/preferences.xml`).

1. **До.** Зафиксировать байты всех файлов каталога данных (`directorySnapshot`), состав
   `paired_device` (модель + адрес) и содержимое Room (слоты быстрых пресетов). В 1.x есть профиль
   EQ, быстрый пресет и сохранённое устройство A3954.
2. **Публикация.** Выполнить `mergeLegacyProfileStore(source, backup, destination)` (первый запуск):
   `imported = 2` (профиль + пресет); появиться должны только `legacy-profiles.sqlite` и
   `profiles.json`; все прочие файлы совпадают побайтно; исходная БД читаема read-only и содержит
   прежнего пользователя и его данные; значения профиля и поля пресета сохранены (модель, имя,
   значения, порядок и флаги).
3. **Повтор.** Вызвать merge повторно — `imported = 0`, store не переписывается. Изменить исходник
   1.x и снова вызвать merge — store не меняется (снимок и приоритет store). Удалить профиль/пресет
   через общую сессию и повторить merge — `imported = 0`, удалённые записи не воскресают
   (tombstone в store).
4. **Слоты и владельцы.** Room-слот (`deviceModel = SoundcoreA3954`, имя из 1.x) разрешает пресет
   после merge; слот другой модели и отсутствующий слот отклоняются до кадра; удаление пресета
   очищает слоты. Файлы виджета/настроек и `paired_device` остаются нетронутыми; два устройства
   одной модели остаются разными записями и целями, а не смешиваются.
5. **Применение.** Открыть виртуальный A3954 через реальный UniFFI-мост с настроенным store:
   применить мигрированный профиль/пресет, получить подтверждённый снимок (режим, позиция,
   кривая), проверить `omitted_fields` для полей вне проекции. Частичная остановка (обрыв/несовпадение
   read-back) даёт `PresetStopped` с подтверждённым снимком и причиной.
6. **Сбои.** Повреждённая запись 1.x — типизированная ошибка, источник и снимок не тронуты, после
   исправления повтор успешен. Прерывание публикации (нет каталога назначения) — снимок сохранён,
   частичного store нет; после создания каталога повтор публикует именно сохранённый снимок, даже
   если источник исчез или изменён. Повреждённый store — типизированная причина, не перезаписывается.
7. **Подписанное обновление.** Установка APK поверх 1.x (включая 1.0.2) без очистки данных,
   совпадение пакета/сертификата и рост `versionCode` проверяются отдельно на телефоне в #276; эта
   фикстура и JVM/Rust-прогоны не заменяют #276.

### Доказательства сценариев

| Сценарий                                                                          | Rust / мост                                                                                                                                                                                              | Kotlin JVM / Robolectric                                                                                                                             |
| --------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| Миграция моделей, имён, значений, источника и backup                              | `profile_tests::the_migration_imports_models_names_and_values_and_keeps_the_source`, `the_retained_snapshot_includes_committed_wal_updates`                                                              | `MigratedProfileStoreTest::aMigratedSlotKeepsItsProfileAndPresetAndAppliesToTheVirtualA3954`                                                         |
| Повтор/свежие/удалённые, tombstone                                                | `lib/tests/profile_migration.rs::a_repeated_merge_keeps_newer_records_and_does_not_resurrect_deleted_ones`, `profile_tests::a_repeated_merge_does_not_duplicate_or_rewrite_the_store`                    | `ModularStoredProfileActionsTest::deletedMigratedRecordsStayDeletedWhenTheMergeRunsAgain`                                                            |
| Повреждение/прерывание/повтор                                                     | `a_corrupt_legacy_record_keeps_the_source_and_can_be_retried`, `an_interrupted_destination_write_is_retried_from_the_retained_snapshot`, `a_corrupt_active_store_is_reported_and_the_source_is_retained` | `LegacyProfileMigrationTest`, `LegacyProfileMigrationBridgeTest`                                                                                     |
| Слоты Room и ручной импорт                                                        | `a_slot_resolves_by_model_and_name_across_both_model_spellings`, `a_slot_of_another_model_or_a_missing_slot_is_refused_before_a_frame`                                                                   | `MigratedRoomQuickPresetSlotTest`, `MigratedProfileStoreTest`                                                                                        |
| Локальные профили: save/apply/export/delete/import, границы ревизий               | `profile_tests::local_profiles_save_apply_export_delete_and_keep_revision_consistency`, `local_profile_import_validates_the_whole_document_before_writing`                                               | `ModularStoredProfileActionsTest::localProfileWritesPublishFreshRevisionsAndApplyThroughTheSession`                                                  |
| Быстрые пресеты: save/toggle/apply/delete, перезапись load-current, EQ-исключение | `profile_tests::stored_quick_presets_are_saved_edited_applied_and_deleted_with_typed_lifecycle`                                                                                                          | `ModularStoredProfileActionsTest::storedQuickPresetsRoundTripThroughJsonAndShareOneTypedLifecycle`                                                   |
| Частичное выполнение пресета                                                      | `profile_tests::a_partial_preset_reports_confirmed_fields_and_its_stop_reason`, `a_preset_read_back_mismatch_keeps_the_confirmed_snapshot_and_stop_reason`                                               | `ModularPilotMappingTest`/UI-отображение карточки (компиляция)                                                                                       |
| Владельцы/неизменность чужих файлов                                               | —                                                                                                                                                                                                        | `MigratedProfileStoreTest::aMigratedSlotKeepsItsProfileAndPresetAndAppliesToTheVirtualA3954` (байтовое сравнение), `MigratedRoomQuickPresetSlotTest` |
| Два устройства одной модели                                                       | `rfcomm_tests::two_devices_of_one_model_are_distinct_targets_and_late_chunks_stay_with_the_old_link`                                                                                                     | —                                                                                                                                                    |

## Матрица Android

Изменены только 14 прикладных строк, принадлежащих #426 (поля `status`, `gap`, `newPath`,
`evidence`; `legacy`/`legacySha`/`availability`/`values`, строки моделей, Desktop/CLI-матрица и
`model-parity-surfaces.json` не менялись):

- переведены в `verified` с `test:`-доказательствами (backend/storage):
  `local-profile.storage`, `profiles.migration`, `storage.quick-presets`,
  `storage.equalizer-profiles`, `storage.profile-backup`;
- переведены в `verified` после исполненного полного `connectedX86_64DebugAndroidTest` на
  `Pixel_8_Pro` (API 37, Android 17, x86_64, headless): `quick-preset.activate`,
  `quick-preset.save`, `quick-preset.delete`, `quick-preset.toggle-field`,
  `quick-preset.load-current`, `local-profile.import`, `local-profile.export`,
  `local-profile.legacy-migrate` — с `test:`-ссылками на
  `ModularProfilesAndPresetsUiTest::presetsPageAppliesEditsLoadCurrentCreatesAndDeletesStoredPresets`
  и `::profilesPageAppliesMigratesImportsExportsAndSavesProfiles`;
- `quick-preset.slot-config` остаётся `gap` с тикетом #430: слоты сохраняются/разрешаются и
  очищаются при удалении, но экран настройки слотов уведомлений не входит в #426.

Итог: 13 verified прикладных строк; 181 открытый `gap` и 87 открытых `capabilityGaps` (268
блокирующих элементов для A6 strict); `--check` (A0) зелёный.

## Проверки

| Проверка                                                                                                        | Результат                                                                                                                                   |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                       | PASS                                                                                                                                        |
| `cargo test --locked -p openscq30-android -p openscl4-profiles`                                                 | PASS: 104 теста android (7 новых в `profile_tests` + 6 в `profiles::tests`) и 7 тестов `openscl4-profiles`                                  |
| `cargo test --locked -p openscq30-lib --test profile_migration`                                                 | PASS: 12 тестов (включая raw-key alias и повторный merge/удалённые)                                                                         |
| `cargo test --locked -p openscq30-lib --lib`                                                                    | PASS: 399 тестов (включая 3 теста общих правил `client::quick_presets`)                                                                     |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                         | PASS                                                                                                                                        |
| `cargo test --locked -p openscl4-diagnostics`                                                                   | PASS: 19 тестов                                                                                                                             |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                   | PASS: 1 тест                                                                                                                                |
| `cargo clippy --locked -p openscq30-android -p openscl4-profiles -p openscq30-lib --all-targets -- -D warnings` | PASS                                                                                                                                        |
| `python scripts/model_parity_surfaces.py --check`                                                               | PASS (green; Desktop/CLI-матрица не менялась)                                                                                               |
| `python scripts/model_parity_android.py --check`                                                                | PASS (A0 green; 268 блокирующих элементов для A6: 181 gap + 87 capabilityGap)                                                               |
| `python scripts/model_parity_android.py --check --strict`                                                       | ожидаемо FAIL: 268 блокирующих элементов (181 строка + 87 capabilityGap), как и должно быть до #431                                         |
| `python -m unittest discover -s scripts/tests`                                                                  | PASS: 219 тестов                                                                                                                            |
| ktlint 1.8.0 по изменённым Kotlin-файлам                                                                        | PASS                                                                                                                                        |
| Prettier по изменённым Markdown                                                                                 | PASS                                                                                                                                        |
| `:app:generate-uniffi-bindings-debug-x86_64`                                                                    | PASS (новые экспорты моста сгенерированы)                                                                                                   |
| `:app:testX86_64DebugUnitTest`                                                                                  | PASS: 575 JVM-тестов, включая `ModularStoredProfileActionsTest`, ViewModel/Room-тесты и обновлённые тесты контента                          |
| `:app:compileX86_64DebugAndroidTestKotlin`                                                                      | PASS (включая новый `ModularProfilesAndPresetsUiTest`)                                                                                      |
| `:app:assembleX86_64Debug`                                                                                      | PASS (APK собран, артефакт не коммитится)                                                                                                   |
| `:app:connectedX86_64DebugAndroidTest`                                                                          | PASS: 47 тестов, 0 failures/errors/skipped на `Pixel_8_Pro` AVD (API 37, Android 17, x86_64); новый `ModularProfilesAndPresetsUiTest` — 6/6 |

Логи запуска хранятся вне репозитория в `D:\OpenSCL4-target\android-426-profiles`
(`jvm-tests.log`, `gradle-r2-final.log`, `connected-r1.log`, `connected-class.log`,
`connected-full-final.log`, `python-tests-r2.log`). MAC, серийники реальных устройств и имена
источников в отчёт и тесты не добавлялись; фикстура синтетическая. AVD остановлен после прогона
(`adb emu kill`).

## Общие файлы и границы для #425/#431

- `android/src/modular/service.rs`: новые экспортируемые методы добавлены отдельным
  `#[uniffi::export] impl ModularSessionService` в конце файла (до `impl Inner`), чтобы не
  пересекаться с блоком #425 после `write_setting`; изменены импорт типов, `ServiceState`/`Inner`,
  `publish`, `write_setting`, `write`, `cycle_sound_mode`/`apply_stored_quick_preset`/`apply_mode`,
  `dispatch_write` и вспомогательные функции. Ветка #425 также меняет `service.rs` (метод
  `set_equalizer_live` и импорт типов), `types.rs` (`ModularLiveEqualizerOutcome`) и
  `ModularSessionBridge.kt`/`ModularDeviceService.kt`/`ModularSettingsWriter.kt`/`ModularPilotModel.kt`.
  При интеграции #431 сохранить оба набора; **важно:** `set_equalizer_live` из #425 сравнивает
  переданную ревизию с `SessionView.revision` напрямую, тогда как после локальной публикации #426
  граница ревизии = ревизия сессии + `revision_offset`; в #425/на интеграции проверка
  `set_equalizer_live` должна учитывать offset так же, как `write_setting`, иначе live EQ будет
  отклоняться как stale после локальной записи профиля.
- `android/src/modular/types.rs`: сохранены старые `snapshot_from_state`/`view_from_session` и
  добавлены `*_with_readout`; #425 добавляет `ModularLiveEqualizerOutcome`. Конфликт импортов/types
  при слиянии — механический, поведение #425 не менялось.
- `ModularDeviceSettingsScreen.kt`, `OpenSCQ30Root.kt`, `OpenSCQ30RootViewModel.kt`: #425 добавляет
  `setLiveEqualizer`/`setModularLiveEqualizer` и маршрут `ModularEqualizerPage`; #426 добавляет
  параметры/маршруты presets/profiles, пункты меню, карточку отзыва и сбор состояния в
  `OpenSCQ30Root`. Оба набора параметров и коллбэков нужно оставить; `ModularEqualizerPage` #425
  рисует только заводские пресеты/полосы, локальные профили #426 открываются отдельным пунктом
  «Мои профили» (их можно связать ссылкой на странице EQ при желании, не дублируя контролы).
- `ModularDeviceSettingsContent.kt`: категория `equalizerImportExport` больше не отбрасывается, а
  складывается в `localProfileEntries` для отдельной страницы; плоские/групповые списки прежних
  редакторов её не содержат.
- `StoredQuickPresets.kt`: добавлены методы `presets/save/toggleField/delete` в интерфейс
  `StoredQuickPresetLibrary`; обновлены `MigratedStoredQuickPresets` и тестовая
  `FakeStoredQuickPresetLibrary`. #425 этот файл не меняет.

## Ограничения и что не проверено

- Эмулятор `Pixel_8_Pro` (API 37, x86_64) отработал полный
  `:app:connectedX86_64DebugAndroidTest` с `-Pandroid.testInstrumentationRunnerArguments.uiTimeoutMillis=60000`:
  47 тестов, 0 падений; новый `ModularProfilesAndPresetsUiTest` — 6/6 (после первого прогона
  исправлены два дефекта самого теста: повторный `setContent` разделён на два теста, в RU-тесте
  заголовок и пункт меню «Мои профили» разведены по `onAllNodesWithText`). AVD после прогона
  остановлен. Существующий `ModularDeviceSettingsScreenUiTest` проверяет отсутствие inline-импорта
  в общем редакторе EQ.
- Подписанное обновление APK поверх 1.x (1.0.2 и др.), физический телефон/наушники и реальный
  RFCOMM-провод остаются в #276; здесь только синтетическая фикстура и виртуальный A3954.
- В instrumentation-прогоне проверены буфер обмена (вставка с предпросмотром и копирование экспорта),
  бонус-карточка результата, сохранение/удаление/экспорт; системные диалоги выбора файла
  (`CreateDocument`/`OpenDocument`) и chooser шаринга требуют ручной проверки на устройстве (#276),
  как и подписанное обновление.
- `quick-preset.slot-config` UI относится к #430 и остаётся `gap`; уведомления/виджеты/плитка не
  переделывались (#430).
- Самопроверка не является независимым ревью; независимое ревью и приёмка организуются
  координатором отдельно.
