# Сверка 59 сценариев окна сравнения с AppWindow

Задача [#563](https://github.com/SckraT/OpenSCL4/issues/563) сохраняет проверяемые пути перед удалением стенда. Имена в таблицах нужны для сопоставления с результатами одного запуска. После удаления стенда эту временную сверку можно убрать вместе с относящейся к ней записью в реестре имён.

- **Есть** — все существенные результаты уже проверяло штатное окно.
- **Добавлен** — в [приёмочные тесты](../desktop/src/bindings/tests/acceptance.rs) добавлена недостающая проверка или путь через окно. Остальные перечисленные тесты используют тот же модуль `app_wiring::tests`.
- **Стенд** — действие или деталь запуска специфичны для стенда. В строке указаны различие и ближайшая штатная проверка.

## Как повторить

Сохранить SHA через `git rev-parse HEAD`. В чистой рабочей копии выполнить `cargo test --locked --manifest-path desktop/Cargo.toml --lib -- --format pretty`, в Linux запустить ту же команду через `dbus-run-session --`. Сохранить стандартный вывод в UTF-8. Проверить код выхода Cargo, затем передать файл приведённой ниже проверке. Для каждой платформы использовать собственный журнал. Оконные тесты используют тестовую платформу Slint без дисплея. Пропуски нативных проверок без дисплея нужно указать отдельно.

```python
# Run from the repository root with a single Cargo test log as argument.
import re
import sys
from pathlib import Path

matrix = Path("docs/desktop-window-scenarios.md").read_text(encoding="utf-8")
rows = [re.findall(r"`([a-z0-9_]+)`", row) for row in matrix.splitlines() if row.startswith("| ") and row[2:4].isdigit()]
assert len(rows) == len({row[0] for row in rows}) == 59
log = Path(sys.argv[1]).read_text(encoding="utf-8-sig")
passed = {name for name in re.findall(r"^test (\S+) \.\.\. ok$", log, re.M)}
for source, *targets in rows:
    assert any(name.endswith("::tests::" + source) and "::app_wiring::" not in name for name in passed), source
    assert targets, source
    for target in targets:
        assert any("::app_wiring::tests::" in name and name.endswith("::" + target) for name in passed), target
print(f"{len(rows)} scenarios matched")
```

## Границы проверки

- **Окно и подключения (01–35).** `TestSeams` регистрирует показ и выход. `TrayBinding` подменяет системный хост. `VirtualTestOpener` задерживает обнаружение до отмены или тайм-аута. `RecordingOpener` запускает `SessionRunner` поверх виртуального транспорта, считает вызовы открытия и записывает исходящие кадры. Перед повторным открытием проверяется освобождение приёмника прежнего канала. Отказ открытия подставляется на границе `SessionOpener`. Системную доставку второго запуска дополняют тесты `single_instance` для Windows и D-Bus.
- **Библиотека (36–39).** Временная база SQLite использует штатный импорт. Сбой записи маркера подставляется после публикации хранилища. На повторном запуске проверяются состав библиотеки и исходный файл. Штатный интерфейс не выводит технические коды миграции. Причина проверяется у `open_library`, доступность и защита данных — через окно.
- **Звук (40–52).** Живые правки идут через действия Slint. Отдельная кнопка записи всей кривой есть только на стенде, поэтому дискретная команда проверяется на той же сессии. Для A3909 второй запуск меняет только флаг TWS входящего состояния. Для A3949 проверяется отсутствие любого кадра до выбора разрешённого заводского пресета. На A3954 виртуальный транспорт задерживает ответ на смену режима, запись кривой можно поглотить, а результат применения пресета удержать в очереди до нового поколения. Проверяются команды `SOUND_MODE_COMMAND` и `EQUALIZER_COMMAND`, все десять уровней сессии и восемь видимых полос.
- **Настройки и диагностика (53–59).** На виртуальных A3954 и A3062 записываются кадры LDAC, кейса, кнопок и источников. В списке окна доступно удаление источника. Подключение и отключение источников проверяются через ту же сессию, A3062 меняет порядок списка. Вход на страницу диагностики включает захват. Сохранение после потери связи использует завершённый отчёт. Входящее состояние содержит контрольные серийные номера. Проверяются содержимое ZIP, поля результата и логи. Для устаревшего сохранения подменяется диалог выбора файла.

## Окно и трей

<!-- prettier-ignore -->
| № | Сверка | Тест стенда | Действие | Исходное состояние или момент отказа | Наблюдаемый результат | Тесты AppWindow |
|---|---|---|---|---|---|---|
| 01 | Есть | `the_window_shows_the_confirmed_virtual_liberty_4_pro` | Открыть демо A3954 | До и после первого Ready | До ответа поля пусты, затем видны модель, прошивка, три батареи и режим. | `the_release_window_shows_confirmed_values_and_the_saved_record_path` |
| 02 | Есть | `closing_the_window_with_a_hosted_tray_keeps_the_session_and_hides_the_window` | Закрыть подключённое окно со значком | Хост доступен | Окно скрыто, цикл событий и одна сессия продолжаются. | `closing_the_appwindow_with_a_hosted_tray_hides_it_and_restores_without_a_second_session`, `open_and_a_second_launch_restore_a_pilot_window_hidden_to_the_tray` |
| 03 | Добавлен | `restoring_the_window_shows_the_fresh_confirmed_snapshot_without_another_connection` | Изменить режим при скрытом окне и восстановить | Снимок обновлён из трея | Виден свежий Normal без повторного открытия канала. | `host_loss_only_restores_a_tray_hidden_window_and_quit_releases_its_link` |
| 04 | Есть | `a_second_start_shows_the_hidden_window_without_opening_another_session` | Запустить ещё раз при скрытом окне | Открыта панель трея | Панель закрыта, видимое окно использует исходную сессию. | `open_and_a_second_launch_restore_a_pilot_window_hidden_to_the_tray` |
| 05 | Добавлен | `quitting_from_the_tray_ends_the_app_and_releases_the_session` | Выйти из трея после восстановления | Окно снова скрыто | Один запрос выхода, после stop единственная сессия завершена и получатель канала уничтожен. | `host_loss_only_restores_a_tray_hidden_window_and_quit_releases_its_link` |
| 06 | Есть | `closing_without_a_hosted_tray_ends_the_app_and_releases_the_session` | Закрыть без значка | Хост уже исчез | Приложение завершает работу и освобождает сессию. | `closing_the_appwindow_with_a_hosted_tray_hides_it_and_restores_without_a_second_session` |
| 07 | Есть | `closing_ends_the_app_when_the_close_to_tray_setting_is_off` | Отключить сворачивание в трей и закрыть | Значок доступен | Закрытие завершает цикл событий. | `closing_the_window_follows_the_close_to_tray_choice_saved_in_the_settings_page` |
| 08 | Есть | `losing_the_tray_host_shows_the_hidden_window_again` | Закрыть со значком | Хост исчез после скрытия | Восстанавливается прежнее окно, новых подключений нет. | `closing_the_appwindow_with_a_hosted_tray_hides_it_and_restores_without_a_second_session` |
| 09 | Добавлен | `a_visible_window_keeps_its_state_and_focus_when_the_tray_host_is_lost` | Оставить окно на экране | Потерян хост трея | Повторный показ и захват фокуса не запрошены. | `host_loss_only_restores_a_tray_hidden_window_and_quit_releases_its_link` |
| 10 | Добавлен | `a_hand_minimized_window_stays_minimized_when_the_tray_host_is_lost` | Свернуть вручную | Потерян хост трея | Окно не было скрыто в трей, вызов восстановления отсутствует. | `host_loss_only_restores_a_tray_hidden_window_and_quit_releases_its_link` |
| 11 | Стенд | `the_window_close_button_follows_the_title_bar_close` | Нажать отдельную кнопку закрытия стенда | Хост доступен | В штатном окне действует обработчик закрытия заголовка. Его поведение зависит от настройки. | `closing_the_window_follows_the_close_to_tray_choice_saved_in_the_settings_page` |
| 12 | Есть | `the_production_start_claims_the_instance_and_publishes_the_session_to_the_tray` | Запустить приложение с профилями 1.x | Первый экземпляр получил каталог | Импорт выполняется после захвата каталога, трей и окно используют одну сессию. | `a_later_start_imports_nothing_after_the_claim`, `a_reversible_write_updates_both_views_through_the_one_session` |
| 13 | Есть | `the_production_tray_menu_restores_the_window_and_quits_the_app` | Восстановить из панели, затем выйти | Главное окно скрыто | Open возвращает окно, Quit закрывает панель и завершает цикл. | `the_pilot_tray_panel_toggles_through_one_host_and_routes_its_callbacks_to_the_backend`, `open_and_a_second_launch_restore_a_pilot_window_hidden_to_the_tray` |
| 14 | Добавлен | `the_production_tray_menu_reopens_the_session` | Повторно подключить активную карточку | Сессия закрыта или соединение потеряно | Повторное открытие через обработчик трея, предыдущий канал уже освобождён. | `a_tray_reconnect_releases_the_previous_link_before_opening_another` |
| 15 | Есть | `a_later_start_ends_without_a_session_and_asks_the_running_app_to_show` | Запустить второй экземпляр | Каталог уже занят | Повторный запуск показывает окно владельца, не импортирует библиотеку и не открывает ещё одну сессию. | `a_later_start_imports_nothing_after_the_claim`, `open_and_a_second_launch_restore_a_pilot_window_hidden_to_the_tray` |
| 16 | Есть | `the_production_start_takes_the_tray_and_close_settings_from_the_config` | Открыть сохранённую конфигурацию | Перезапуск после изменения настроек | Флаги значка и закрытия читаются из конфигурации и определяют видимость и выход. | `a_saved_1x_configuration_reaches_the_window_and_its_settings_page`, `the_settings_saved_in_the_window_are_applied_after_a_restart`, `closing_the_window_follows_the_close_to_tray_choice_saved_in_the_settings_page` |
| 17 | Стенд | `the_production_start_does_not_watch_a_tray_that_is_off` | Запустить без значка | Значок отключён | Штатное окно слушает изменения хоста для включения трея без перезапуска. Проверяется отсутствие действующего значка и доступность окна. | `disabling_the_tray_restores_its_hidden_window_before_removing_the_icon`, `the_settings_changes_apply_at_once_and_keep_the_one_session` |
| 18 | Есть | `the_tray_menu_follows_the_connection_stage` | Открыть меню при разных стадиях подключения | Подключение, подтверждение и потеря связи | Пункты и доступность записи следуют за состоянием сессии. | `the_pilot_native_menu_actions_use_fresh_views_and_live_visibility`, `the_pilot_tray_panel_keeps_confirmed_data_stale_and_closes_writes_after_loss`, `a_connecting_view_with_a_retained_snapshot_shows_no_old_batteries_modes_or_presets` |

## Подключения

<!-- prettier-ignore -->
| № | Сверка | Тест стенда | Действие | Исходное состояние или момент отказа | Наблюдаемый результат | Тесты AppWindow |
|---|---|---|---|---|---|---|
| 19 | Есть | `slint_changes_and_restores_the_confirmed_mode` | Изменить режим в окне и вернуть его из трея | A3954 подключён | Свежие снимки меняют обе поверхности, сессия одна. | `a_reversible_write_updates_both_views_through_the_one_session` |
| 20 | Есть | `the_selector_lists_the_virtual_device_and_the_saved_liberty_4_pro` | Открыть список устройств | Есть демо и сохранённый A3954 | Карточки различимы, адреса скрыты. | `the_release_window_shows_confirmed_values_and_the_saved_record_path`, `duplicate_saved_records_are_distinguishable_cards_without_identifiers` |
| 21 | Добавлен | `selecting_a_saved_device_closes_the_previous_transport_first` | Выбрать другой сохранённый профиль | Предыдущая сессия активна | В начале следующего поиска старая сессия уже завершена. | `replacing_a_hung_open_cancels_discovery_and_rejects_the_old_snapshot`, `saved_records_of_three_models_switch_one_at_a_time_and_ignore_a_late_snapshot` |
| 22 | Добавлен | `reopening_the_same_device_waits_for_its_previous_transport` | Повторить подключение того же устройства | Предыдущий канал ещё освобождается | Сначала завершается старая сессия, затем создаётся новая. На подключённой карточке повторный Connect недоступен. | `a_tray_reconnect_releases_the_previous_link_before_opening_another` |
| 23 | Добавлен | `a_failed_transport_open_keeps_its_typed_result_and_profile` | Открыть сохранённый A3062 | Транспорт вернул DeviceNotFound | У выбранной карточки показана причина NotFound. Повторный запуск успешен. | `a_transport_failure_keeps_the_selected_model_until_retry` |
| 24 | Есть | `a_dropped_link_recovers_with_the_last_snapshot_and_a_typed_write_result` | Переключить режим A3954 | Канал пропал сразу после кадра режима | Видны прежние значения и неподтверждённое изменение. Восстановление не повторяет команду. | `set_sound_mode_clears_pending_on_lost_confirmation_and_never_replays_on_recovery` |
| 25 | Есть | `a_missed_confirmation_keeps_the_last_confirmed_mode_and_settings_with_a_typed_result` | Изменить режим и дождаться ответа | Запрос поглощён без разрыва | Ожидание заканчивается, видны прежний режим и предупреждение, повторной записи нет. | `a_silently_unconfirmed_mode_write_clears_pending_and_shows_the_notice_without_retrying` |
| 26 | Добавлен | `a_device_switch_while_recovering_closes_the_recovering_transport_first` | Перейти на A3062 | A3954 ещё восстанавливается | Старая сессия и её канал закрыты. Новый профиль не получает правок. | `a_recovering_link_refuses_writes_and_switching_cards_closes_it` |
| 27 | Добавлен | `leaving_the_pilot_while_recovering_releases_the_transport` | Выйти после потери связи | Восстановление ещё не завершено | Завершение освобождает сессию и все каналы. | `the_a3954_review_exports_sanitized_peer_frames_after_link_loss` |
| 28 | Добавлен | `a_late_applied_result_does_not_overwrite_a_reconnected_confirmed_view` | Сменить режим, восстановить связь | Ответ Normal удержан до нового Ready | Виден режим нового подключения, старое подтверждение его не меняет. | `a_reconnected_session_rejects_an_old_slider_and_ignores_a_late_mode` |
| 29 | Добавлен | `an_old_ready_cannot_confirm_the_newly_selected_profile` | Выбрать A3062 | При открытии доставлен Ready старого A3954 | Подтверждения на новой карточке нет, выбор сохранён. | `replacing_a_hung_open_cancels_discovery_and_rejects_the_old_snapshot` |
| 30 | Добавлен | `a_command_between_the_new_selection_and_its_opening_never_reaches_the_old_session` | Сменить карточку и сразу изменить режим | Новая карточка ещё открывается | Ни старая, ни новая сессия не получают записи. | `a_tray_reconnect_releases_the_previous_link_before_opening_another`, `replacing_a_hung_open_cancels_discovery_and_rejects_the_old_snapshot` |
| 31 | Есть | `the_selected_profile_cannot_be_confirmed_by_a_different_model` | Подключить сохранённое устройство | Сессия сообщила модель другого профиля | Карточка заблокирована, состояние не опубликовано, сессия закрыта. | `a_saved_record_answered_as_another_model_stays_blocked_and_releases_its_session` |
| 32 | Добавлен | `a_session_that_fails_to_open_keeps_a_profile_bound_typed_result` | Открыть сохранённый A3062 | Сессия не дождалась ответа при открытии | Выбранная карточка показывает TimedOut. Повторное подключение восстанавливает данные. | `a_transport_failure_keeps_the_selected_model_until_retry` |
| 33 | Добавлен | `leaving_cancels_a_hung_discovery_and_starts_the_queued_open` | Выбрать другое устройство и затем выйти | Обнаружение не отвечает | Замена отменяет ожидающий поиск и открывает выбранную карточку. Выход отменяет и последний поиск. | `replacing_a_hung_open_cancels_discovery_and_rejects_the_old_snapshot` |
| 34 | Добавлен | `a_hung_discovery_times_out_and_the_next_open_is_handled` | Повторить поиск A3062 | Превышено время открытия | Тип Timeout, выбранная карточка сохранена. Повторное открытие успешно. | `discovery_timeout_keeps_the_saved_card_and_allows_a_retry` |
| 35 | Добавлен | `an_unreadable_saved_list_still_offers_the_virtual_device` | Открыть демо | Список сохранённых устройств не читается | Доступна одна работающая карточка A3954. Технический код проверяется у источника. | `an_unreadable_1x_source_leaves_the_demo_usable_and_the_library_closed` |

## Библиотека

<!-- prettier-ignore -->
| № | Сверка | Тест стенда | Действие | Исходное состояние или момент отказа | Наблюдаемый результат | Тесты AppWindow |
|---|---|---|---|---|---|---|
| 36 | Добавлен | `a_virtual_a3954_reads_changes_the_mode_saves_a_profile_and_applies_a_quick_preset` | Сохранить профиль и быстрый пресет на A3954 | После каждого сохранения изменены уровни или режим | Повторное применение через сессию возвращает сохранённые значения и метку применения. | `saved_profile_and_preset_use_the_latest_confirmed_curve_for_further_edits` |
| 37 | Есть | `a_migrated_1_x_preset_is_applied_on_the_virtual_a3954` | Открыть библиотеку 1.x и применить быстрый пресет | Первый запуск и повторное применение | Список, подтверждённые режим и кривая, исходный файл и сохранённый профиль остаются доступны. | `a_migrated_preset_is_applied_on_the_virtual_a3954_through_the_appwindow`, `retrying_an_unmarked_1x_import_restores_the_original_profiles_once` |
| 38 | Добавлен | `an_incomplete_1_x_import_is_reported_on_the_card_and_completes_on_the_next_start` | Импортировать профили 1.x и перезапустить | Маркер завершения не записан после публикации хранилища | Incomplete блокирует запись. При следующем запуске одна копия каждого профиля и пресета, маркер и доступное применение. | `retrying_an_unmarked_1x_import_restores_the_original_profiles_once` |
| 39 | Добавлен | `a_failed_1_x_import_is_reported_on_the_card_through_the_production_library_path` | Открыть повреждённую базу 1.x | SQLite не открывается до публикации хранилища | Sqlite фиксируется при открытии. Хранилище не создаётся, записи не изменяются. В окне скрыты недоступные профили. | `an_unreadable_1x_source_leaves_the_demo_usable_and_the_library_closed` |

## Эквалайзер и быстрые пресеты

<!-- prettier-ignore -->
| № | Сверка | Тест стенда | Действие | Исходное состояние или момент отказа | Наблюдаемый результат | Тесты AppWindow |
|---|---|---|---|---|---|---|
| 40 | Добавлен | `an_a3949_refuses_a_custom_equalizer_before_a_frame` | Попытаться записать пользовательские уровни A3949 | Доступны только заводские пресеты | Полосы доступны для чтения. Отказ живой и дискретной записи до кадра, затем заводской Piano подтверждён. | `a3949_read_only_bands_reject_both_forms_of_custom_write_without_a_frame` |
| 41 | Добавлен | `an_a3909_reports_an_acknowledged_curve_without_substituting_the_requested_bands` | Изменить полосу A3909 и применить кривую через сессию | Пришло только подтверждение приёма | Кадр отправлен, ответ Accepted сохраняет подтверждённые уровни. При одном наушнике интерфейс закрыт. | `a3909_acknowledgement_never_substitutes_the_requested_bands` |
| 42 | Добавлен | `an_a3909_live_curve_settles_back_to_the_confirmed_state` | Сдвинуть полосу A3909 | Истёк интервал ожидания считываемых уровней | Ожидаемые уровни показаны отдельно, затем исчезают с результатом Unconfirmed. | `a3909_acknowledgement_never_substitutes_the_requested_bands` |
| 43 | Добавлен | `a_quick_preset_supersedes_a_pending_live_position_and_a_slider_waits_for_the_preset` | Изменить полосу до и во время быстрого пресета | Ответ режима задержан | Предыдущая позиция вытеснена. Последующие правки отправляются один раз после полей пресета. Без кривой сохраняются правки до и после запуска пресета. | `a_preset_supersedes_an_earlier_live_position_without_leaving_it_pending`, `band_edits_wait_for_the_preset_and_only_replace_the_moved_bands`, `a_mode_only_preset_preserves_live_edits_on_either_side_of_its_submission` |
| 44 | Добавлен | `a_partially_applied_preset_keeps_the_confirmed_mode_and_the_reported_curve` | Применить быстрый пресет A3954 | Кадр кривой поглощён после записи режима | Виден частичный результат, сохранены подтверждённый режим и старая кривая, отметка применения отсутствует. | `a_partial_a3954_preset_keeps_the_mode_and_the_devices_curve` |
| 45 | Добавлен | `a_lost_link_keeps_the_last_confirmed_curve_and_a_fresh_sync_allows_writes` | Потерять связь после правки | Между потерей и синхронизацией | Видна последняя кривая, запись запрещена. После Ready новая правка проходит. | `a_recovering_link_refuses_writes_and_switching_cards_closes_it`, `a_reconnected_session_rejects_an_old_slider_and_ignores_a_late_mode` |
| 46 | Есть | `the_applied_preset_mark_clears_if_the_next_view_is_already_ready` | Применить пресет и переподключиться | Пропущен промежуточный снимок потери связи | Значения могут совпадать, метка применения сброшена. | `a_new_ready_generation_without_an_intermediate_snapshot_clears_the_applied_mark` |
| 47 | Добавлен | `a_late_equalizer_result_cannot_stamp_the_reconnected_connection` | Получить старый результат с кривой | Уже показано новое поколение | Предыдущий ответ не меняет свежие полосы и метку применения. | `an_old_preset_result_cannot_release_edits_or_end_the_new_wait` |
| 48 | Добавлен | `a_band_moved_during_a_preset_keeps_the_presets_other_bands` | Передвинуть две полосы во время применения | Ответ первого поля удержан | Изменены только эти полосы, остальные восемь уровней пресета сохранены в сессии. | `band_edits_wait_for_the_preset_and_only_replace_the_moved_bands` |
| 49 | Добавлен | `a_deferred_band_is_not_written_into_a_new_connection` | Отложить правку до конца применения | Связь потеряна при удержанном результате | Повторная синхронизация отменяет старую правку. На новом канале записана только новая кривая. | `an_old_preset_result_cannot_release_edits_or_end_the_new_wait` |
| 50 | Добавлен | `a_late_result_does_not_unblock_the_new_connections_operation` | Начать новый запрос того же пресета | Прежний результат доставлен во время нового ожидания | Старый ответ не снимает ожидание, его снимает собственный результат новой команды. | `an_old_preset_result_cannot_release_edits_or_end_the_new_wait` |
| 51 | Добавлен | `a_live_band_of_an_older_generation_never_reaches_the_reconnected_session` | Передвинуть полосу в устаревшем окне | Сессия восстановилась, снимки ещё в очереди | Нет кадра эквалайзера до нового Ready в окне. Следующая правка подтверждена одним кадром. | `a_reconnected_session_rejects_an_old_slider_and_ignores_a_late_mode` |
| 52 | Добавлен | `a_late_result_does_not_overwrite_a_newer_confirmed_snapshot` | Применить пресет и изменить полосу | В той же сессии считывается более свежая кривая до доставки результата | Новая правка основана на последних подтверждённых уровнях, старый результат их не затирает. | `saved_profile_and_preset_use_the_latest_confirmed_curve_for_further_edits` |

## Настройки и диагностика

<!-- prettier-ignore -->
| № | Сверка | Тест стенда | Действие | Исходное состояние или момент отказа | Наблюдаемый результат | Тесты AppWindow |
|---|---|---|---|---|---|---|
| 53 | Добавлен | `a_virtual_a3954_changes_ldac_case_features_a_button_and_the_remembered_sources` | Менять LDAC, кейс, жесты, список источников A3954 | Вторая команда до результата, затем превышен лимит подключений | Лишние кадры отсутствуют, поля кейса сохранены, сброс подтверждён приёмом. После отключения источника можно подключить другой. | `a3954_serializes_settings_and_retains_confirmed_rows_on_a_dropped_write`, `the_a3954_review_exports_sanitized_peer_frames_after_link_loss`, `the_multipoint_source_forget_stays_a_session_command_outside_the_catalog` |
| 54 | Есть | `a_virtual_a3954_reads_and_changes_its_case_language_through_the_session` | Сменить язык кейса A3954 | До и после чтения состояния | Видимый язык обновляет подтверждение единственной сессии. | `the_case_language_select_writes_through_the_one_session` |
| 55 | Добавлен | `an_a3062_keeps_its_source_identity_across_a_reorder_and_changes_its_extra_settings` | Изменить LDAC и забыть источник A3062 | Устройство переупорядочило источники | Кадры подключения и отключения адресуют тот же источник. Удалён соседний источник. Язык кейса недоступен. | `the_a3062_forget_action_tracks_a_source_across_reordering`, `the_remaining_device_settings_pages_show_the_confirmed_rows` |
| 56 | Добавлен | `an_a3954_with_one_earbud_refuses_an_ldac_write_before_a_frame` | Изменить LDAC A3954 | Один наушник при открытии | Подтверждённое значение доступно для чтения, попытка записи не отправляет LDAC. | `a_one_earbud_record_refuses_ldac_before_a_frame` |
| 57 | Добавлен | `a_lost_link_keeps_the_confirmed_settings_visible_and_disables_their_inputs` | Изменить настройку и потерять связь | Утерян ответ следующей команды | Подтверждённые строки видны, ввод закрыт. После синхронизации настройки снова доступны. | `a3954_serializes_settings_and_retains_confirmed_rows_on_a_dropped_write`, `a_recovering_link_refuses_writes_and_switching_cards_closes_it` |
| 58 | Добавлен | `the_pilot_exports_a_redacted_archive_after_a_link_loss` | Открыть диагностику A3954 и сохранить проверенный отчёт | Связь потеряна перед сохранением | Архив содержит только метаданные списка, нулевые адреса команд и обезличенные данные. Серийные номера отсутствуют в архиве, полях окна и логах. | `the_a3954_review_exports_sanitized_peer_frames_after_link_loss` |
| 59 | Есть | `an_export_of_the_previous_selection_never_changes_the_new_one` | Сохранить отчёт и сменить устройство | Выбор файла задержан до замены карточки | У новой карточки первая страница без имени сохранённого файла и результата предыдущей цели. | `a_save_of_a_replaced_selection_never_changes_the_new_page` |
