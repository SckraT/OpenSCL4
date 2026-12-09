# #304: покрытие AppWindow для 40 публичных кодов

Проверенная ревизия: `bd3b930b9bbab83aaa56ba1bfffd3a4d32717207` (ветка `codex/304-desktop-integration-check`). Окно проверялось обычным
маршрутом `openscl4 --desktop-pilot`: существующий `AppWindow` (`desktop/src/pilot/app_wiring.rs`) на
модульной сессии, без `OPENSCL4_PILOT_WINDOW` (этот opt-in открывает только прежнее
comparison-окно). Финальные коммиты набора evidence добавляют только `docs/evidence/304-*`,
`docs/images/304-*` и тексты отчёта; скрипт и продуктовый код совпадают с этой ревизией, а гейт
прогнан на коммите с evidence (см. `docs/evidence/304-gate-windows.txt`).

Среда прогона: Windows 11 Pro 10.0.26300, один экран 2560×1440 при 125% (`AppliedDPI` = 120),
один рабочий стол; Bluetooth-адаптер и физические устройства не использовались.
Бинарь UIA-прогонов: `<build>/debug/openscl4.exe`, собранный из этой ревизии перед прогонами,
SHA-256 `0095621EB1B9A408878CC8F45466F75F6F87905865439482E4FE271090D572D9`; гейт пересобрал тот же
таргет и записал SHA своей сборки в `docs/evidence/304-gate-windows.txt`.
Гейт этой ревизии — `docs/evidence/304-gate-windows.txt`.

## Как окно покрывает код

1. **Карточка для каждого кода.** Каталог окна не держит своего списка моделей: запись
   сопоставляется с драйвером через `openscl4_models::registry`.
   `pilot::devices::tests::every_registered_code_maps_through_the_core_registry` строит запись на
   каждый элемент `registry::DRIVERS` (40) и проверяет, что все становятся выбираемыми карточками;
   `pilot::app_wiring::tests::every_registered_driver_has_a_storage_model` проверяет, что каждому
   драйверу соответствует код/название/art существующего окна. Запись без драйвера — карточка с
   типизированной причиной, а не исчезнувшая запись
   (`a_saved_model_without_a_driver_is_a_card_with_its_reason_and_no_connect`).
2. **Виртуальный транспорт.** `openscl4-transport-mock` содержит responder для всех 40 кодов; ядро
   прогоняет их в сессионных тестах `core/crates/session/tests/`. Debug-only сеам окна
   (`OPENSCL4_PILOT_TEST_OPENER`) открывает saved-запись через responder её собственной модели
   только для 11 кодов (A3062, A3116, A3330, A3876, A3949, A3953, A3954, A3955, D1202, D1202C,
   D1301); запись остальных кодов получает типизированный отказ `NoVirtualResponder`, а не чужое
   состояние (`the_debug_seam_answers_a_saved_record_with_its_own_model_and_refuses_a_model_without_a_responder`).
3. **Эталоны и семейства.** Страницы окна строятся из подтверждённого снимка и возможностей
   модели. Отличающиеся контракты проверены по эталонам `core/data` и семейными реплеями ядра; в
   тестах окна напрямую участвуют коды A3062, A3936, A3947, A3949, A3951, A3953, A3954, A3955,
   A3959, D1202 и D1301, а код без отдельного эталона проверен семейным тестом страницы и
   сессионным реплеем своего семейства.
4. **UIA saved-record.** `scripts/pilot-app-check.ps1` открывает saved-записи трёх опорных кодов:
   A3954, A3062, A3949 — тех же, чьи физические прогоны доступны владельцу. На A3954 тот же прогон
   водит библиотеку профилей и быстрый пресет (раздел ниже).
5. **Физические прогоны.** A3954, A3062 и A3949 — только у владельца (#275 Windows, #277 Linux).
   На этой ревизии физических устройств нет; в этом наборе evidence они не выдаются за
   проверенные.

## Таблица 40 кодов

Обозначения: **Окно** — есть ли у debug-only сеама окна виртуальный responder этого кода;
**UIA** — открывает ли сценарий `pilot-app-check` saved-запись этого кода; **Страницы** — где
проверены страницы/контракт окна для кода.

| Код   | Семейство      | Эталон (`core/data/README.md`)          | Окно | UIA | Страницы AppWindow |
| ----- | -------------- | --------------------------------------- | ---- | --- | ------------------ |
| A3004 | singleState | A3004, A3005 и A3033 | — | — | `app_modes` эталон (плитки ambient); сессия `a3004_a3005_a3033.rs` |
| A3005 | singleWithPeers | A3004/A3005/A3033 + peer list | — | — | общее правило ambient-страницы семейства; сессия `a3004_a3005_a3033.rs`, `a3005_a3035_a3040_peers.rs` |
| A3027 | singleState | A3027 и A3030 | — | — | общее правило строк подавления/прозрачности (`app_modes`), как у A3931; сессия `a3027_family.rs`, `a3027_family_replay.rs` |
| A3028 | singleState | A3028 и A3029 | — | — | то же общее правило строк; сессия `a3028_family.rs` |
| A3029 | singleState | A3028 и A3029 | — | — | то же общее правило строк; сессия `a3028_family.rs` |
| A3030 | singleState | A3027 и A3030 | — | — | как A3027; сессия `a3027_family.rs` |
| A3031 | separateIdentity | A3031 identity и state | — | — | общее правило ambient-страницы; сессия `a3031.rs`, `a3031_replay.rs` |
| A3033 | singleState | A3004, A3005 и A3033 | — | — | как A3004; сессия `a3004_a3005_a3033.rs` |
| A3035 | singleWithPeers | A3035 и A3040 | — | — | `app_modes` эталон (плитки); сессия `a3035_a3040.rs` |
| A3040 | singleWithPeers | A3035 и A3040 | — | — | `app_modes` эталон (плитки); сессия `a3035_a3040.rs` |
| A3062 | singleWithPeers | A3062 pilot state | да | да | `app_wiring::tests::the_a3062_sound_modes_page_writes_the_ambient_mode_through_the_one_session`; `app_modes` виртуальный tile-write и эталон; UIA model-pages phase; сессия `a3062_parity.rs`, `a3062_equalizer_capture.rs` |
| A3116 | specialized | A3116 state и voice prompt | да | — | `app_eq` chips заводских пресетов; `app_wiring::tests::the_light_and_prompt_families_show_their_own_settings` (действия Motion+); сессия `a3116.rs` |
| A3330 | dualWithPeers | A3330, A3388, A3876 и D1101 paired states | да | — | `app_wiring::tests::the_light_and_prompt_families_show_their_own_settings` (call-button table); сессия `dual_with_peers.rs` |
| A3388 | dualWithPeers | A3330, A3388, A3876 и D1101 paired states | — | — | общее правило кнопок/peer-страниц семейства (как A3330); сессия `dual_with_peers.rs` |
| A3876 | dualWithPeers | A3330, A3388, A3876 и D1101 paired states | да | — | `app_wiring::tests::the_light_and_prompt_families_show_their_own_settings` (Lights page); сессия `dual_with_peers.rs` |
| A3909 | separateIdentity | Separate-identity TWS | — | — | `app_eq` acknowledgement-only custom-curve путь (`the_a3909_live_curve_waits_for_a_confirmation_the_state_cannot_carry`); сессия `separate_identity_family.rs` |
| A3926 | separateIdentity | Separate-identity TWS | — | — | общее правило страницы EQ (фабричные пресеты без chips); сессия `separate_identity_family.rs` |
| A3930 | separateIdentity | Separate-identity TWS | — | — | `app_modes` эталон (плитки); сессия `separate_identity_family.rs` |
| A3931 | separateIdentity | A3931 и A3935 | — | — | `app_modes` виртуальный round-trip `the_shared_ambient_models_offer_and_confirm_both_sub_modes`; сессия `a3931_family.rs` |
| A3933 | dualState | A3933 и A3939 | — | — | тот же виртуальный round-trip (строки sub-mode); сессия `a3933_family.rs` |
| A3935 | separateIdentity | A3931 и A3935 | — | — | тот же виртуальный round-trip; сессия `a3931_family.rs` |
| A3936 | dualWithPeers | A3936, A3952 и A3968 | — | — | `app_modes` виртуальный round-trip dual six-byte; сессия `a3936_a3952_a3968.rs` |
| A3939 | dualState | A3933 и A3939 | — | — | тот же виртуальный round-trip; сессия `a3933_family.rs` |
| A3944 | dualState | A3944, A3945, A3948 и A3959 | — | — | общее правило страниц EQ/mode семейства; сессия `a3944_family.rs` |
| A3945 | dualState | A3944, A3945, A3948 и A3959 | — | — | общее правило страниц EQ/mode семейства; сессия `a3944_family.rs` |
| A3947 | dualState | A3947 и A3955 | — | — | `app_modes` эталон (tiles-only, названное ограничение ядра); сессия `a3947_a3955.rs` |
| A3948 | dualState | A3944, A3945, A3948 и A3959 | — | — | общее правило страниц EQ/mode семейства; сессия `a3944_family.rs` |
| A3949 | dualState | A3949 pilot state | да | да | `app_wiring::tests::the_a3949_equalizer_page_offers_factory_presets_and_a_read_only_curve`; `app_eq` factory-preset tests; UIA model-pages phase; сессия `a3949_parity.rs`, `a3949_gaming_mode_capture.rs` |
| A3951 | separateIdentity | Separate-identity TWS | — | — | `app_modes` эталон (tiles-only); сессия `separate_identity_family.rs` |
| A3952 | dualWithPeers | A3936, A3952 и A3968 | — | — | `app_modes` виртуальный round-trip dual six-byte; сессия `a3936_a3952_a3968.rs` |
| A3953 | dualWithPeers | A3953 pilot state | да | — | `app_modes` эталон; `app_wiring::tests::the_light_and_prompt_families_show_their_own_settings` (флаги Liberty 4); сессия `a3953_a3957.rs` |
| A3954 | dualWithPeers | A3954 pilot state | да | да | UIA основной сценарий (обзор, шкала 1-11, EQ, страницы настроек, экспорт, трей) и библиотека профилей/быстрый пресет; `app_wiring` device-pages tests; эталон в `devices`/`app_eq`; сессия `a3954_parity.rs`, `live_eq_presets.rs` |
| A3955 | dualWithPeers | A3947 и A3955 | да | — | `app_modes` эталон (tiles-only); ACK-only `immersiveExperience` в общем каталоге; сессия `a3947_a3955.rs` |
| A3957 | dualWithPeers | A3957 pilot state | — | — | `app_modes` эталон; сессия `a3953_a3957.rs` |
| A3959 | dualState | A3944, A3945, A3948 и A3959 | — | — | `app_modes` эталон (single-command поля, tiles-only); сессия `a3944_family.rs` |
| A3968 | dualWithPeers | A3936, A3952 и A3968 | — | — | `app_modes` виртуальный round-trip dual six-byte; сессия `a3936_a3952_a3968.rs` |
| D1101 | dualWithPeers | A3330, A3388, A3876 и D1101 paired states | — | — | общее правило страниц флагов/peer семейства; сессия `dual_with_peers.rs` |
| D1202 | dualWithPeers | D1202 и D1202C pilot states | да | — | `app_modes` эталон (private seven-byte block, tiles-only); сессия `d1202_family.rs` |
| D1202C | dualWithPeers | D1202 и D1202C pilot states | да | — | то же; сессия `d1202_family.rs` |
| D1301 | specialized | D1301 sleep states | да | — | `app_wiring::tests::the_sleep_earbuds_read_and_write_their_alarms_and_sleep_settings`; сессия `d1301_sleep.rs`, `d1301_remaining.rs` |

## Виртуальный сценарий на этой ревизии

- Проектный гейт Windows — `docs/evidence/304-gate-windows.txt`.
- UIA EN и RU на 125%: `docs/evidence/304-app-check-<language>-{checks,uia}.txt` и
  `docs/images/304-*.png`. Обе локали — **259/259 PASS, exit 0** и
  **259/259 PASS, exit 0**; снимков по 38 на язык. Прогон покрывает
  saved-запись и её подтверждённое открытие (A3954/A3062/A3949), подтверждённую команду (шкала
  режима, live-EQ после settle-окна), дополнительные страницы настроек, локальный диагностический
  экспорт, библиотеку профилей и быстрый пресет (раздел ниже), восстановление окна из трея и
  освобождение транспорта при выходе (журнал сессии). Снимки просмотрены: тёмная и светлая темы,
  EN/RU, без MAC, серийников и путей; окно не обрезано по горизонтали на 125%.
- Профиль и быстрый пресет на том же обычном AppWindow теперь водятся самим UIA-сценарием; те же
  пути остаются покрыты headless-тестами
  `pilot::app_wiring::tests::the_joint_appwindow_smoke_opens_a_saved_record_changes_a_setting_and_applies_an_imported_preset`
  и `a_profiles_file_imports_exports_and_survives_reopening_through_the_appwindow` (команды и
  результаты — `docs/evidence/304-gate-windows.txt`). Это разделение evidence явное: окно и
  подтверждённые отметки — UIA, состояние библиотеки и миграция — Rust-тесты.
- 15 PO-каталогов — `cargo test -p openscq30-desktop --test translations` в том же гейте.

### Профиль и быстрый пресет в UIA

Обычный `--desktop-pilot` на отдельной конфигурации (Full-набор домашнего экрана, поэтому блок
быстрых пресетов виден) открывает saved-запись A3954 через тестовый отправитель. Дальше сценарий
идёт по существующим страницам окна:

- **Импорт профиля.** Панель импорта и экспорта на странице Equalizer ниже видимой области окна, а
  вне видимой области элементы не попадают в дерево доступности, поэтому сценарий сначала
  прокручивает страницу колесом. Файл профилей задаётся debug-only сеамом #300
  `OPENSCL4_PILOT_TEST_PROFILE_IMPORT_PATH`; сценарий проверяет окно предпросмотра с именами обоих
  профилей и их статусом «Новый», подтверждает импорт и его типизированное примечание
  «Импортировано 2 профиля», затем видит обе строки в панели «Мои профили».
- **Применение профиля.** Нажатие на строку отправляет кривую через `ApplyQuickPreset`; отметка
  «Применено» и восемь полей полос строятся только из подтверждённого снимка. Сценарий проверяет
  их после окна ожидания подтверждения, а затем применяет второй профиль и убеждается, что
  подтверждённая кривая сменилась на его значения.
- **Экспорт.** Кнопка «Сохранить в файл» пишет библиотеку через сеам
  `OPENSCL4_PILOT_TEST_PROFILE_EXPORT_PATH`; сценарий проверяет примечание «Сохранено в файл» и
  читает записанный файл релизного формата: оба профиля и их усиления совпадают с импортированными.
- **Быстрый пресет.** Ссылка «Все пресеты» в блоке обзора (её скрывает стандартная раскладка
  домашнего экрана, поэтому фаза стартует с Full-набора) открывает существующую страницу
  Quick presets. Пресет создаётся из подтверждённых режима и кривой через диалог «Создать пресет»
  (имя вводится через UI Automation ValuePattern, без зависимости от раскладки клавиатуры), затем
  сценарий меняет режим клавиатурой и кривую вторым профилем, применяет пресет с его карточки и
  проверяет отметку «Применено», подтверждённый режим (11) и подтверждённую кривую (значения
  импортированного профиля), а также «Совпадает с текущими настройками». Отметка применённого
  пресета — результат подтверждённого конца сессии: карточка помечается только после свежего
  снимка, где совпали все поля пресета.
- Отдельный журнал этой фазы (`logs/openscl4.log`) показывает одну открытую сессию за раз и
  закрытую последнюю сессию до выхода процесса.

### Соответствие снимков, логов и коммитов

`scripts/pilot-app-check.ps1 -EvidenceSet 304` называет артефакты ровно так, как они закоммичены:
снимки `304-<имя>-<язык>.png` и журналы `304-app-check-<язык>-{checks,uia}.txt`. Каждая строка
`saved ...` внутри UIA-журнала поэтому называет закоммиченный файл, а не временное имя прогона.
Без `-EvidenceSet` скрипт сохраняет прежние имена `<язык>-<имя>.png` и `<язык>-{checks,uia}.txt`,
которыми уже закоммичены наборы `integration-1.3-*` (#272) и `299-app-check-*` (#299), поэтому их
воспроизведение не меняется.

## Linux: что CI проверяет и где остаётся #277

Локального Linux-хоста нет, поэтому Linux-часть проверяется в CI этой ревизии. CI не покрывает
виртуальный оконный сценарий, и это не выдаётся за него:

- `test.yml` (PR и master) на Ubuntu запускает проектный гейт: `cargo test` для
  `openscq30-lib`/`openscq30-desktop`/`openscq30-android` и общих крейтов, виртуальные CLI-пилоты
  (`pilot_*`) и команды `openscq30-cli --test device`. Дисплей-сервера и драйвера окон в этом
  job нет; это не оконный сценарий, а тесты сессии и CLI.
- Xvfb/Openbox и вложенный Weston есть только в release-workflow `build.yml`: они запускают
  упакованный `.deb`/`.tar.gz` (обычный релизный запуск, закрытие без трея, скрытие и возврат
  окна, один инстанс, CLI-виртуальное устройство). Внутренние действия окна этот харнесс не
  водит (`wmctrl`/`xprop` находят и скрывают окно, но не нажимают кнопки), релизная сборка
  игнорирует debug-only сеамы, и job идёт не на PR, а в релизной сборке.
- UIA-сценарий построен на Windows UI Automation и на Linux недоступен. Чтобы покрыть виртуальный
  оконный сценарий в CI без локального хоста, нужны новые инфраструктурные шаги (дисплей в PR-job,
  драйвер доступности/ввода для Slint-окна, debug-сборка с сеамами) — это не «использовать уже
  имеющуюся инфраструктуру». Поэтому Linux-виртуальный оконный сценарий остаётся зависимостью
  владельца: #277 (Linux-пакеты и матрица сессий GNOME/KDE X11/Wayland), а на этой ревизии
  честно указан только Linux-проектный гейт CI.

## Пункты приёмки #304

| Пункт | Статус на этой ревизии | Где закрывается |
| ----- | ---------------------- | --------------- |
| Windows: проектный гейт и виртуальный сценарий (saved-запись, подтверждённая команда, профиль, быстрый пресет, доп. настройки, экспорт, трей, освобождение транспорта) | выполнен | гейт и UIA этого набора |
| Linux: проектный гейт и тот же виртуальный сценарий | гейт — CI; оконный сценарий — нет | гейт `test.yml`; оконный сценарий — owner #277 (см. раздел Linux) |
| UIA, клавиатура и локализация по процедуре #142 | частично: виртуальный A3954, обычный бинарник, EN/RU, фактический масштаб 125% | полная матрица #142 (установленная/portable сборки, 100/125/150%) — owner #275 |
| Все 15 PO-каталогов автоматической проверкой | выполнен | `cargo test -p openscq30-desktop --test translations` |
| Покрытие AppWindow по 40 кодам | выполнен: эталоны, семейства, виртуальный транспорт, UIA, Rust-тесты | таблица выше; физические прогоны — owner #275/#277 |
| Физические A3954/A3062/A3949 | не выполнялись | owner #275 (Windows), #277 (Linux) |
| Сборка выпуска и переключение запуска по умолчанию | не трогались | #278 |

## Попытки прогона

Сценарий требует, чтобы окно владело системным фокусом ввода: он сам помечает такие проверки
`FAIL(keyboard-focus)` и печатает `BLOCKED environment keyboard focus`, не считая их пассами.
Финальный слот был эксклюзивен для #304; в закоммиченных прогонах ни одного
`FAIL(keyboard-focus)` не было.

| Язык | Попытка 1 | Попытка 2 | Попытка 3 | Финальный прогон (committed) |
| ---- | --------- | --------- | --------- | ---------------------------- |
| EN | 254 PASS, 4 FAIL | 258 PASS, 1 FAIL | 258 PASS, 1 FAIL | **259 PASS, exit 0, keyboard-focus 0** |
| RU | **259 PASS, exit 0, keyboard-focus 0** | — | — | **259 PASS, exit 0, keyboard-focus 0** |

Все отказы EN-попыток 1–3 — ошибки самих проверок сценария, найденные и исправленные до коммита, а
не отказы продукта: в 1-й попытке порядок строк профилей оказался алфавитным, а кнопки панели
экспорта появляются только после импорта; во 2-й и 3-й оставалась гонка перепубликации панели после
импорта, из-за которой действие экспорта на мгновение пропадало из дерева. Проверки исправлены
(отметка «Применено» читается по самой строке профиля; действие экспорта прокручивается в дерево
повторно), сами проверки не ослаблялись и не удалялись. RU прошёл с первой попытки на финальной
версии сценария.

## Что не проверено и где это закрывается

- **Linux-виртуальный оконный сценарий.** Локального Linux-хоста нет; CI покрывает проектный гейт
  и CLI, но не окно (раздел Linux выше). Owner — #277.
- **Физические устройства.** A3954, A3062, A3949 доступны только владельцу: #275 (Windows) и
  #277 (Linux). Здесь виртуальные responder'ы, эталоны и сессионные реплеи.
- **Масштабы 100% и 150%.** Фактически проверен только 125% — системный масштаб этой машины; он не
  менялся (машина одна, слот UIA один). Матрица 100/125/150% для установленной и portable-сборки —
  критерий #275; полная процедура #142 этой ревизией не заявляется.
- **Установленная и portable-сборки, обновление с 1.x.** Это #275/#277; здесь проверялся обычный
  запуск из собранного бинаря.
- **Переключение запуска по умолчанию и сборка комплекта.** Ведётся в #278; эта проверка
  `--desktop-pilot` не меняет.

## Сценарии для повторной платформенной приёмки

На одном SHA:

```powershell
cargo build --locked -p openscq30-desktop --bin openscl4
pwsh -NoProfile -File scripts/pilot-app-check.ps1 -Language en -EvidenceSet 304 -ExePath target/debug/openscl4.exe -OutDir <out>\en
pwsh -NoProfile -File scripts/pilot-app-check.ps1 -Language ru -EvidenceSet 304 -ExePath target/debug/openscl4.exe -OutDir <out>\ru
```

и на том же бинаре — гейт из `docs/evidence/304-gate-windows.txt`. Для физического прогона
A3954/A3062/A3949 владелец использует установленную/portable-сборку и реальные устройства;
виртуальные строки этой таблицы не заменяют такой прогон.

