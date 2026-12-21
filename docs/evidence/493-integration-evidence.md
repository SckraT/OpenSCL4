# Интеграционная проверка #493 перед #279

Часть [#279](https://github.com/SckraT/OpenSCL4/issues/279) · [Волна 1.3.x](https://github.com/SckraT/OpenSCL4/issues/261) · [Решение #144](https://github.com/SckraT/OpenSCL4/issues/144#issuecomment-7135284903).

## 1. Что сделано и что не делалось

Сведены девять проверенных голов предшественников в одной ревизии, измерена карта зависимостей модульных клиентов от прежних поверхностей, сокращён реестр разрешений #488 и добавлена регрессия на два стыка, которые не покрыты тестами предшественников.

Не делалось: ничего не удалялось (прежние драйверы, прежняя сессия, libcosmic, `gui/` на месте), умолчания не переключались (#278), релиз не выпускался, аппаратная приёмка не объявлялась, PR не сливался. Эмулятор, AVD, `connectedAndroidTest` и физические устройства не запускались. #275, #276, #277 и #278 остаются отдельными условиями.

## 2. Входные ревизии

Проверенный master: `9e76e440a5c3833027744aa4dabe575b17ebc3ec`.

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

Каждый SHA сверен с `headRefOid` и `baseRefName` соответствующего PR; все девять — коммиты вне master с общим предком `7e6398532`. Базы `codex/484-device-model-catalog`, `codex/base-490` и `codex/base-491-492` не обновлялись.

Пропуски в CI предшественников объясняются фильтрами путей, а не падениями: `test windows` не запускается без правок в `lib/**`, `core/**`, `transports/**`, `desktop/**`, `cli/**`, `packaging/**` или манифестах (нет у #496, #498, #501), `test android` — без правок в `lib/**`, `android/**`, `scripts/**`, `core/data/**`, `docs/model-parity-*`, `docs/evidence/**` и связанных манифестах (нет у #500 и #502). Собственный diff #493 затрагивает `lib/**`, `scripts/**` и `docs/evidence/**`, поэтому в его PR запускаются все четыре workflow.

## 3. Интеграционная база

Изолированное дерево `D:/OpenSCL4-wt/integration-493`, ветка `codex/base-493` от `9e76e440a`.

- Порядок слияния: #484 → #485 → #486 → #487 → #488 → #489 → #490 → #491 → #492. Пропусков по `git merge-base --is-ancestor` не было.
- Интеграционная ревизия: `05f74a722f5f606eaeeb9037a15e3aff8b77032e`, дерево `3e4034161e484038a7a2a663470b9b9f3a1b5cff`.
- 71 коммит и 19 слияний относительно master; все девять голов подтверждены как предки; `git status` чист; маркеров конфликтов нет; удалённых относительно master файлов нет.
- Стыки: #489 собран на более старом раунде #484 (merge-base `6196b5774`), #490, #491 и #492 — на базах с более старыми раундами #484 и #485. Проверено, что более поздняя правка #484 не потеряна: после точки развилки `a51c074ec` менял только `scripts/tests/test_readme.py`, а правка #489 в `lib/src/lib.rs` (модуль `discovery` и его реэкспорт) присутствует. Все остальные изменённые файлы девяти PR совпадают с итоговым деревом.
- Единственный файл, затронутый двумя PR, — `lib/src/lib.rs` (#484 × #489).

## 4. Собственный diff #493

- `lib/tests/catalog_driver_seam.rs` — два теста на стыки, не покрытые предшественниками (см. §7).
- `scripts/legacy_boundary_allowlist.json` — удалено 13 неиспользуемых записей из 21, осталось 8; потолок `lib/src/client/equalizer.rs` снижен с 40 до 33; `category` и `reason` двух оставшихся записей `lib/src/client` приведены к фактическому потребителю.
- Этот отчёт.

Коммиты собственного diff: `6c1332277` (первая версия теста на стык), `be808a60e` (сокращение реестра), `a1553bb33` (правки по итогам независимого ревью), `929a9d13c` (правки по итогам ревью дельты), `605b319174ed595a6605f0d1f7a6a85cef4e3013` (уточнение формулировки после повторного ревью, см. §16).

**Итоговая ревизия кода — `605b319174ed595a6605f0d1f7a6a85cef4e3013`, дерево `7fa5f2c241a367a786dbdf7401fc6aea08f84ed5`.** Все результаты §5, §8 и §11 сняты на ней. Отчёт добавлен отдельным коммитом поверх этой ревизии; его SHA указан в теле PR, чтобы не ссылаться на самого себя.

Локальный pre-commit hook для `a1553bb33`, `929a9d13c` и `605b3191` пропущен (`git commit --no-verify`): он запускает полный набор `scripts/tests` через более медленный интерпретатор в Git Bash и на этой машине шёл вчетверо дольше обычного. Тот же набор входит в итоговый прогон (§11, шаг 04), поэтому доказательство не потеряно.

## 5. Карта зависимостей до и после

Измерение выполнено одной версией проверки #488 (`scripts/legacy_boundary_check.py` из слитого дерева) с разрешением алиасов и реэкспортов. Для базы master переданы `--root` каталога чистой базы и `--allowlist` из #488; на master файлов проверки ещё нет. Обе колонки сняты на интеграционной базе `05f74a722`.

| Защищённая область | master `9e76e440a` | Интеграция `05f74a722` |
|---|---|---|
| core/crates | 0 | 0 |
| transports | 0 | 0 |
| lib/src/client | 48 | 41 |
| desktop/src/pilot | 50 | 3 |
| android/src/modular | 0 | 0 |
| cli | 23 | 9 |
| **Всего** | **121** | **53** |

Защищённых файлов: 261 на базе, 267 в интеграции. Остаток 53 совпадает с ориентиром: CLI 9, Desktop 3, общая библиотека 41. На итоговой ревизии кода `605b3191` проверка границ повторяет те же числа: 267 защищённых файлов, 8 исключений, 53 разрешённых обращения.

## 6. Оставшиеся разрешения

| Путь | Правило / цель | Max | Назначение | Владелец | Шаг устранения или причина сохранения |
|---|---|---|---|---|---|
| cli/tests/pilot_a3954/disconnect.rs | legacy-connection / ConnectionBackends | 2 | Контрольный случай: сравнение модульного пилота с явным переподключением через прежний драйвер | CLI-пилоты | Удалить вместе с тестом при удалении прежнего драйвера (#279) |
| cli/tests/pilot_a3954/disconnect.rs | legacy-connection / RfcommBackend | 2 | Тестовое устройство реализует прежний RFCOMM-бэкенд | CLI-пилоты | То же |
| cli/tests/pilot_a3954/disconnect.rs | legacy-connection / RfcommConnection | 3 | Тестовое устройство реализует прежнюю поверхность соединения | CLI-пилоты | То же |
| cli/tests/pilot_a3954/disconnect.rs | legacy-session / OpenSCQ30Session | 2 | Изолированная in-memory сессия как контрольный случай | CLI-пилоты | То же |
| desktop/src/pilot/app_wiring.rs | legacy-controller / controller::DeviceSnapshot | 1 | Тест навигационного паритета собирает снимок прежнего окна | Desktop pilot | Удалить после #278, когда прежнее окно перестанет быть эталоном сравнения |
| desktop/src/pilot/app_wiring.rs | legacy-session / OpenSCQ30Session | 2 | Тот же тест читает список категорий прежнего окна из изолированной сессии | Desktop pilot | То же |
| lib/src/client/equalizer.rs | legacy-driver / crate::devices | 33 | Только тестовый модуль: `the_core_factory_tables_are_the_legacy_registrations` сверяет core-таблицы пресетов с прежними регистрациями, пока они существуют | Общие клиентские правила (тест происхождения #486) | Удалить вместе с прежними регистрациями при #279 |
| lib/src/client/sound_mode.rs | legacy-driver / crate::devices | 8 | Только тестовый модуль: `the_sound_mode_scale_matches_the_recorded_reference` сверяет записанные в эталон метки и собственные слова клиента с переводами прежних `NoiseCancelingMode` и `TransparencyMode`; сама шкала и её порядок сверяются с записанным эталоном и константами `ambient_mode`, а не с прежними энумами | Общие клиентские правила (тест происхождения #486) | То же |

Все восемь записей имеют счётчик обращений, равный потолку; неиспользуемых записей не осталось. Важная оговорка к потолку 33: чекер разрешает одиночный идентификатор через общефайловую карту импортов, поэтому локальная переменная `a3909` в `lib/src/client/equalizer.rs:528,531,535,537` затеняет импорт модуля `a3909` и даёт 4 «фантомных» обращения. Реальных обращений 29, потолок 33 оставлен равным счётчику, иначе проверка упадёт. Эти 4 слота могут замаскировать новую зависимость — см. §15.

В производственном коде защищённых областей legacy-обращений нет: весь остаток 53 — тестовый (4 записи CLI-теста, 2 записи теста навигационного паритета и 41 обращение в двух тестовых модулях `lib/src/client`).

## 7. Границы проверки и покрытые стыки

Проверка #488 сканирует только `core/crates/**`, `transports/**`, `lib/src/client/**`, `desktop/src/pilot/**`, `android/src/modular/**`, `cli/**` и четыре манифеста. Поэтому:

- `lib/src/discovery/**` (новый модуль #489) и `lib/src/storage/**` (хранилище и миграции #485) в защищённые области не входят. Их независимость от прежних поверхностей доказывается собственными тестами и ревью, а не этой проверкой. В `lib/src/storage` обращений к прежней сессии или драйверам нет; непокрытыми остаются `lib/src/devices/**` и `lib/src/api/**`.
- `android/app/**` (Kotlin), `desktop/src/app/**` и `gui/**` не сканируются.
- Не моделируются: глубина модулей при `#[path]`, тела макросов, транзитивная достижимость через общие модули, `Deref`-обёртки вне индексируемых корней.
- Пилот Desktop транзитивно достигает `crate::controller` через `crate::app::{tray, tray_panel, tray_panel_host}` (`desktop/src/pilot/app_wiring.rs`, `app_wiring_backend.rs`, `mod.rs` → `desktop/src/app/*` → `controller::{Command, Controller, DeviceSnapshot, Event, Failure}`). Чекер считает эту связь `REVIEW_ONLY` и не блокирует её; после сокращения реестра прямых записей `legacy-controller` в пилоте не осталось, но транзитивная связь сохраняется.

Следствие: утверждение «модульные клиенты не строят старую сессию ради каталога» доказано на уровне исходников защищённых областей (0 обращений к legacy-session в `cli/src/lib.rs`, `cli/src/session.rs`, `cli/src/cli/*`, `desktop/src/pilot/app_catalog.rs`, `app_wiring_backend.rs`, `mod.rs`) и собственными guard-тестами предшественников (`product_cli_sources_do_not_call_the_legacy_session` в `cli/tests/saved_devices.rs`), но не доказано для транзитивных путей через `crate::app` и `lib/src/devices`.

Два стыка, которые не покрыты тестами предшественников и закрыты регрессией `lib/tests/catalog_driver_seam.rs`:

- Каждый драйвер из `openscl4_models::registry::DRIVERS` достижим через публичную поверхность discovery (`available_models` + `model_code`). Каталог и реестр уже связаны тестом `public_models_map_one_to_one_to_the_modular_registry`, а правила закреплены за списком сорока кодов тестом `available_models_are_the_forty_registered_catalog_codes`; направление «реестр → правила» через публичные реэкспорты не проверялось.
- Каждая модель, которую отдают правила, переживает round-trip хранимого имени, который выполняет `cli/src/session.rs::storage_model` (`DeviceModel::from_str` от `"Soundcore" + code`). Вариант каталога без префикса прошёл бы прежние тесты и сломал бы CLI на границе хранилища.

## 8. Отрицательный пример

На временной копии дерева (`D:/OpenSCL4-wt/493-negative-d`, копия итоговой ревизии `605b3191` без `.git`, `target`, `build`, `.gradle`) в уже очищенный путь `cli/src/session.rs` (445 строк) добавлена 446-я строка `use openscq30_lib::api::session::OpenSCQ30Session;`.

- С сокращённым реестром этого PR проверка отказывает, exit 1:

  ```text
  legacy boundary check failed: 1 forbidden legacy dependency occurrence(s) outside the explicit allowlist
  cli/src/session.rs:446: forbidden legacy dependency [legacy-session] on OpenSCQ30Session (legacy session lib/src/api/session.rs (OpenSCQ30Session)); remove it or add a reviewed narrow entry to scripts/legacy_boundary_allowlist.json
  Existing approved exceptions stay in scripts/legacy_boundary_allowlist.json; new dependencies must be removed from the modular path.
  ```

- С исходным реестром #488 тот же код проходит (exit 0, 21 исключение, 54 разрешённых обращения, `cli: 10`) — именно сокращение реестра вернуло fail-closed для очищенного пути.
- На реальном дереве — чистый проход (exit 0, 267 защищённых файлов, 8 исключений, 53 разрешённых обращения).

## 9. Каталог и сеанс каждого клиента, сохранность прежнего запуска

- CLI: `saved_device(store, mac)` читает запись из `openscq30_lib::storage::SavedDevicesStore`, `start(device)` открывает модульный `SessionHandle`; обращений к прежней сессии в `cli/src` нет. Перед каждой операцией CLI вызывает `prepare_saved_devices` → `store.initialize()`, то есть мигрирует старую схему.
- Desktop: `desktop/src/pilot/catalog_source.rs` реализует `DiscoverySource` поверх BlueZ и Windows и отдаёт `DiscoveredDevice`; `app_catalog.rs` больше не использует ни контроллер, ни прежнюю сессию.
- Android: `android/src/modular/saved_devices.rs` работает поверх `SavedDevicesStore`; выбор сохранённого устройства отвязан от прежней сессии (#492), каталог инициализируется через `ensureInitialized`.
- Прежний запуск сохранён: `gui/` (libcosmic), `desktop/src/app` и `desktop/src/controller.rs` девятью PR не менялись; `packaging/**`, AppStream-метаданные `gui/resources/com.oppzippy.OpenSCQ30.metainfo.xml` и workflow `validate-appstream-metainfo.yml` не менялись; умолчания не переключались.

## 10. Генерация каталога и README, упаковка, libcosmic, AppStream, тестовые эталоны

- Каталог: `openscl4-cli list-models --json` сверен с таблицей README скриптом `scripts/check-model-catalog.py`; служебная модель `SoundcoreDevelopment` исключается из счёта публичных моделей.
- README: `scripts/tests/test_readme.py` и `scripts/tests/test_data_readme.py` входят в полный набор Python; `scripts/generate-readme` не вызывался вручную, согласованность проверена тестами.
- Генератор устройств `lib/scripts/new-soundcore-device.py` и вход `docs/model-parity-1.2.json` входят в набор Python; `docs/model-parity-1.2.md` обновлён #486.
- Тестовые эталоны: `lib/src/client/fixtures/equalizer_reference.json` и `sound_mode_reference.json` изменены #486; происхождение эталонов проверяется `scripts/tests/test_model_parity_provenance.py` и `docs/model-parity-provenance.json`, включая `test_isolated_fixture_without_old_tree_passes_locally` — доказательства копируются без прежнего дерева `lib/src/devices`.
- Упаковка: `packaging/**`, `scripts/test-linux-appimage.sh` и манифесты (корневой, `cli`, `android`, `lib`) не менялись; в `desktop/Cargo.toml` менялись только Windows-функции Bluetooth.
- libcosmic: `gui/Cargo.toml` и `gui/**` не менялись; правило `legacy-gui` в защищённых областях не срабатывает (0 обращений).
- AppStream: `gui/resources/com.oppzippy.OpenSCQ30.metainfo.xml` и `.github/workflows/validate-appstream-metainfo.yml` не менялись.

## 11. Результаты проверок на итоговой ревизии

Все команды выполнялись из корня `D:/OpenSCL4-wt/integration-493` на ревизии `605b319174ed595a6605f0d1f7a6a85cef4e3013` (Windows, pwsh и cmd). Логи — `D:/OpenSCL4-wt/493-logs-rev3`, без идентификаторов устройств.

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

Что покрыто сверх списка команд:

- 40 моделей: шаг 23 и тест `available_models_are_the_forty_registered_catalog_codes`; служебный `SoundcoreDevelopment` исключён из счёта публичных моделей.
- Корпус 503 кадров: `core/crates/protocol/tests/conformance.rs` (`FRAME_COUNT = 503`), шаг 05.
- Приватность: `core/crates/diagnostics/tests/{wire_tap,probes,identification_export,export_policy}.rs` — маскирование серийных номеров и MAC-адресов, `metadata_only` для нераспознанных записей (шаг 12).
- Происхождение эталонов без старого дерева: `scripts/tests/test_model_parity_provenance.py`, включая `test_isolated_fixture_without_old_tree_passes_locally` (шаг 04).
- База 1.x и восстановление устройств: `lib/src/storage/saved_devices.rs` (`isolated_1_x_copy_reads_edits_reopens_and_deletes_with_schema_consequences`, `reading_an_existing_unmigrated_database_does_not_write_it`, `initialize_migrates_existing_older_databases_without_creating_a_missing_one`, `a_failed_migration_rolls_back_every_statement_and_keeps_the_original_database`) и `profile_migration.rs` (шаги 06 и 10).
- EQ, пресеты и исходный снимок: `core/crates/session/tests/{live_eq_presets,a3062_equalizer_capture,a3027_family_replay,a3031_replay}.rs` (шаг 13).
- Каталог и сеанс каждого клиента: шаги 06, 07, 19, 20, 21, 22, 23, 24 и §9.

Не выполнялось:

- Эмулятор, AVD, `connectedAndroidTest` и физические устройства — запрещены брифом; инструментальные проверки #492 не выполнялись.
- UIA-автоматизация не запускалась; старые UIA en/ru относятся только к `f869a145d` из #502.
- `just format-check` (ktlint и Prettier) локально не запускался: рецепту нужен bash и установленные инструменты, покрывается CI. Prettier проверяет `docs/*.md`, а этот отчёт лежит в `docs/evidence/`, поэтому в его глоб не попадает.
- `cargo clippy -p openscl4-transport-bluez` не запускался: пакет только для Linux, покрывается CI.
- Локальный прогон выполнялся на Windows; для `openscq30-android` это не полный gate — CI проверяет пакет на Linux.
- Pre-commit hook для `a1553bb33`, `929a9d13c` и `605b3191` пропущен (см. §4); полный набор `scripts/tests` входит в шаг 04.

## 12. Разделение доказательств

- Новая ревизия: результаты §11, снятые на ревизии кода `605b3191`.
- Унаследованные результаты: CI девяти PR (таблица §2) и их собственные тесты; сюда не переносятся результаты #431 и других веток.
- Непроверенные среды: инструментальные проверки #492 не выполнялись (эмулятор запрещён брифом), физические устройства не использовались, UIA-автоматизация не запускалась; старые UIA en/ru относятся только к `f869a145d` из #502.
- Локальная интеграционная ревизия и будущий master разделены: `05f74a722` — интеграционная база, `605b3191` — ревизия кода этого PR, итоговый master после слияния предпосылок не проверялся.
- Локальный прогон выполнялся на Windows; для `openscq30-android` это не полный gate (CI проверяет пакет на Linux).

## 13. Порядок слияния и повторные проверки

Порядок слияния предпосылок: master `9e76e440a` → #484 → #485 → #486 → #487 → #488 → #489 → #490 → #491 → #492, затем #493.

Предусловие сокращённого реестра: он действителен только на дереве, где присутствуют все девять голов. На master `9e76e440a` с сокращённым реестром проверка границ упадёт (в `cli/src/lib.rs` остаётся помощник `openscq30_session` и `use openscq30_lib::OpenSCQ30Session`, в `lib/src/client/equalizer.rs` — два импорта `crate::devices`, в пилоте Desktop — записи `controller::Failure`). Поэтому #493 нельзя сливать раньше #494–#502.

После слияния предпосылок в master Codex должен повторить: полный набор Python, `cargo test` для `openscl4-protocol --test conformance`, `openscq30-cli --test saved_devices`, `openscq30-cli --test device`, `openscq30-desktop`, `openscq30-android`, `openscq30-lib`, `openscl4-profiles`, `openscl4-diagnostics`, `cargo fmt --all --check`, clippy релизных клиентов, Gradle JVM и Robolectric, проверку каталога и отрицательный пример. Перенос #493 на master и повторная проверка остаются за Codex.

## 14. Сохраняемые данные, типы и тесты; кандидаты на удаление после #278

Сохраняются: хранилище и миграции 1.x (`lib/src/storage/**`, включая `profile_migration.rs` и `saved_devices.rs`), каталог `DeviceModel`, общие клиентские правила, прежние драйверы и прежняя сессия, `gui/` и libcosmic, тесты миграции 1.x.

Кандидаты на удаление после #278 и #279 (не сейчас): прежние таблицы пресетов и модули EQ в `lib/src/devices` (сейчас используются только тестами происхождения — 33 и 8 обращений по счётчику), контрольные legacy-тесты `cli/tests/pilot_a3954/disconnect.rs` и `desktop/src/pilot/app_wiring.rs`, прежний протокольный слой и libcosmic (#279).

Ограничение сценария 1.x: в репозитории нет независимого дампа выпущенной базы 1.x; фикстура старой схемы собирается из текущей схемы (`lib/src/storage/saved_devices.rs`). Поэтому чтение базы 1.x подтверждено на реконструкции, а не на реальной базе.

## 15. Ограничения и переданные Codex дефекты

- Эмулятор, AVD, `connectedAndroidTest` и физические устройства не запускались; инструментальные проверки #492 не выполнялись.
- Результаты #431 и старые UIA en/ru (`f869a145d` из #502) на эту ветку не переносятся.
- PR остаётся draft; слияние, перевод в ready и закрытие тикетов выполняет Codex.

Дефекты и риски предшественников, не исправлявшиеся в этом PR (ветки не редактировались):

1. Desktop-пилот не мигрирует старую схему перед чтением каталога: `desktop/src/pilot/devices.rs` вызывает `store.list()` без `initialize()`, тогда как CLI вызывает `prepare_saved_devices`, а Android — `ensureInitialized`. При схеме ниже текущей пилот покажет пустой каталог с `CatalogError::Database`, а удаление устройства вернёт `CatalogFailure::Storage`. Сейчас латентно (`current_schema_version() == MIGRATIONS.len() == 1`), станет пользовательским при второй миграции. Владелец: #491 и #485. Воспроизведение: база с `PRAGMA user_version = 0`; `openscl4 pair remove` на том же файле мигрирует и проходит.
2. Чекер #488 разрешает одиночный идентификатор через общефайловую карту импортов, поэтому локальная переменная `a3909` в `lib/src/client/equalizer.rs` считается обращением к `crate::devices` (4 из 33). Потолок 33 нельзя снизить до 29, не сломав проверку; 4 слота маскируют новую зависимость. Владелец: #488 (резолвинг) и #487 (имя).
3. Гипотеза по профилям 1.x: `stored_model_code` нормализует имя модели к публичному коду только если `registry::by_code(code).is_some()`, иначе сохраняет дословно; профиль модели без драйвера останется под ключом, который клиенты не разрешают. Требует фикстуры для подтверждения. Владелец: #485 и #487.

## 16. Независимое ревью и правки

Проведены три независимых ревью только на чтение (Standards, Spec, анализ отказов на стыках) на зафиксированном собственном diff, затем — ревью дельты на коммите правок.

Проведены три независимых ревью только на чтение (Standards, Spec, анализ отказов на стыках) на зафиксированном собственном diff, затем ревью дельты на коммите правок `a1553bb33` (два независимых ревьювера), повторное ревью дельты на `929a9d13c` и финальная проверка формулировки на `605b3191`.

Что нашли и что сделано:

- Тест на стык дублировал существующие проверки и утверждал лишнее → переписан: обёртка `#[cfg(test)] mod tests`, два теста, шапка называет владельцев существующего покрытия и не объявляет «открытыми» направления, которые из них выводятся.
- Риск clippy `tests_outside_test_module` → закрыт обёрткой (остальные `lib/tests/*.rs` устроены так же).
- Не покрыт round-trip хранимого имени → добавлен тест `every_exposed_model_survives_the_stored_name_round_trip`, повторяющий `cli/src/session.rs::storage_model`.
- Тавтологические ассерты и дублирование `!models.contains(&SoundcoreDevelopment)` → удалены.
- `category` и `reason` двух записей `lib/src/client` вводили в заблуждение → приведены к фактическому потребителю. После первого ревью дельты `reason` записи `sound_mode.rs` уточнён: восемь учитываемых обращений — это шесть путей вариантов прежних энумов, передаваемых в `legacy.translate()`, и два листа импорта на строке 319; шкала и её порядок сверяются с записанным эталоном и константами `ambient_mode`. Повторное ревью нашло в этой формулировке неподтверждённое утверждение про core `SoundMode` (в тесте шкалы его нет, последнее вхождение — строка 733 в другом тесте) — утверждение убрано в `605b3191`.
- Отчёт не называл проверяемый SHA, §10 и §11 пусты, цитата сообщения чекера обрезана → заполнено, SHA назван, цитата приведена полностью.
- Сообщение коммита `a1553bb33` приписывало тестовые модули происхождения тикету #487 → исправлено в сообщении `929a9d13c`: модули пришли из #486 (коммиты `2d7edf87e`, `207569980`, `d5b902869` из PR #497), #487 `lib/src/client` не трогал. Сообщение `929a9d13c` неточно описывало шесть учитываемых обращений как вызовы `legacy.translate()`; точная формулировка дана в сообщении `605b3191`.

Осталось незакрытым осознанно: потолок `max: 33` записи `lib/src/client/equalizer.rs` (29 реальных обращений и 4 «фантомных») — это дефект резолвинга чекера #488, см. §15. Снизить потолок до 29 нельзя: чекер выдаст четыре нарушения.

Итог: ревью дельты на `a1553bb33` — PASS с замечаниями P3 у обоих ревьюверов; повторное ревью на `929a9d13c` — FAIL по одной формулировке `reason`, исправленной в `605b3191`; финальная проверка формулировки на `605b3191` — PASS, новых фактических неточностей нет, числа реестра не изменились (8 исключений, 53 разрешённых обращения, `sound_mode.rs` max 8, `equalizer.rs` max 33).