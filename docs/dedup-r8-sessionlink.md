# R8. Владение сессией: общий жизненный цикл и границы SessionLink

**База:** `3405895e2073bf5e2fac7e009e32ed594ab185f0` (`origin/master` после R7/#409).
**Ветка:** `codex/r8-sessionlink`, worktree `D:\OpenSCL4-wt\r8-sessionlink`.
**Объём:** только этот отчёт. Product-код, Slint-разметка, локализация, тесты и
`docs/dedup-baseline.md` не менялись. UIA не запускался: окно и привязки не менялись.

## 1. Что проверено и вывод

После R7 оба входа `--desktop-pilot` — `Interface::Window` (основное окно `AppWindow`)
и `Interface::Stand` (сравнительный стенд `PilotWindow`) — используют один и тот же
модуль жизненного цикла сессии `desktop/src/pilot/lifecycle.rs`. Выбор интерфейса по-прежнему
находится в `desktop/src/pilot/mod.rs:220-223` и сводится к
`app_wiring::interface()` (`app_wiring.rs:121-142`); оба входа создают
`Lifecycle::spawn` (`app_wiring.rs:381`, `mod.rs:488`).

R8 сравнивает две оставшиеся группы, которые могли бы стать `SessionLink`:

| Что сравнено                | Основное окно                                                                                                                    | Стенд                                                                                                      |
| --------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Владелец сессии и подписки  | `Backend` (`app_wiring.rs:740-780`), общий слот `SessionRef` (`app_session.rs:14-42`), один `Lifecycle` (`lifecycle.rs:272-342`) | `Pilot` (`mod.rs:169-193`), `AudioBinding`/`SettingsBinding`/`DiagnosticsBinding`, тот же один `Lifecycle` |
| Открытие и смена устройства | `Backend::open` (`app_wiring_backend.rs:55-70`), `connect`/`reopen` (`733-754`) через `Lifecycle::open`                          | `Pilot::open` (`mod.rs:595-607`), `choose`/`reopen` (`578-593`) через `Lifecycle::open`                    |
| Подписка на снимки          | `Lifecycle` worker: начальный снимок и один цикл `subscribe` (`lifecycle.rs:376-388`, `525-537`)                                 | Тот же `Lifecycle` worker, без собственной подписки                                                        |
| Закрытие и отмена           | `Lifecycle::close`/`cancel`/`forget`/`shutdown` из `Backend` (`app_wiring_backend.rs:308-309`, `849`, `889`, `1196`)             | Смена через следующий `Lifecycle::open`; окончательный `Lifecycle::shutdown` (`mod.rs:794`)                |
| Трей и выход                | `close_requested`, `hide_window`, `show_window`, `quit`, `shutdown` (`app_wiring_backend.rs:1113-1198`)                          | Те же операции стенда (`mod.rs:611-681`, `788-796`)                                                        |

**Вывод: `SessionLink` не вводится, R8 — docs-only.** Общий жизненный цикл уже
существует и является единственным владельцем открытия, подписки и закрытия:
`lifecycle.rs::Lifecycle` вместе с `Active { handle, subscription }`
(`lifecycle.rs:496-499`). Второй тип-обёртка над ним либо продублировал бы этого
владельца, либо потребовал бы свести разные модели привязок и окон; безопасного
общего жизненного цикла для новой абстракции нет. Ниже перечислены общие правила
и оставшиеся различия, а также доказательства обязательных инвариантов.

## 2. Что уже действительно общее

| Общее правило                                                                                                                          | Источник                                                                                                                                           | Кто использует                                                                                                                       |
| -------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| Один worker владеет `SessionHandle` и единственной подпиской; запросы обрабатываются строго по очереди                                 | `lifecycle.rs:246-268`, `272-342`, `344-436`; `Active` `496-499`                                                                                   | Оба окна: `Lifecycle::spawn` в `app_wiring.rs:381` и `mod.rs:488`                                                                    |
| Перед новым открытием предыдущая сессия закрывается и ожидается освобождение транспорта                                                | `lifecycle.rs:364-371` (close перед `open_attempt`), `close_session` `503-522`; `SessionHandle::close` `core/crates/session/src/runner.rs:435-448` | Оба окна: `Lifecycle::open` (`app_wiring_backend.rs:69`, `mod.rs:606`)                                                               |
| Одна попытка открытия имеет дедлайн, отменяется/заменяется новым запросом, забыванием или выходом; зависший future discovery дропается | `lifecycle.rs:45-51`, `440-454`, `462-493`                                                                                                         | Оба окна                                                                                                                             |
| Начальный снимок публикуется до подписки; подписка одна и помечает события `epoch`                                                     | `lifecycle.rs:376-393`, `524-537`                                                                                                                  | Оба окна                                                                                                                             |
| Закрытие: сначала останавливается подписка, затем `handle.close()` ожидается с дедлайном; финальный выход ждёт подтверждения worker-а  | `lifecycle.rs:503-522`, `323-341`                                                                                                                  | `Lifecycle::shutdown` (`app_wiring_backend.rs:1196`, `mod.rs:794`), `close`/`cancel`/`forget` основного окна                         |
| Типизированная ошибка открытия и seam открывателя                                                                                      | `OpenError` `lifecycle.rs:54-77`, `SessionOpener`/`OpenFuture` `83-88`; виртуальный и платформенный opener `90-243`                                | Оба окна передают opener в `Lifecycle::spawn`; типизированные ошибки не смешиваются с UI-типами                                      |
| Общий таймаут остановки runtime после выхода                                                                                           | `CLOSE_TIMEOUT` `mod.rs:166`, импорт `app_wiring_backend.rs:19`, использования `1197` и `mod.rs:795`                                               | Оба окна                                                                                                                             |
| `SessionRef` — только слот выдачи handle для команд, а не второй владелец сессии                                                       | `app_session.rs:14-42`: `set`/`clear`/`handle`, без `open`/`close`                                                                                 | Привязки основного окна (`app_eq.rs:518`, `app_settings.rs:983`, `app_library.rs:468`, `app_diagnostics.rs:275`, `app_modes.rs:475`) |

Проверка единственности production-пути: `SessionRunner::start_with_policy` в
`desktop/src/pilot` вызывается только из `lifecycle.rs:141-180`, `215`, `233`;
остальные совпадения находятся в `#[cfg(test)]`-модулях. `handle.close()` в
production вызывается только в `lifecycle.rs:513`; окна лишь ставят запрос в
`Lifecycle`, а не закрывают `SessionHandle` сами. Поэтому правила открытия,
подписки и закрытия не имеют второй копии, которую можно было бы перенести в
`SessionLink`.

## 3. Почему `SessionLink` не вводится: оставшиеся различия

### 3.1. Владелец handle и способ доступа к нему

- **Основное окно.** `Backend` хранит один разделяемый `SessionRef` (`app_wiring.rs:743`);
  при `Event::Opened` worker отдаёт handle, и `Backend` кладёт его в слот
  (`app_wiring_backend.rs:83-95`). Все привязки получают клон через
  `session.handle()` при команде. `epoch` хранится в `Backend`
  (`app_wiring.rs:771`) и проверяется в его `on_event`; `SessionRef` не знает
  `epoch`. `settings`/`library` привязываются с `epoch`, `diagnostics` — без него.
- **Стенд.** Центрального слота нет: `AudioBinding`, `SettingsBinding` и
  `DiagnosticsBinding` сами хранят `Option<SessionHandle>` (`audio.rs:130,233`;
  `settings.rs:136,194`; `diagnostics.rs:58,91`) и получают свой клон в
  `Event::Opened` (`mod.rs:693-706`); `audio`/`settings` дополнительно хранят
  `epoch`. `ConnectionBinding` handle не хранит (`connection.rs:18-53`). Сброс
  идёт через `detach`/`stop`/`forget_session` каждой привязки.

Один `SessionLink` пришлось бы заменить одновременно общий слот основного окна и
независимые владения клонов стенда с разными потребителями `epoch`. Это изменение
привязок и их API, а не перенос одинакового правила; к тому же оно создало бы
второго владельца рядом с `Lifecycle`. Различия — семантические, не косметические.

### 3.2. Подготовка и запуск открытия

Оба окна делают только общий шаг: увеличивают `epoch` и отправляют
`Lifecycle::open`. Всё остальное различается по типам и составу сбрасываемого:

- **Основное окно.** `Backend::open` (`app_wiring_backend.rs:55-70`) вызывает
  `reset_attempt_views` (`893-908`): `epoch += 1`, `generation = 0`,
  `attempt_rejected = false`, `session.clear()`, очистка `devices.confirmed`,
  закрытие баннера, `eq.reset_for_open`, `settings.detach`, `library.detach`,
  `diagnostics.detach`, `clear_confirmed`; затем помечает запись открывающейся,
  ставит `ConnectionView::Connecting`, публикует устройства/обзор/панели/трей.
  `connect` дополнительно игнорирует повторный Connect по уже подключённой
  активной записи (`733-746`).
- **Стенд.** `Pilot::open` (`mod.rs:595-607`) отсоединяет `audio`/`settings`/
  `diagnostics`, сбрасывает `ConnectionBinding` (`connection.rs:27-39`), помечает
  `devices.opening`, обновляет трей, увеличивает `epoch`, отправляет
  `Lifecycle::open`. У `Pilot` нет баннера, `attempt_rejected`, общего поля
  `generation` (поколения живут в `AudioBinding`/`SettingsBinding`), блокировки
  записи по несовпадению модели и `pending_forget`; `devices.opening`
  получает `&DeviceEntry` и сохраняет профиль/выбор (`devices.rs:495-502`).

Общего типа сбрасываемого состояния и общего набора привязок нет; вынос
последовательности потребовал бы колбэков для каждого шага и всё равно оставил бы
две разные модели состояния окна.

### 3.3. Обработка `Opened`, `OpenFailed` и `ViewChanged`

- **Основное окно.** `Event::Opened` кладёт handle в `SessionRef`,
  `settings.attach(epoch)`, `library.attach(epoch)`, `diagnostics.attach()`
  (`app_wiring_backend.rs:83-95`). `Backend::publish` (`227-284`) сначала
  проверяет `devices::confirmed_model(view)`: если модель не совпадает с
  выбранной записью, вызывается `reject_attempt` (`291-327`) — запись
  блокируется, `lifecycle.close()` ставит закрытие в worker, `session.clear()`,
  привязки отсоединяются, подтверждённые значения очищаются. Поздние снимки
  этого же `epoch` отбрасываются флагом `attempt_rejected` (`231-233`).
- **Стенд.** `Event::Opened` обновляет `devices.opened` и прикрепляет handle к
  `audio`/`settings`/`diagnostics` (`mod.rs:693-706`). Несовпадение модели
  переводит `DeviceBinding::apply_view` (`devices.rs:520-556`) в типизированный
  `OpenError::ProfileMismatch`/`ProfileUnconfirmed` в строке результата
  открытия; каталог не блокируется, немедленного `lifecycle.close()` нет —
  следующий выбор/переоткрытие пройдёт через worker, который сначала закроет
  текущую сессию. `Event::OpenFailed` у стенда сбрасывает
  `ConnectionBinding` и отсоединяет привязки (`mod.rs:707-720`), у основного
  окна — публикует `FailureKind`/каталожное сообщение и чистит `session`
  (`app_wiring_backend.rs:96-117`).
- **Публикация `ViewChanged`** также разная: `Backend::publish` с проверкой
  модели и набором страниц против `connection.apply` + `devices.apply_view` +
  `apply_view` каждой привязки стенда (`mod.rs:721-730`). Это разные типы Slint
  (`ConnectionView`/`FailureKind` против `PilotConnectionState`/`PilotOutcome`,
  см. R7 §3.2), поэтому общей функции публикации нет.

### 3.4. Закрытие, отмена и Forget

| Операция                 | Основное окно                                                                                                                            | Стенд                                                                                                         |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| Несовпадение модели      | `reject_attempt` → `lifecycle.close()` + `session.clear()` (`app_wiring_backend.rs:291-327`)                                             | Нет отдельного закрытия: typed `OpenResult` (`devices.rs:521-556`), закрытие при следующем open               |
| Cancel / Disconnect      | `release_session` (`887-890`): `clear_session_view` (новый epoch, `ConnectionView::Off`, публикация) затем `lifecycle.cancel(epoch)`     | Нет соответствующих действий и событий; `Cancelled` игнорируется (`mod.rs:772-776`)                           |
| Forget активной записи   | `forget` (`839-853`): `pending_forget`, очистка вида, `lifecycle.forget()`; запись каталога удаляется только после `ForgottenForCatalog` | Нет Forget в каталоге стенда; `ForgottenForCatalog`/`RecordRemoved` игнорируются (`mod.rs:772-776`)           |
| Смена/повторное открытие | `connect`/`reopen` → `Lifecycle::open`; worker закрывает предыдущую сессию (`lifecycle.rs:364-371`)                                      | `choose`/`reopen` → `Lifecycle::open` (`mod.rs:578-607`)                                                      |
| Окончательный выход      | `Backend::shutdown` (`1181-1198`): остановка привязок, снятие трея, `session.clear()`, `lifecycle.shutdown`, остановка runtime           | `Pilot::shutdown` (`788-796`): `audio`/`settings`/`diagnostics` stop, `lifecycle.shutdown`, остановка runtime |

Таким образом, `Request::Close`, `Request::Cancel` и `Request::Forget`
(`lifecycle.rs:246-268`) нужны только основному окну; стенд использует
`Open` (в том числе как закрытие предыдущей) и `Shutdown`. Эти ветки уже
принадлежат одному worker-у, но их правила инициирования и последующей
публикации относятся к разным окнам и не сводятся к общему типу `SessionLink`.

### 3.5. Трей и окончательный выход: не сессионный жизненный цикл

Правила скрытия/восстановления/выхода почти дословно совпадают, но не являются
правилами сессии и не подходят для `SessionLink`:

- Основное окно: `close_requested`, `hide_window`, `show_window`, `quit`,
  `shutdown` (`app_wiring_backend.rs:1113-1198`); `Event::TrayStatus` —
  `211-220`.
- Стенд: `close_requested`, `hide_window`, `show_window`, `quit`, `shutdown`
  (`mod.rs:611-681`, `788-796`); `Event::TrayStatus` — `mod.rs:777-782`.
- Различаются типы окон (`AppWindow`/`PilotWindow`), доступ к трею
  (`Preferences::tray()/tray_mut()` против `TrayBinding`) и источник данных
  `render_tray` (`AppState` против `PilotConnection`/`PilotDevices`). Общие
  правила сессии в трее уже принадлежат `crate::app::tray` (`TraySession`).
- Скрытие не касается сессии: `hide_window` только вызывает `window.hide()`
  (`app_wiring_backend.rs:1126-1137`, `mod.rs:624-635`), `show_window` только
  показывает окно (`1140-1146`, `640-646`). `quit` помечает `exiting`, снимает
  иконку, скрывает окно и завершает цикл событий, но не открывает и не закрывает
  сессию (`app_wiring_backend.rs:1170-1179`, `mod.rs:672-681`). Закрытие
  происходит после возврата из цикла событий в `stop`/`shutdown` через
  `Lifecycle::shutdown`. Поэтому восстановление из трея не открывает вторую
  сессию, а окончательный выход освобождает транспорт через того же worker-а.

Вынос этого совпадения потребовал бы обобщения над двумя разными Slint-окнами и
привязками (и изменил бы окно — со всеми требованиями UIA), но не устранил бы
сессионную границу. В рамках R8 код не менялся.

## 4. Инварианты и доказательства

### 4.1. Нельзя открыть вторую сессию; смена устройства безопасна

Механизм: один worker (`lifecycle.rs:272-342`) обрабатывает `Request::Open`
последовательно; в `run` перед `open_attempt` стоит `close_session`
(`364-371`), а `open_attempt` при новом `Open` возвращает `Superseded` и
дропает незавершённое discovery (`462-493`). `SessionHandle::close` ждёт
терминального снимка (`core/crates/session/src/runner.rs:435-448`).

Тесты:

- `lifecycle.rs:646-680` `a_close_request_releases_the_workers_session_before_another_open`;
- `tests.rs:2373-2420` `selecting_a_saved_device_closes_the_previous_transport_first`
  (порядок `open → close → open`);
- `tests.rs:2423-2443` `reopening_the_same_device_waits_for_its_previous_transport`;
- `tests.rs:2736-2778` `a_device_switch_while_recovering_closes_the_recovering_transport_first`;
- `app_wiring.rs:6903-7016` `saved_records_of_three_models_switch_one_at_a_time_and_ignore_a_late_snapshot`
  (для каждого переключения предыдущий transport терминален, `opens()` растёт на 1);
- `app_wiring.rs:8436-8527` `cancelling_disconnecting_and_reconnecting_keep_one_session_owner`.

### 4.2. Закрытие транспорта не теряется

- Все закрытия идут через worker: `close_session` сначала отменяет и ждёт
  задачу подписки, затем ждёт `handle.close()` с `SESSION_CLOSE_TIMEOUT`
  (`lifecycle.rs:503-522`); после `Request::Shutdown` worker отвечает в
  `oneshot` (`412-416`), а `Lifecycle::shutdown` ждёт подтверждения не дольше
  `WORKER_SHUTDOWN_TIMEOUT` (`323-341`). В основном окне нет production-вызова
  `SessionHandle::close`: `reject_attempt` использует `lifecycle.close`, отмена —
  `lifecycle.cancel`, забывание — `lifecycle.forget`, выход — `lifecycle.shutdown`.
- Для закрытой/заменённой попытки поздние события отсекаются `epoch`
  (`app_wiring_backend.rs:74-122`, `mod.rs:688-730`) и отменой подписки
  (`lifecycle.rs:511-513`).
- Тесты: `a_saved_record_answered_as_another_model_stays_blocked_and_releases_its_session`
  (`app_wiring.rs:6669-6786`) проверяет чистый `Closed | PoweredOff` и что
  отклонённая сессия закрыта без нового открытия; `cancelling_disconnecting_and_reconnecting_keep_one_session_owner`
  (`8436-8527`), `an_open_that_finished_after_its_cancel_cannot_connect_the_window`
  (`8530-8584`), `forgetting_the_active_record_releases_its_session_before_the_catalog_write`
  (`8587-8667`, проверяется `released_before_removal`), а также
  `leaving_the_pilot_while_recovering_releases_the_transport` (`tests.rs:2781-2804`)
  и `leaving_cancels_a_hung_discovery_and_starts_the_queued_open` (`3074-3108`).
- Тесты самого worker-а: `a_cancel_request_drops_a_pending_open_and_starts_no_session`
  (`lifecycle.rs:704-735`), `a_forget_request_releases_the_open_session_before_it_reports_the_record`
  (`738-763`), `a_forget_request_drops_a_pending_open_and_reports_the_record`
  (`766-790`).

### 4.3. Поздние события не меняют показанную сессию

- Снимки и результаты помечаются `epoch` (`lifecycle.rs:376-393`, `525-537`);
  оба `on_event` сверяют его с текущим (`app_wiring_backend.rs:74-122`,
  `mod.rs:688-730`). Основное окно дополнительно защищено `attempt_rejected`
  (`app_wiring_backend.rs:231-233`) и проверкой подтверждённой модели перед
  публикацией (`238-243`).
- Тесты: `saved_records_of_three_models_switch_one_at_a_time_and_ignore_a_late_snapshot`
  (`app_wiring.rs:6982-7007`); `a_saved_record_answered_as_another_model_stays_blocked_and_releases_its_session`
  (`6722-6744`) — поздний снимок отклонённой попытки не снимает блокировку;
  `a_late_applied_result_does_not_overwrite_a_reconnected_confirmed_view`
  (`tests.rs:2807+`); `a_late_result_does_not_overwrite_a_newer_confirmed_snapshot`
  (`tests.rs:4433+`).

### 4.4. Разрыв и восстановление

Оба окна открывают сессии с `ReconnectPolicy::Internal` (`lifecycle.rs:141-180`,
`215`, `233`): восстановление после разрыва остаётся внутри `SessionRunner`, а
окно лишь публикует `SessionView` и сохраняет последний подтверждённый снимок
(`SessionView.last_confirmed`). Основное окно делает это в `Backend::publish`
(`app_wiring_backend.rs:266-270`), стенд — в `ConnectionBinding::apply`
(`connection.rs:42-52`). Различия преобразования состояний и типизированных
ошибок разрыва/таймаута уже зафиксированы в R7 §3.2 и этими изменениями не
затронуты. Покрытие: `the_release_window_shows_confirmed_values_and_the_saved_record_path`
(`app_wiring.rs:2060-2088`), `a_dropped_link_recovers_with_the_last_snapshot_and_a_typed_write_result`
(`tests.rs:2516+`), `leaving_the_pilot_while_recovering_releases_the_transport`
(`tests.rs:2781-2804`); смена устройства во время восстановления —
`tests.rs:2736-2778`.

### 4.5. Скрытие в трей и окончательный выход

- Основное окно: `closing_the_appwindow_with_a_hosted_tray_hides_it_and_restores_without_a_second_session`
  (`app_wiring.rs:6185-6235`): закрытие скрывает окно, `opens()` остаётся 1,
  потеря хоста трея показывает окно один раз, следующее закрытие завершает
  приложение, `stop()` переводит сессию в терминальное состояние.
- Стенд:
  `closing_the_window_with_a_hosted_tray_keeps_the_session_and_hides_the_window`
  (`tests.rs:1647+`), `a_second_start_shows_the_hidden_window_without_opening_another_session`
  (`1747+`), `quitting_from_the_tray_ends_the_app_and_releases_the_session`
  (`1776+`), `closing_without_a_hosted_tray_ends_the_app_and_releases_the_session`
  (`1812+`), `a_visible_window_keeps_its_state_and_focus_when_the_tray_host_is_lost`
  (`1906+`), `a_hand_minimized_window_stays_minimized_when_the_tray_host_is_lost`
  (`1956+`).
- Механизм: скрытие и восстановление не трогают сессию
  (`app_wiring_backend.rs:1126-1146`, `mod.rs:624-646`); `quit` только завершает
  цикл событий (`app_wiring_backend.rs:1170-1179`, `mod.rs:672-681`), а
  закрытие сессии и ожидание транспорта выполняются в `shutdown` через
  `Lifecycle::shutdown` (`app_wiring_backend.rs:1181-1198`, `mod.rs:788-796`).

## 5. Итог и метрики

`SessionLink` не добавлен: общий безопасный жизненный цикл уже один —
`lifecycle.rs` (`Lifecycle` + `Active`). `SessionRef` основного окна — лишь
разделяемый слот выдачи handle для команд; стенд хранит клоны handle в трёх
привязках. Оставшиеся различия относятся к разным типам Slint, разному составу
привязок и разным окнам (основное окно: блокировка несовпавшей модели, Cancel/
Disconnect/Forget; стенд: открытый результат и переоткрытие; у обоих — свой
control-flow трея). Вынос этих правил в `SessionLink` не был бы
behavior-preserving механическим переносом и создал бы второго владельца сессии,
поэтому R8 оставлен docs-only.

`python scripts/dedup_metrics.py --over 1500` до и после (значения совпадают;
этот `.md` не входит в исходные файлы счётчика):

| Область             | Source-файлов | Product-файлов | Тестовых файлов | Product-строк | Физических строк |
| ------------------- | ------------: | -------------: | --------------: | ------------: | ---------------: |
| `core/crates`       |           136 |             70 |              66 |        31 080 |           97 116 |
| `lib`               |           525 |            521 |               4 |        50 231 |           65 598 |
| `desktop/src/pilot` |            26 |             24 |               2 |        15 105 |           35 674 |
| `desktop/ui`        |            24 |             24 |               0 |         8 551 |            8 551 |
| **Итого**           |       **711** |        **639** |          **72** |   **104 967** |      **206 939** |

Файлов свыше 1 500 product-строк нет. `docs/dedup-baseline.md` не изменялся.

## 6. Гейт

Логи лежат вне репозитория в `D:\OpenSCL4-target\r8-sessionlink\*.log`; сводка
кодов возврата — в `gate-summary.txt`.

| Команда                                                                                                         | Результат                                                            |
| --------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                     | OK: 891 passed, 0 failed, 2 ignored (doc-tests)                      |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock`                         | OK: 1 443 passed, 0 failed (1 435 models+session + 8 transport-mock) |
| `cargo test --locked -p openscq30-cli --test device`                                                            | OK: 63 passed, 0 failed                                              |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-android --all-targets -- -D warnings` | OK, предупреждений нет                                               |
| `cargo fmt --all --check`                                                                                       | OK                                                                   |
| `python -m unittest discover -s scripts/tests -v`                                                               | OK: 113 тестов                                                       |
| `python scripts/model_parity_surfaces.py --check`                                                               | green                                                                |
| `python scripts/model_parity_surfaces.py --report`                                                              | Blocking rows: 0 (missing 0, unknown 0)                              |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                      | OK                                                                   |
| Windows UIA (`scripts/pilot-app-check.ps1`, EN/RU)                                                              | не запускался: docs-only, production/UI и привязки окна не менялись  |
