# R7. Привязка основного окна: общие правила и границы

**База:** `35f4b8fe973e94542586d7b0b8f51f621b8dfcca` (`origin/master` после #405 и R9/#407).
**Ветка:** `codex/r7-binding`, worktree `D:\OpenSCL4-wt\r7-binding`.
**Объём:** только этот отчёт. Product-код, Slint-разметка, локализация, тесты и
`docs/dedup-baseline.md` не менялись. UIA не запускался: привязки окна не менялись.

## 1. Что сравнено

После #405 код основного окна разделён на `desktop/src/pilot/app_wiring.rs` и
`app_wiring_backend.rs`; оба входа `--desktop-pilot` по-прежнему выбираются в
`desktop/src/pilot/mod.rs:220-222` через `Interface::Window` и `Interface::Stand`.
R7 отдельно сравнивает две оставшиеся группы в `app_wiring.rs` с их аналогами
стенда:

| Основное окно                                                          | Стенд                                                                    | Что именно сравнено                                                                 |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------ | ----------------------------------------------------------------------------------- |
| `AppDevices` (`app_wiring.rs:475-725`)                                 | `DeviceBinding` (`devices.rs:452-588`), `Catalog` (`devices.rs:228-284`) | хранение каталога, выбор записи, карточки, несовпадение модели, добавление/удаление |
| `publish_connection` и помощники (`app_wiring.rs:891-913`, `964-1106`) | `ConnectionBinding`, `stage`, `code` (`connection.rs:18-132`)            | состояние подключения, причины ошибок, подтверждённые модель, прошивка и батареи    |

Основное окно публикует в `AppWindow`/`AppState` типы `DeviceCard`,
`ConnectionView` и `FailureKind`; стенд — в `PilotWindow`/`PilotDevices`/
`PilotConnection` типы `PilotDevice`, `PilotConnectionState` и `PilotOutcome`.
`Interface`, оба набора Slint-типов, каталогизация сообщений и типизированные
причины (`connection_reason_key`, `FailureKind`, `OpenError`, `PilotOutcome`)
остаются раздельными.

## 2. Что уже действительно общее

Эти правила уже имеют один источник и используются основным окном; новой копии
для них не требуется:

| Общее правило                                                                                                         | Источник                                        | Использование в основном окне                                                                       |
| --------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `Catalog`, `DeviceEntry`, `UnavailableRecord`, `SavedRecord::of`                                                      | `devices.rs:58-401`                             | `AppDevices::new`, `add_record`, `entry`, `saved_mac`, `publish`                                    |
| `normalize_labels`: ординалы `Name · 1`..`Name · N` только для сохранённых записей, виртуальная запись сохраняет имя  | `devices.rs:286-308`                            | `AppDevices::add_entry` и `remove_by_mac` вызывают `devices::normalize_labels`                      |
| `confirmed_model(view)`: модель, подтверждённая сессией, включая `Syncing*`, `Ready`, `Unidentified` и `Reconnecting` | `devices.rs:412-432`; тест `devices.rs:775-840` | `app_wiring_backend.rs:238-243` сравнивает её с моделью выбранной записи до публикации её состояния |
| `with_missing_earbud`: правило пропущенного наушника для батарей                                                      | `lib/src/client/battery.rs`                     | `app_wiring.rs:964-996` строит из него плитки `Battery`                                             |

`devices::confirmed_model` уже вынесена в `devices.rs`; стенд её не вызывает,
потому что его результат открытия и типизированные ошибки устроены иначе
(раздел 3).

## 3. Почему оставшиеся части не объединяются

### 3.1. `AppDevices` и `DeviceBinding`

Обе структуры хранят `Vec<DeviceEntry>`, но представляют разные состояния
одного каталога и публикуют разные Slint-структуры:

| Аспект                 | `AppDevices` основного окна                                                                                                                           | `DeviceBinding` стенда                                                                                                                                                                   | Вывод                                                     |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| Список и изменяемость  | копирует `entries` и `unavailable`, хранит `next_id`, добавляет и удаляет записи; ярлыки пересчитываются, идентификаторы не сдвигаются                | копирует `entries` и код ошибки каталога; список неизменяемый, выбор по индексу                                                                                                          | общих операций изменения нет                              |
| Идентификатор карточки | непрозрачное поле `mac` содержит стабильный `entry.id` либо `unavailable:<position>`; отдельно есть `target_for_card` и `saved_mac` для Forget        | числовой `id`/позиция для `PilotDevice`; Forget и недоступных карточек нет                                                                                                               | преобразования адресации разные                           |
| Недоступные записи     | публикует `DeviceCard` с `DeviceUnavailable::UnsupportedModel`, карточка остаётся доступной для Forget                                                | `unavailable` в `DeviceBinding` не публикуется; есть только `catalog_code` ошибки загрузки                                                                                               | общий только тип `UnavailableRecord`                      |
| Несовпадение модели    | сохраняет блокировку `(entry, ProfileMismatch)` до следующей попытки этой записи, не публикует снимки чужой модели и закрывает её сессию через worker | превращает текущий `SessionView` в `OpenResult::Failed(OpenError::ProfileMismatch..)`/`ProfileUnconfirmed`; результат относится к выбранному профилю и заменяется при следующем открытии | разные жизненный цикл и типы причин                       |
| Публикация карточки    | `DeviceCard`: имя, код, прошивка, арт, `current`, `demo`, `forgettable`, причины недоступности, оба кода несовпадения                                 | `PilotDevice`: только `id`, `label`, `demo`                                                                                                                                              | разные наборы полей; общий `DeviceEntry` уже используется |

Совпадающие по имени `first()` — однострочники (`entries.first().cloned()`), а
`normalize_labels` и разбор сохранённой записи уже общие. Сводить `AppDevices`
к `DeviceBinding` или наоборот значило бы смешать стабильные идентификаторы и
изменяемый каталог основного окна с неизменяемым выбором стенда, не устранив
различий в публикации и блокировке.

`ProfileMismatch` основного окна и `OpenError::ProfileMismatch` стенда имеют
одинаковые поля `expected`/`actual`, но не являются одной причиной: первый —
сохраняемое состояние заблокированной карточки, второй — результат конкретной
попытки открытия. Синоним или общий enum скрыл бы это различие.

### 3.2. Состояние подключения и причины ошибок

`publish_connection` (`app_wiring.rs:1022-1057`) и `stage` (`connection.rs:56-88`)
действительно группируют одни и те же варианты `ConnectionState`, но их
результаты и обработка причин различаются:

| `ConnectionState`                                                                       | Основное окно (`publish_connection` и помощники)                                                                                   | Стенд (`stage`, `code`)                                                                                                                                                      |
| --------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Connecting`, `ProbingIdentity`, `ProbingState(_)`, `SyncingLdac(_)`, `SyncingState(_)` | `ConnectionView::Connecting`                                                                                                       | `(PilotConnectionState::Connecting, PilotOutcome::None)`                                                                                                                     |
| `Ready(_)`                                                                              | `ConnectionView::Connected`                                                                                                        | `(PilotConnectionState::Ready, PilotOutcome::None)`                                                                                                                          |
| `Reconnecting { reason, .. }`                                                           | `ConnectionView::Recovering` и `connect_recovering(connection_reason_key(reason))`                                                 | `(PilotConnectionState::Recovering, PilotOutcome::None)` и строка `Reconnecting({reason:?})`                                                                                 |
| `Unidentified(identity)`                                                                | `ConnectionView::Failed` и каталожный ключ `connect_unidentified()`                                                                | `(PilotConnectionState::ReadOnly, PilotOutcome::Rejected)` и `Unidentified({reason:?})`                                                                                      |
| `Failed(error)`                                                                         | `ConnectionView::Failed`, `failure_kind_for` → `FailureKind`, `failure_message(kind, speaker)` → каталожный ключ с учётом акустики | `(PilotConnectionState::Disconnected, PilotOutcome)`: `Timeout` → `TimedOut`, `Transport(Disconnected\|Closed)` → `Disconnected`, иначе `Failed`; строка `Failed({error:?})` |
| `PoweringOff`, `PoweredOff`, `Closed`                                                   | `ConnectionView::Off`                                                                                                              | `(PilotConnectionState::Closed, PilotOutcome::None)`                                                                                                                         |

Различия существенны, поэтому общий промежуточный `ConnectionStage` не вводится:

- `Unidentified` в основном окне — отказ подключения с ключом каталожного
  сообщения, а в стенде — доступный только для чтения режим с `Rejected`.
- `failed` в основном окне различает `Timeout` и `TransportError::DeviceNotFound`
  (`FailureKind::NotFound`), а `TransportError::Disconnected`/`Closed` относит к
  `Other`. Стенд различает `Timeout` и `Disconnected`/`Closed`, но
  `DeviceNotFound` у него попадает в `Failed`.
- `connection_reason_key` (`app_wiring.rs:1070-1087`) — отдельное правило
  каталожных ключей для `Reconnecting`: `Timeout` → `REASON_NO_ANSWER`,
  `Transport(Disconnected|Closed)` → `REASON_CONNECTION_LOST`,
  `DeviceNotFound` → `REASON_DEVICE_NOT_FOUND`, прочий транспорт →
  `REASON_CONNECTION_FAILED`, `Encode|Model|Closed` →
  `REASON_UNREADABLE_ANSWER`. У стенда нет ни локализации, ни этого деления:
  его `code` печатает отладочное имя варианта и причины.
- `failure_kind_for_open` (`app_wiring.rs:902-913`) отдельно переводит
  `OpenError` (`Timeout`, `Transport(DeviceNotFound)`,
  `ProfileMismatch|ProfileUnconfirmed`, `Session(Timeout)`) в `FailureKind`;
  `failure_message` (`1059-1068`) выбирает ключ сообщения, включая разные
  советы для наушников и колонки. Стенд печатает `OpenError` в строке
  `open_result_text`, не используя `FailureKind` и сообщения каталога.

Группировка пяти промежуточных состояний и трёх завершающих состояний —
единственное совпадающее преобразование. Введение нового нейтрального enum
сохранило бы обе таблицы преобразований, добавило бы третий набор состояний
и могло бы скрыть различия `Unidentified`/`Failed`; выгоды в строках и
сопровождении оно не даёт, поэтому такие enum и модуль не создавались.

### 3.3. Подтверждённые модель, прошивка и батареи

`publish_confirmed` (`app_wiring.rs:1089-1106`) и `connection::publish`
(`connection.rs:103-132`) берут данные из одного `DeviceState`, но публикуют
разные представления:

- Основное окно переводит `ModelDriver` в `DeviceModel` через
  `storage_model` и публикует имя, код, арт, признак колонки, плитки батарей,
  подписи звуковых режимов, позицию шкалы и признак одного наушника. Стенд
  пишет код модели, версию прошивки и сырые проценты.
- Порядок версий прошивки разный: `firmware_text` (`app_wiring.rs:998-1011`)
  склеивает `[left, right, case, device]`, а `connection::firmware`
  (`connection.rs:113-127`) — `[device, left, right, case]`. Общий разделитель
  `" / "` — слишком малое совпадение; вынос склейки сделал бы порядок параметров
  неочевидным и мог бы изменить одну из строк.
- Батареи основного окна — плитки `Battery` с `"{percent}%"`, прогрессом
  `f32` и пропуском отсутствующего наушника по общему правилу библиотеки;
  стенд отдаёт отдельные `i32`-поля, где отсутствующее значение равно `-1`.
  Это разные преобразования одного `Option<u8>`.

Прочие мелкие совпадения также не выделялись: `storage_model` уже существует
в product-коде один раз (`app_wiring.rs:1018-1020`); её пятистрочная копия в
`devices.rs:615-619` используется только тестом этого модуля. Перенос
production-помощника в `devices.rs` ради одного тестового дубля не оправдывает
изменение привязки и отдельный UIA-раунд. Однострочный `first()` и общий
разделитель прошивки не являются самостоятельными правилами.

## 4. Итог и метрики

Отдельного общего кода для переноса нет: значимые общие правила уже находятся
в `devices.rs` и `lib`, а оставшиеся совпадения либо слишком малы, либо
расходятся по типам Slint, жизненному циклу и типизированным причинам ошибок.
R7 оставлен docs-only. Поведение, UI и локализация не менялись, поэтому
Windows UIA EN/RU не требовался.

`python scripts/dedup_metrics.py --over 1500` до и после (значения совпадают;
этот `.md` не входит в исходные файлы счётчика):

| Область             | Source-файлов | Product-файлов | Тестовых файлов | Product-строк | Физических строк |
| ------------------- | ------------: | -------------: | --------------: | ------------: | ---------------: |
| `core/crates`       |           136 |             70 |              66 |        31 800 |           97 822 |
| `lib`               |           525 |            521 |               4 |        50 231 |           65 598 |
| `desktop/src/pilot` |            26 |             24 |               2 |        15 105 |           35 674 |
| `desktop/ui`        |            24 |             24 |               0 |         8 551 |            8 551 |
| **Итого**           |       **711** |        **639** |          **72** |   **105 687** |      **207 645** |

Файлов свыше 1 500 product-строк нет. `docs/dedup-baseline.md` не изменялся.

## 5. Гейт

Логи лежат вне репозитория в `D:\OpenSCL4-target\r7-binding\*.log`; сводка
кодов возврата — в `gate-summary.txt`.

| Команда                                                                                                         | Результат                                                                 |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                     | OK: 891 passed, 0 failed, 2 ignored (doc-tests)                           |
| `cargo test --locked -p openscl4-models -p openscl4-session`                                                    | OK: 1 434 passed, 0 failed (1 391 из снимка плана + 43 теста R1a из #406) |
| `cargo test --locked -p openscq30-cli --test device`                                                            | OK: 63 passed, 0 failed                                                   |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets -- -D warnings` | OK, предупреждений нет                                                    |
| `cargo fmt --all --check`                                                                                       | OK                                                                        |
| `python -m unittest discover -s scripts/tests -v`                                                               | OK: 113 тестов                                                            |
| `python scripts/model_parity_surfaces.py --check`                                                               | green                                                                     |
| `python scripts/model_parity_surfaces.py --report`                                                              | Blocking rows: 0 (missing 0, unknown 0)                                   |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                      | OK                                                                        |
| Windows UIA (`scripts/pilot-app-check.ps1`, EN/RU)                                                              | не запускался: docs-only, production/UI и привязки окна не менялись       |

Существующие проверки этих правил остались на месте:
`the_release_window_shows_confirmed_values_and_the_saved_record_path`,
`a_saved_record_answered_as_another_model_stays_blocked_and_releases_its_session`,
`a_non_timeout_failure_keeps_a_typed_cause`,
`every_connection_failure_kind_has_a_catalog_message` в `app_wiring.rs` и
`a_lost_link_is_a_disconnected_result_and_a_missed_deadline_is_a_timeout`,
`an_unrecognized_device_is_read_only_with_a_typed_reason` в `connection.rs`.
