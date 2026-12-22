# Интеграционная проверка #493 перед #279

Часть [#279](https://github.com/SckraT/OpenSCL4/issues/279) · [Волна 1.3.x](https://github.com/SckraT/OpenSCL4/issues/261) · [Решение #144](https://github.com/SckraT/OpenSCL4/issues/144#issuecomment-7135284903).

## 1. Объём и решение владельца

Проверяем совместимость девяти подготовительных PR на одной базе. Изменения #493 охватывают запуск модульного Desktop с существующей базой, выбор ключа профиля в CLI, проверку каталога и сокращение исключений CI. Действующие пути сборки OpenSCL4 остаются в объёме. По решению владельца не дорабатываем временный интерфейс Pilot, не собираем libcosmic и не проверяем его упаковку и AppStream. Это ограничение приёмки, а не подтверждение их исправности.

Задачи #275, #276, #277 и #278 остаются отдельными условиями. Настройки запуска по умолчанию не менялись. Удаление прежнего протокола и GUI, выпуск релиза и аппаратная приёмка в #493 не входят.

## 2. Входные ревизии

Проверка начата с master `9e76e440a5c3833027744aa4dabe575b17ebc3ec`.

| Тикет | PR | SHA головы | Ветка | База PR | CI по SHA |
|---|---|---|---|---|---|
| #484 | #495 | `a51c074ec0eefd99e86e5621c5a70f0ebe553322` | codex/484-device-model-catalog | master | 7/7 — [lint](https://github.com/SckraT/OpenSCL4/actions/runs/50793737412), [test](https://github.com/SckraT/OpenSCL4/actions/runs/50793737394), [test windows](https://github.com/SckraT/OpenSCL4/actions/runs/50793737402), [test android](https://github.com/SckraT/OpenSCL4/actions/runs/50793737511) |
| #485 | #494 | `69cccdef05a60543c8b474a58d95abb3f9b8e96c` | codex/485-saved-devices-store | master | 7/7 — [lint](https://github.com/SckraT/OpenSCL4/actions/runs/50742315749), [test](https://github.com/SckraT/OpenSCL4/actions/runs/50742315738), [test windows](https://github.com/SckraT/OpenSCL4/actions/runs/50742315756), [test android](https://github.com/SckraT/OpenSCL4/actions/runs/50742315809) |
| #486 | #497 | `d5b9028697244e48089cc42dbf6fa392ba67f552` | codex/486-client-eq-sound-scale | master | 7/7 — [lint](https://github.com/SckraT/OpenSCL4/actions/runs/50760068496), [test](https://github.com/SckraT/OpenSCL4/actions/runs/50760068473), [test windows](https://github.com/SckraT/OpenSCL4/actions/runs/50760068502), [test android](https://github.com/SckraT/OpenSCL4/actions/runs/50760068476) |
| #487 | #496 | `42cc1e5b7a2bff8aae5d95573ba82c230ed254ce` | codex/487-parity-provenance | master | 6/6 — [lint](https://github.com/SckraT/OpenSCL4/actions/runs/50827780094), [test](https://github.com/SckraT/OpenSCL4/actions/runs/50827780141), [test android](https://github.com/SckraT/OpenSCL4/actions/runs/50827780054) |
| #488 | #498 | `dde2dcdde6f45075c7f1df7ad9f7a31caafd9108` | codex/488-legacy-boundary-check | master | 6/6 — [lint](https://github.com/SckraT/OpenSCL4/actions/runs/50831966267), [test](https://github.com/SckraT/OpenSCL4/actions/runs/50831966100), [test android](https://github.com/SckraT/OpenSCL4/actions/runs/50831966094) |
| #489 | #499 | `520cae7114a0ed1c9e8482eb0e1e5fff517b4bb5` | codex/489-bluetooth-discovery | codex/484-device-model-catalog | 7/7 — [lint](https://github.com/SckraT/OpenSCL4/actions/runs/50741480700), [test](https://github.com/SckraT/OpenSCL4/actions/runs/50741480672), [test windows](https://github.com/SckraT/OpenSCL4/actions/runs/50741480704), [test android](https://github.com/SckraT/OpenSCL4/actions/runs/50741480673) |
| #490 | #500 | `8f910f5ef7bb947fdaafcd2f45cbbca48012bfaf` | codex/490-cli-independent-catalog | codex/base-490 | 6/6 — [lint](https://github.com/SckraT/OpenSCL4/actions/runs/50759240541), [test](https://github.com/SckraT/OpenSCL4/actions/runs/50759240296), [test windows](https://github.com/SckraT/OpenSCL4/actions/runs/50759240843) |
| #491 | #502 | `5f536f4a79694c144a4f2ec907b8abef26cec575` | codex/491-desktop-catalog | codex/base-491-492 | 6/6 — [lint](https://github.com/SckraT/OpenSCL4/actions/runs/50841090529), [test](https://github.com/SckraT/OpenSCL4/actions/runs/50841090518), [test windows](https://github.com/SckraT/OpenSCL4/actions/runs/50841090858) |
| #492 | #501 | `e209e4c184c56a8e2240ff5b1d86eb77ce7cdcad` | codex/492-android-selection | codex/base-491-492 | 6/6 — [lint](https://github.com/SckraT/OpenSCL4/actions/runs/50794758052), [test](https://github.com/SckraT/OpenSCL4/actions/runs/50794755651), [test android](https://github.com/SckraT/OpenSCL4/actions/runs/50794755647) |

## 3. Интеграционная база

Ветка `codex/base-493` собрана в изолированном дереве от `9e76e440a`. Указанные SHA проверены как предки интеграционной ревизии.

- Порядок слияния: #484 → #485 → #486 → #487 → #488 → #489 → #490 → #491 → #492. Пропусков по `git merge-base --is-ancestor` не было.
- Интеграционная ревизия: `05f74a722f5f606eaeeb9037a15e3aff8b77032e`, дерево `3e4034161e484038a7a2a663470b9b9f3a1b5cff`.
- До собственных правок #493 над master было 71 коммит, включая 19 слияний. В этом дереве не было удалённых относительно master файлов или маркеров конфликтов.
- В #489 использована более ранняя версия #484 (merge-base `6196b5774`). В #490–#492 также использованы более ранние версии зависимостей. Проверено, что более поздняя правка #484 не потеряна: после точки развилки `a51c074ec` менял только `scripts/tests/test_readme.py`, а правка #489 в `lib/src/lib.rs` (модуль `discovery` и его реэкспорт) присутствует. Все остальные изменённые файлы девяти PR совпадают с итоговым деревом.
- Единственный файл, затронутый двумя PR, — `lib/src/lib.rs` (#484 × #489).

## 4. Ревизии проверки

- Предшественники проверялись каждый на своём SHA из §2.
- Первая локальная проверка кода #493 выполнена на `605b319174ed595a6605f0d1f7a6a85cef4e3013` (§11). С отчётом это `da1ee9989826251f64a97e99da64164220ef0951`. Прошли [Linux](https://github.com/SckraT/OpenSCL4/actions/runs/50871823129), [Windows](https://github.com/SckraT/OpenSCL4/actions/runs/50871823118), [Android](https://github.com/SckraT/OpenSCL4/actions/runs/50871823176) и [lint](https://github.com/SckraT/OpenSCL4/actions/runs/50871823120).
- Результаты после ревью относятся к дереву кода `5b28655b088c94f4161acd1024f7710a2b512873` (§12). SHA коммитов и CI после правок приведены в [PR #503](https://github.com/SckraT/OpenSCL4/pull/503). Будущий master требует отдельного прогона.

## 5. Карта зависимостей

На исходном master проверки #488 ещё нет. Обе исходные колонки измерены скриптом из интеграции с реестром #488 и соответствующим `--root`. Последняя колонка получена с сокращённым реестром #493.

| Область | master `9e76e440a` | База `05f74a722` | После ревью #503 |
|---|---:|---:|---:|
| core/crates | 0 | 0 | 0 |
| transports | 0 | 0 | 0 |
| lib/src/client | 48 | 41 | 37 |
| desktop/src/pilot | 50 | 3 | 3 |
| android/src/modular | 0 | 0 | 0 |
| cli | 23 | 9 | 9 |
| **Всего** | **121** | **53** | **49** |

Проверка охватывает 261 файл на master и 267 в интеграции. Сокращение с 53 до 49 отражает устранение четырёх ложных срабатываний. Локальная переменная `a3909_presets` больше не совпадает с именем импортированного модуля `a3909`. Фактических обращений к прежним драйверам в этом тесте осталось 29. При прежнем имени отдельное новое обращение тоже превышало лимит (34 из 33).

## 6. Оставшиеся разрешения

| Путь | Правило / цель | Max | Назначение | Владелец | Шаг устранения или причина сохранения |
|---|---|---|---|---|---|
| cli/tests/pilot_a3954/disconnect.rs | legacy-connection / ConnectionBackends | 2 | Контрольный случай: сравнение модульного пилота с явным переподключением через прежний драйвер | CLI-пилоты | Удалить вместе с тестом при удалении прежнего драйвера (#279) |
| cli/tests/pilot_a3954/disconnect.rs | legacy-connection / RfcommBackend | 2 | Тестовое устройство реализует прежний RFCOMM-бэкенд | CLI-пилоты | То же |
| cli/tests/pilot_a3954/disconnect.rs | legacy-connection / RfcommConnection | 3 | Тестовое устройство реализует прежнюю поверхность соединения | CLI-пилоты | То же |
| cli/tests/pilot_a3954/disconnect.rs | legacy-session / OpenSCQ30Session | 2 | Изолированная in-memory сессия как контрольный случай | CLI-пилоты | То же |
| desktop/src/pilot/app_wiring.rs | legacy-controller / controller::DeviceSnapshot | 1 | Тест навигационного паритета собирает снимок прежнего окна | Desktop pilot | Удалить после #278, когда прежнее окно перестанет быть эталоном сравнения |
| desktop/src/pilot/app_wiring.rs | legacy-session / OpenSCQ30Session | 2 | Тот же тест читает список категорий прежнего окна из изолированной сессии | Desktop pilot | То же |
| lib/src/client/equalizer.rs | legacy-driver / crate::devices | 29 | Только тестовый модуль: `the_core_factory_tables_are_the_legacy_registrations` сверяет core-таблицы пресетов с прежними регистрациями, пока они существуют | Общие клиентские правила (тест происхождения #486) | Удалить вместе с прежними регистрациями при #279 |
| lib/src/client/sound_mode.rs | legacy-driver / crate::devices | 8 | Только тестовый модуль: `the_sound_mode_scale_matches_the_recorded_reference` сверяет записанные в эталон метки и собственные слова клиента с переводами прежних `NoiseCancelingMode` и `TransparencyMode`. Сама шкала и её порядок сверяются с записанным эталоном и константами `ambient_mode`, а не с прежними энумами | Общие клиентские правила (тест происхождения #486) | То же |

Из 21 исключения удалены 13 неиспользуемых. У всех восьми оставшихся фактическое число обращений равно лимиту. Все 49 прямых обращений из таблицы находятся в тестах.

## 7. Что проверяет автоматизация

Проверка #488 сканирует `core/crates/**`, `transports/**`, `lib/src/client/**`, `desktop/src/pilot/**`, `android/src/modular/**` и `cli/**`. В этой ревизии проверяются 13 манифестов Cargo, включая четыре фиксированных и манифесты крейтов ядра и транспортов.

- `lib/src/discovery/**`, `lib/src/storage/**`, `lib/src/devices/**` и `lib/src/api/**` не входят в область сканирования. Для обнаружения устройств и хранилища отдельно проверены тесты и точки вызова.
- `android/app/**` (Kotlin), `desktop/src/app/**` и `gui/**` не сканируются.
- Не моделируются: глубина модулей при `#[path]`, тела макросов, транзитивная достижимость через общие модули, `Deref`-обёртки вне индексируемых корней.
- Вне тестов прямых обращений к старому контроллеру в защищённой части Desktop не найдено. В тесте навигации остался один `controller::DeviceSnapshot`. Путь через `crate::app::{tray, tray_panel, tray_panel_host}` остаётся предметом ручной проверки.

Проверки на границах модулей дополняют друг друга.

- `lib/tests/catalog_driver_seam.rs` проверяет, что каждый зарегистрированный драйвер доступен через публичный каталог.
- `lib/src/discovery/tests.rs` уже проверяет разбор имён с префиксом `Soundcore`. Тест `cli/src/session.rs::tests::every_public_driver_selects_its_own_stored_profile_model` дополнительно проводит все 40 моделей через `registry::by_code`, настоящую `storage_model` и `stored_model_code`, сопоставляя ключи с каталогом.
- `lib/tests/profile_migration.rs::maps_known_storage_model_names_to_their_public_code_and_keeps_other_keys` проверяет сохранение неизвестных ключей и значений EQ без преобразования. Это не обещает управление моделью без драйвера.

## 8. Отрицательные проверки

На копии `605b3191` добавление `use openscq30_lib::api::session::OpenSCQ30Session.` в `cli/src/session.rs` проходило с исходными 21 исключением #488 и отклонялось с восемью исключениями #493.

После ревью содержимое двух файлов подменено в памяти при вызове `legacy_boundary_check.check`. Тот же импорт в CLI вызвал нарушение `legacy-session`, а добавление `use crate::devices::soundcore::a3909 as additional_model.` в `lib/src/client/equalizer.rs` вызвало `legacy-driver` (30 из 29). Без подмены проверка прошла.

## 9. Устройства, профили и исходный снимок

- CLI использует `prepare_saved_devices` и `SavedDevicesStore`. Для удаления служит подкоманда `paired-devices remove`. Модульная сессия открывается при работе с выбранным устройством.
- В Desktop основное окно сначала получает право на запуск для каталога настроек. Импорт профилей предшествует обновлению схемы. Обычное чтение списка не требует записи. При `UnmigratedSchema` хранилище обновляет старую схему и отказывает более новой. Если в базе версии 0 ещё нет таблиц, после успешной подготовки повторяется импорт, завершившийся ошибкой SQLite. Отсутствующий файл не создаётся. Ошибка маркера, чтения сохранённого снимка, записи или хранилища блокирует автоматическое обновление при запуске. Для обычного удаления достаточно одной транзакции. Только при `UnmigratedSchema` выполняются подготовка и одна повторная попытка удаления.
- Android использует `android/src/modular/saved_devices.rs` и `ensureInitialized`. Kotlin и UniFFI в правках #493 не менялись.
- В `lib/src/storage/saved_devices.rs` тест `isolated_1_x_copy_reads_edits_reopens_and_deletes_with_schema_consequences` проверяет изолированную копию и исходный файл. Тест `keeps_profiles_presets_and_the_retained_snapshot_through_repeat_runs_and_errors` сверяет профили EQ, пресеты и байты сохранённого снимка после повторных запусков и ошибок. Фикстура реконструирована. Дампа реальной пользовательской базы 1.x нет.

## 10. Каталог, сборка и эталоны

- Каталог формирует `openscl4-cli list-models --json`. Скрипт `scripts/check-model-catalog.py` сравнивает его с README без служебной модели. Скрипт `scripts/generate-readme` запущен через Git Bash во временном каталоге с шаблонами и Prettier 3.9.10. Обе версии README совпали с репозиторием после нормализации переводов строк. Сверены 40 публичных моделей.
- Генератор `lib/scripts/new-soundcore-device.py` проверен отдельно на временной копии. Для синтетической A9999 созданы модуль и вариант в `lib/src/device_model.rs`. Это проверка генерации, без компиляции новой модели.
- Эталоны `lib/src/client/fixtures/equalizer_reference.json` и `sound_mode_reference.json` читает Rust через `include_str!`. Их сверяют `the_core_factory_tables_are_the_recorded_reference`, `the_page_factory_presets_match_the_recorded_client_reference` и `the_sound_mode_scale_matches_the_recorded_reference`. Тесты Python в `test_model_parity_provenance.py` проверяют отдельно матрицу и реестр происхождения.
- Действующие пути Windows проверяются сборкой клиентов, тестами `entrypoint`, `command_name` и сценарием изолированной базы. Набор Python включает `test_release.py`. Проверки сценариев упаковки не означают выпуск или установку пакетов.

## 11. Унаследованный прогон до ревью

Эти 25 шагов выполнялись на Windows на `605b3191`. Для трёх ранних коммитов был пропущен локальный pre-commit. Полный набор Python входил в шаг 04. Состав тестов и счётчики здесь исторические.

| Шаг | Команда | Результат | Время |
|---|---|---|---|
| 01 | `python -B scripts/legacy_boundary_check.py --check` | exit 0 — 267 защищённых файлов, 8 исключений, 53 разрешённых обращения (cli 9, desktop/src/pilot 3, lib/src/client 41, core/crates 0, transports 0, android/src/modular 0) | 11 с |
| 02 | `python -B scripts/model_parity_surfaces.py --check` | exit 0 — model parity surface gate: green | 2 с |
| 03 | `python -B scripts/model_parity_android.py --check --strict` | exit 0 — android parity inventory: green in A6 strict mode | 1 с |
| 04 | `python -B -m unittest discover -s scripts/tests` | exit 0 — Ran 467 tests, OK | 367 с |
| 05 | `cargo test --locked -p openscl4-protocol --test conformance` | exit 0 — 1 тест, корпус 503 кадров | 1 с |
| 06 | `cargo test --locked -p openscq30-cli --test saved_devices` | exit 0 — 7 тестов | 1 с |
| 07 | `cargo test --locked -p openscq30-cli --test device` | exit 0 — 63 теста | 124 с |
| 08 | `cargo test --locked -p openscq30-desktop` | exit 0 — 756 тестов в 10 наборах | 252 с |
| 09 | `cargo test --locked -p openscq30-android` | exit 0 — 254 теста | 58 с |
| 10 | `cargo test --locked -p openscq30-lib` | exit 0 — 504 теста в 10 наборах, 2 игнорируются | 73 с |
| 11 | `cargo test --locked -p openscl4-profiles` | exit 0 — 20 тестов | 10 с |
| 12 | `cargo test --locked -p openscl4-diagnostics` | exit 0 — 57 тестов в 7 наборах | 9 с |
| 13 | `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock -p openscl4-transport-windows` | exit 0 — 1529 тестов в 73 наборах | 76 с |
| 14 | `cargo fmt --all --check` | exit 0 | 3 с |
| 15 | `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets -- -D warnings` | exit 0 | 191 с |
| 16 | `cargo clippy --locked -p openscl4-transport -p openscl4-protocol -p openscl4-transport-mock -p openscl4-models -p openscl4-session -p openscl4-profiles -p openscl4-diagnostics --all-targets -- -D warnings` | exit 0 | 11 с |
| 17 | `cargo clippy --locked -p openscq30-cli --all-targets -- -D warnings` | exit 0 | 24 с |
| 18 | `cargo test --locked -p openscq30-lib --test catalog_driver_seam` | exit 0 — 2 теста | 1 с |
| 19 | `cargo test --locked -p openscq30-desktop --test entrypoint` | exit 0 — 6 тестов | 4 с |
| 20 | `cargo test --locked -p openscq30-cli --test command_name` | exit 0 — 4 теста | 2 с |
| 21 | два сценария #491, `OPENSCL4_PILOT_TEST_DISCOVERY=A3062` | exit 0 — 2 теста | 4 с |
| 22 | те же два сценария #491, `OPENSCL4_PILOT_TEST_DISCOVERY=A3005` | exit 0 — 2 теста | 3 с |
| 23 | `cargo run --locked -p openscq30-cli --bin openscl4-cli -- list-models --json` и `python -B scripts/check-model-catalog.py` | exit 0 — 40 public models match README.md | 42 с |
| 24 | `cargo test --locked -p openscq30-cli --test pilot_*` (19 целей) | exit 0 — 106 тестов в 19 наборах | 107 с |
| 25 | `android/gradlew.bat :buildSrc:test :app:generate-uniffi-bindings-debug-x86_64 :app:testX86_64DebugUnitTest` | exit 0 — BUILD SUCCESSFUL, 708 JVM-тестов и 20 Robolectric, 0 падений | 369 с |

## 12. Повторная проверка

Сравнение с базой ограничено сопоставимыми проверками. На `9e76e440a` прошли [Linux](https://github.com/SckraT/OpenSCL4/actions/runs/50788830797), [Android](https://github.com/SckraT/OpenSCL4/actions/runs/50788830708) и [lint](https://github.com/SckraT/OpenSCL4/actions/runs/50788830985). Отдельного результата Windows на этом SHA нет. Для сравнения локально на Windows запущена одна команда `python -B -m unittest discover -s scripts/tests` на обоих деревьях. На master прошли 307 тестов, на `8c96b353f` 467. Дополнительные тесты появились в подготовительных PR. Полный набор из §11 на master не повторялся.

1. На `da1ee9989` с новой регрессией `loading_an_existing_empty_database_prepares_it_for_saved_devices` получен `SavedDevices(Database)`. После правки на `8c96b353f69def764b7a98944ca9d94614bee5f7` прошли 84 теста CLI, 704 Desktop и 457 lib (`cargo test --locked -p openscq30-cli -p openscq30-lib -p openscq30-desktop --lib`). Ещё 98 тестов прошли в целях `conformance` (503 кадра), `command_name`, `device`, `saved_devices`, `entrypoint`, `catalog_driver_seam` и `profile_migration`.
2. При независимом ревью исправлены лишняя эксклюзивная блокировка при удалении и изменение исходной схемы при ошибке маркера. Повторное ревью логики `f973b612` подтвердило исправления. Границу автоматической миграции уточнили в комментарии и имени теста. Сценарий с неподдерживаемым маркером проверяет исходный файл и успешный запуск после исправления маркера.
3. На `f973b612173835768b84e61526773a1034f28b2f` прошли 52 целевых теста. Проверены группы `pilot::devices`, `pilot::app_catalog`, `pilot::migration`, получение права на запуск, выбор модели CLI, эталоны EQ и режимов, сохранность данных, откат и отказ будущей схеме. Прошли `cargo fmt --all --check` и `cargo clippy --locked -p openscq30-lib -p openscq30-cli -p openscq30-desktop --all-targets -- -D warnings`. Сборочный скрипт Slint предупреждает о наследовании `TrayPanel` от `Rectangle`.
4. Повторные `legacy_boundary_check.py --check`, `model_parity_surfaces.py --check`, `model_parity_android.py --check --strict` прошли. Проверены оба отказа из §8. Результаты CI доступны на вкладке Checks в PR.

Эмулятор, AVD, `connectedAndroidTest`, UIA и физические устройства не запускались. Результаты #431 и предыдущих UIA-прогонов не переносятся.

## 13. Порядок слияния

Сначала сверить актуальные головы PR и их базы. Влить #495 → #494 → #497 → #496 → #498 → #499 → #500 → #502 → #501 с учётом зависимостей. Затем перенести только изменения #503 относительно `05f74a722` на итоговый master. Прямое слияние в служебную ветку не обновляет master.

После переноса повторить проверку предков и итогового дерева, §8, проверку границ и обе матрицы, Python, корпус 503 кадров, миграции и сохранность снимка, тесты lib, CLI, Desktop, Android, диагностики и профилей, каталог, форматирование, Clippy и CI для итоговой ревизии. Если головы изменились, проверить дельту отдельно.

## 14. Что сохранить при #279

Сохраняются `lib/src/storage/**`, миграции и данные 1.x, `DeviceModel`, правила обнаружения и общие клиентские правила, модульный путь окна, каталог и привязки Slint, виртуальные сценарии, независимые эталоны и проверки миграций.

После #278 отдельно проверить потребителей каждой удаляемой части.

- Прежние драйверы всё ещё используют свои таблицы EQ. Например, `lib/src/devices/soundcore/a3909/modules/equalizer.rs` вызывает `equalizer_settings()`. Счётчики 29 и 8 относятся только к тестам EQ и звуковых режимов в защищённой области. Удалять прежние реализации можно вместе с последними потребителями, сохранив независимые проверки.
- В `desktop/src/pilot/app_wiring.rs` кандидат на замену — сравнительный код вокруг `release_navigation()`. Сам файл и каталог `desktop/src/pilot/` содержат рабочий модульный клиент. В `cli/tests/pilot_a3954/disconnect.rs` отделить контрольный сценарий прежней сессии от проверок модульного переподключения.
- Старый контроллер, прежний протокол, libcosmic и временный стенд рассматриваются отдельно в #279. Этот отчёт не разрешает их удаление.
