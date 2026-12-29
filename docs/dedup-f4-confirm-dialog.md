# F4. Общий `ConfirmDialog` для трёх разрушительных подтверждений

Имена и шаблоны путей к снимкам в этом отчёте относятся к [архиву UIA](evidence/screenshots.md).

**База:** `f99973a6be02a02022fd2c18e9ca03f77497e35e` (`origin/master` после F4-аудита #417).
**Ветка:** `codex/f4-confirm-dialog`, worktree `D:\OpenSCL4-wt\f4-confirm-dialog`.
**PR:** draft PR, base `master`, `Refs #312`.
**Объём:** `desktop/ui/pages/add_device.slint`, `equalizer.slint`, `presets.slint`,
`desktop/ui/UI_KIT.md`, `desktop/src/accessibility.rs`, `scripts/pilot-app-check.ps1`,
этот документ и evidence `312-*`.

## 1. Что вынесено

В `desktop/ui/pages/add_device.slint` сразу после `DialogFrame` добавлен экспортируемый
`ConfirmDialog inherits DialogFrame` — оболочка трёх разрушительных подтверждений. Он держит
общие для них 520 px, крестик, нижний ряд `Cancel` → действие и связь крестика с отменой:

- `action-label` — текст кнопки действия (обязательное свойство экземпляра);
- `action-kind` — по умолчанию `ButtonKind.danger`, `action-icon` — по умолчанию `Icons.trash`;
- `callback cancel()` и `callback confirm()` — обработчики задаёт страница;
- `dialog-width: 520px` — перенесён из трёх экземпляров в оболочку; `DialogFrame` со своим
  значением по умолчанию 680 px не менялся;
- `close => { root.cancel(); }` — крестик `DialogFrame` идёт тем же путём отмены, что и `Cancel`;
- нижний ряд: `HorizontalLayout { alignment: end; spacing: 8px; }`, `Button` `Cancel` → `Button`
  с `text: root.action-label`, `kind: root.action-kind`, `has-icon: true`, `icon: root.action-icon`.

`ConfirmForgetDialog`, `DeleteProfileDialog` и `DeletePresetDialog` теперь наследуют
`ConfirmDialog`. Заголовки, описания с подстановками и OS-ветка Forget, `action-label` и оба
обработчика остались в своих страницах:

| Диалог                | Файл                     | `title` / `description`                                                     | `action-label` | `cancel` / `close`        | `confirm`                                         |
| --------------------- | ------------------------ | --------------------------------------------------------------------------- | -------------- | ------------------------- | ------------------------------------------------- |
| `ConfirmForgetDialog` | `pages/add_device.slint` | `Forget {}?`; описание зависит от `AppState.linux`                          | `Forget`       | `confirm-forget-mac = ""` | `Actions.forget(mac)`, затем очистка поля         |
| `DeleteProfileDialog` | `pages/equalizer.slint`  | `Delete equalizer profile?`; `Are you sure you want to delete “{}”?`        | `Delete`       | `eq-deleting = ""`        | `Actions.eq-delete(name)`, затем очистка поля     |
| `DeletePresetDialog`  | `pages/presets.slint`    | `Delete preset?`; `Delete “{}”? Your current device settings will be kept.` | `Delete`       | `deleting-preset = ""`    | `Actions.preset-delete(name)`, затем очистка поля |

`LoadPresetDialog`, `SaveProfileDialog`, `CreatePresetDialog`, `PresetEditorDialog`,
`AddDeviceDialog`, `ImportDialog`, `LayoutDialog`, `QuickTogglesDialog`, `DialogFrame`, `Button`,
`EmptyDevices`/`EmptyPresets`, двухколоночные раскладки, кривые, `app.slint`, `types.slint`,
переводы и Rust-код продукта не менялись. `desktop/src/accessibility.rs` и
`scripts/pilot-app-check.ps1` — только тесты и UIA-сценарий.

Строк в `desktop/ui` (физические строки, `wc -l`-эквивалент):

| Файл                                | До   | После | Δ   |
| ----------------------------------- | ---- | ----- | --- |
| `desktop/ui/pages/add_device.slint` | 368  | 382   | +14 |
| `desktop/ui/pages/equalizer.slint`  | 888  | 874   | −14 |
| `desktop/ui/pages/presets.slint`    | 440  | 426   | −14 |
| `desktop/ui` всего (метрика)        | 8551 | 8537  | −14 |

## 2. Что сохранено

- Видимые тексты: заголовки и описания, включая подстановки имён/MAC, кавычки-ёлочки в
  Delete-диалогах и OS-вариант Forget, остались в экземплярах страниц; новых строк `@tr` нет,
  `Cancel` уже был в каталогах. Ширина 520 px, `kind: danger`, `has-icon: true`, `Icons.trash`,
  порядок кнопок `Cancel` → действие и подписи `Close` / `Cancel` / `Forget` / `Delete` прежние.
- Поведение: `Actions.forget`, `Actions.eq-delete`, `Actions.preset-delete` вызываются с прежними
  значениями, затем прежнее поле состояния очищается; отмена и крестик только очищают своё поле и
  не вызывают действие. `AppState` и `Actions` в `types.slint` не менялись.
- Доступность и фокус: новых фокусируемых узлов нет; `Close` — тот же `IconButton` `DialogFrame`,
  `Button` не менялся; Tab-цепочка `Cancel` → действие, фокусное кольцо рисует сам `Button`.
  Focus trap и Escape не добавлялись (их не было и по плану аудита быть не должно).
- `dialog-width` по умолчанию у `DialogFrame` остался 680 px; 520 px теперь задаёт только
  `ConfirmDialog` для трёх подтверждений.

## 3. Headless-тесты

В `desktop/src/accessibility.rs` добавлен модуль `confirm_dialogs` с двумя тестами; оба открывают
настоящий `AppWindow` через `AppState` и читают его дерево доступности:

1. `the_three_destructive_confirmations_publish_their_words_roles_and_button_order` — для каждого из
   трёх диалогов (EN, `linux = false` и `true`) проверяет `Text` заголовка и полного описания,
   `Button` `Close`, `Cancel`, `Forget`/`Delete` (ровно по одному), что кнопок стало ровно на три
   больше и регионов-ориентиров не прибавилось, а порядок в дереве — `title`, `Close`,
   `description`, `Cancel`, действие. Для Forget проверяются оба OS-варианта описания.
2. `close_and_cancel_clear_the_field_and_confirm_runs_its_own_action_once` — подключает
   `Actions.on_forget` / `on_eq_delete` / `on_preset_delete`, вызывает
   `invoke_accessible_default_action()` на `Cancel`, `Close` и действии каждого диалога: отмена и
   крестик очищают своё поле, не вызывают никакое действие и возвращают исходное дерево; действие
   вызывает ровно свой callback один раз с исходным MAC/именем, чужие callbacks пусты, поле
   очищено, диалог закрыт.

`cargo test --locked -p openscq30-desktop --lib confirm_dialogs` — 2 passed.

## 4. UIA EN/RU на виртуальном A3954, оба входа

### 4.1. Что добавлено в сценарий

`scripts/pilot-app-check.ps1` расширен; существующие проверки не удалены и не ослаблены.

- `Assert-ConfirmDialogLayout` читает дерево UIA и проверяет у каждого из трёх диалогов: `Text`
  заголовка и полного описания, `Button` `Close`, `Cancel` и действия в порядке дерева
  (`title`, `Close`, `description`, `Cancel`, действие); карточку 520 px, центрированную в
  окне (её прямоугольник восстанавливается из реальных прямоугольников заголовка и действия и
  26 px padding'а `DialogFrame`, потому что фон карточки не является узлом доступности); что
  карточка и все пять контролов целиком внутри окна; `Cancel` левее действия; фокус на `Cancel`
  и его прямоугольник — это сама кнопка, а не карточка/группа; Tab с `Cancel` переводит фокус на
  действие, и его прямоугольник — тоже сама кнопка (кольцо рисует `Button`). Опционально
  сохраняется снимок с кольцом.
- `pilot` (EN и RU): в существующей фазе Forget добавлены `Assert-ConfirmDialogLayout`,
  снимок `forget-confirm-focus`, путь крестика `Close` (запись и сессия остаются) и проверки
  фокуса/Tab; прежние `Cancel` → запись остаётся и подтверждение → запись и сессия удаляются
  сохранены. В библиотечной фазе после экспорта добавлены Delete profile (меню
  `More for “304 alt”`) и Delete preset (меню карточки `More actions for 304`): `Close` и `Cancel`
  (Space на Cancel) оставляют профиль/пресет, Tab с `Cancel` доходит до `Delete`, Enter
  подтверждает и удаляет запись; для профиля проверено, что второй профиль остался. Снимки
  `delete-profile-confirm(-focus)`, `delete-preset-confirm(-focus)`.
- `-ReleaseWindow` (EN и RU): отдельная матрица на свежих конфигурациях с
  `OPENSCQ30_PAGE=devices` и демо-записью `A3954` (она же сохранённая запись каталога, поэтому
  `My devices` предлагает `Forget device`). В каждом прогоне создаются профиль (диалог
  `Save profile`) и пресет (диалог `Create preset`, затем редактор пресета закрывается крестиком
  после сохранения), затем каждый из трёх диалогов проверяется `Assert-ConfirmDialogLayout`,
  крестиком, `Cancel` по Space, Tab `Cancel` → действие и Enter на действии. `Forget`
  выполняется последним: подтверждение удаляет демо-запись и освобождает сессию. Снимки
  `confirm-{forget,profile,preset}-<size>-<scale>-<theme>` (и `*-focus-*` на прогоне
  1280×820 / 100 % / light).

Матрица release-входа (все три диалога в каждом отмеченном прогоне):

| Язык | 1280×820, 100 %, light | 800×600, 100 % light | 800×600, 100 % dark | 800×600, 110 % light | 800×600, 110 % dark | 800×600, 125 % light      | 800×600, 125 % dark |
| ---- | ---------------------- | -------------------- | ------------------- | -------------------- | ------------------- | ------------------------- | ------------------- |
| EN   | все 3                  | —                    | —                   | —                    | —                   | все 3 (контроль переноса) | —                   |
| RU   | все 3                  | все 3                | все 3               | все 3                | все 3               | все 3                     | все 3               |

### 4.2. Прогоны и evidence

**Повторная приёмка B2 на интегрированном дереве.** Четыре UIA-прогона выполнены на
`INTEGRATION_SHA` = `64a67ba1090bc71f5cd896ea83471bd9da9f634d` (ветка `audit/integration`), после
интеграции A (#432, diagnostics export policy) и B (#433, UIA deletion postconditions). Product-код
в B2 не менялся; усиление сценария и evidence — отдельный последующий evidence-коммит поверх
`INTEGRATION_SHA`. Это повторная приёмка после A/B, а не перенос прежних результатов F4.

Все четыре прогона сделаны на одном и том же debug-бинарнике
`D:\OpenSCL4-target\audit-integration\frozen\openscl4.exe` (копия `debug\openscl4.exe` после
полного гейта), SHA-256
`B5F2464EA6AB2BC02FF249822799A21317C4A48B687787447590660CFDADDD74`, 118 322 176 байт, на
виртуальном A3954. Исходная сборка из `INTEGRATION_SHA` дала
`00422FCE7159DE9203E48C63876B59BE1BE094D95DF4A3D9577C9FD7D73FC195`, но обязательный гейт
(`cargo test`) перелинковал `debug\openscl4.exe` в `B5F246...`; для UIA зафиксирована копия этого
итогового exe. Её SHA-256 проверялся до и после каждого прогона и не менялся. Хост: Windows 11 Pro
10.0.26300, дисплей 2560×1440 при 125 % (`AppliedDPI` = 120), PowerShell 7.7.1, rustc/cargo 1.99.1,
Python 3.11.15. Логи и снимки — в `docs/evidence/312-*.txt` и `docs/images/312-*.png` (269 снимков
всего; из них 45 у подтверждений: 33 снимка release-матрицы — 9 EN и 24 RU, включая 6
focus-снимков, — и 12 снимков пилота, по 6 на язык).

| Прогон     | Команда (с `-OutDir ... -EvidenceSet 312`) | Итог B2              | Checks / UIA                                |
| ---------- | ------------------------------------------ | -------------------- | ------------------------------------------- |
| pilot EN   | `-Language en`                             | `PASSED: 892 checks` | `312-app-check-en-{checks,uia}.txt`         |
| pilot RU   | `-Language ru`                             | `PASSED: 892 checks` | `312-app-check-ru-{checks,uia}.txt`         |
| release EN | `-Language en -ReleaseWindow`              | `PASSED: 329 checks` | `312-release-app-check-en-{checks,uia}.txt` |
| release RU | `-Language ru -ReleaseWindow`              | `PASSED: 764 checks` | `312-release-app-check-ru-{checks,uia}.txt` |

Счётчики B2 выросли относительно первичной приёмки F4: pilot EN/RU `887 → 892` (+5 каждый),
release EN `313 → 329` (+16), release RU `708 → 764` (+56). Это результат новых проверок
финального helper'а B: подтверждённого закрытия и постусловий удаления, повторных открытий и
полного скана страницы с маркером низа (см. `docs/dedup-uia-delete-confirmation.md`). Прежние
887/887/313/708 — исторические числа F4 и не являются результатами B2.

Во всех четырёх: `FAIL=0`, `KEYBOARD-FOCUS-FAIL=0`, `OTHER-FAIL=0`. Проверено: EN и RU,
`ConfirmForgetDialog`/`DeleteProfileDialog`/`DeletePresetDialog`, пилот и release-вход; фокус `Cancel` → Tab → действие,
Space на `Cancel`, Enter на действии, кольцо вокруг кнопки (UIA-геометрия и focus-снимки),
тексты и подстановки, 520 px, минимальное окно 800×600 на 100/110/125 % в обеих темах для
русского и контроль EN на 800×600/125 %. В B2 пилотная основная ветка Forget и библиотечные
ветки Delete profile/Delete preset прошли через
`Wait-Tree-Confirmed`/`Read-FullPageTree`/`Test-DeletionPostcondition`, а release-матрица — через
все три диалога в каждом прогоне.

## 5. Гейт

Полный лог — `docs/evidence/312-gate-windows.txt`. Это повторная приёмка B2 на `INTEGRATION_SHA`
`64a67ba1090bc71f5cd896ea83471bd9da9f634d` (после A/B). Хост: Windows 11 Pro 10.0.26300,
2560×1440 при 125 % (`AppliedDPI` = 120), PowerShell 7.7.1, rustc/cargo 1.99.1, Python 3.11.15;
debug-профиль, `CARGO_TARGET_DIR=D:\OpenSCL4-target\audit-integration`. Все команды ниже
завершились с exit 0.

| Команда                                                                                                                                                             | Результат                                                                                                                                                                                                                                 |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cargo fmt --all --check`                                                                                                                                           | exit 0, вывода нет                                                                                                                                                                                                                        |
| `cargo check --locked --workspace --all-targets`                                                                                                                    | exit 0; 2m 57s                                                                                                                                                                                                                            |
| `cargo test --locked -p openscl4-models -p openscl4-session -p openscl4-transport-mock -p openscl4-diagnostics -p openscl4-protocol`                                | 1543 passed, 0 failed, 0 ignored (76 test suites)                                                                                                                                                                                         |
| `cargo test --locked -p openscl4-models --no-default-features`                                                                                                      | 622 passed, 0 failed (23 test suites)                                                                                                                                                                                                     |
| `cargo test --locked -p openscl4-protocol --test conformance`                                                                                                       | 1 passed, 0 failed                                                                                                                                                                                                                        |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                                                                         | 893 passed, 0 failed, 2 ignored: desktop 478 (lib 447 включая 2 `confirm_dialogs`, main 0, build_resources 2, device_art 1, entrypoint 6, translations 21, windows_console 1); lib 415 (395 + i18n 9 + profile_migration 10 + doc-test 1) |
| `cargo test --locked -p openscq30-cli --test device`                                                                                                                | 63 passed, 0 failed                                                                                                                                                                                                                       |
| `cargo clippy --locked -p openscl4-models -p openscl4-session -p openscl4-diagnostics -p openscl4-transport-mock -p openscq30-desktop --all-targets -- -D warnings` | exit 0, предупреждений нет; 1m 54s                                                                                                                                                                                                        |
| `python -m unittest discover -s scripts/tests -v`                                                                                                                   | Ran 125 tests, OK (113 прежних + 12 B helper)                                                                                                                                                                                             |
| `python scripts/model_parity_surfaces.py --report`                                                                                                                  | 3403/3403 = 100.0 % (verified 3231, exception 172, missing 0, unknown 0); Blocking rows 0; exit 0                                                                                                                                         |
| `python scripts/model_parity_surfaces.py --check`                                                                                                                   | `model parity surface gate: green`                                                                                                                                                                                                        |
| `python scripts/dedup_metrics.py --over 1500`                                                                                                                       | product-строк 104 282; source/product/test 718/642/76; physical 209 965; `desktop/ui` 8 537; файлов > 1500 нет                                                                                                                            |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                                                                          | exit 0; 4m 07s; exe до гейта — `00422FCE...`; после гейта перелинкован в `B5F246...` (см. ниже)                                                                                                                                           |
| UIA pilot EN / RU                                                                                                                                                   | 892 / 892 checks, FAIL 0                                                                                                                                                                                                                  |
| UIA release EN / RU                                                                                                                                                 | 329 / 764 checks, FAIL 0                                                                                                                                                                                                                  |

Проверки переводов (21 тест, все 15 каталогов) входят в `cargo test`; новых/осиротевших ключей
нет. Все четыре UIA-прогона прошли на одном debug-бинарнике
`D:\OpenSCL4-target\audit-integration\frozen\openscl4.exe` (копия `debug\openscl4.exe` после
гейта) с SHA-256
`B5F2464EA6AB2BC02FF249822799A21317C4A48B687787447590660CFDADDD74`. Исходная сборка из
`INTEGRATION_SHA` дала `00422FCE7159DE9203E48C63876B59BE1BE094D95DF4A3D9577C9FD7D73FC195`;
обязательный `cargo test` перелинковал exe при неизменном `INTEGRATION_SHA` и без правок
product-кода. Первичная приёмка F4 (887/887/313/708 и прежний гейт) — историческая; эта таблица
и `312-gate-windows.txt` — новые результаты B2 на интегрированном дереве.

## 6. Метрики

`python scripts/dedup_metrics.py --over 1500` (пересчёт на чистом worktree базы `f99973a` и на
изменённом дереве):

| Показатель                       | База       | После      | Δ   |
| -------------------------------- | ---------- | ---------- | --- |
| product-строк всего              | 104 071    | 104 057    | −14 |
| product-строк `desktop/ui`       | 8 551      | 8 537      | −14 |
| physical-строк всего             | 208 694    | 208 680    | −14 |
| physical-строк `desktop/ui`      | 8 551      | 8 537      | −14 |
| source / product / test файлы    | 716/641/75 | 716/641/75 | 0   |
| product-файлов больше 1500 строк | 0          | 0          | 0   |

Строки тестов (`accessibility.rs` +353, сценарий `pilot-app-check.ps1` +484) в метрику
product-строк не входят: `dedup_metrics.py` считает только `core/crates`, `lib`,
`desktop/src/pilot` и `desktop/ui`. Аудит §7 называл 104 081 product-строку; повторный замер
скриптом на чистом базовом коммите даёт 104 071 (разница 10 — в самом аудит-документе), поэтому
таблица выше сравнивает два одинаковых замера. Повторный замер B2 на `INTEGRATION_SHA`:
product-строк 104 282 (core/crates 30 409, lib 50 231, desktop/src/pilot 15 105, desktop/ui
8 537), physical 209 965, source/product/test 718/642/76, product-файлов больше 1 500 строк
нет. Рост к F4-замеру (+225) даёт влитая A export-policy (#432); таблица выше — исторический
замер F4 до A/B.

## 7. Риски и ограничения

- UIA — только виртуальный транспорт (`A3954`); реальные наушники, Bluetooth и применение записи
  на устройстве не проверялись, аппаратный прогон не выполнялся. Все проверки действий —
  виртуальный ответ демо-сессии.
- B2 подтверждён финальным helper'ом `scripts/uia-postconditions.ps1`: все четыре прогона на
  `INTEGRATION_SHA` прошли `Wait-Tree-Confirmed`, `Read-FullPageTree` и
  `Test-DeletionPostcondition` в пилоте (Forget, Delete profile, Delete preset) и в release-матрице.
  Скан страницы опирается на колесо мыши, `StableReads` и явный маркер низа; без маркера скан
  неполон (`Complete = false`). Предварительный release EN 329 до финального helper'а (см.
  `docs/dedup-uia-delete-confirmation.md` §5.1) не считается приёмкой B2.
- Геометрия карточки в UIA восстанавливается из реальных прямоугольников заголовка и действия и
  26 px padding'а `DialogFrame` (сам фон карточки не является узлом доступности); это проверяет
  ширину 520 px, центрирование и вложенность контролов, но не цвет пикселей — цвет и темы видны
  на снимках.
- Фокусное кольцо в UIA измеряется по прямоугольнику сфокусированного элемента (кольцо рисует сам
  `Button` вокруг своей ячейки), а не как отдельный узел дерева; на снимках `*-focus-*` кольцо
  видно вокруг кнопки действия. `Close` — `IconButton`, он по контракту не входит в Tab-цепочку;
  проверены Tab `Cancel` → действие, Space на `Cancel` и Enter на действии.
- Escape/focus trap не добавлялись и не проверяются — их нет в исходном поведении.
- Прочие 13 языков покрыты тестом переводов (все `@tr`), UIA проверяет EN и RU.
- Сценарий UIA расширен: основные проверки существующих фаз не ослаблены и не удалены; новые
  проверки добавлены в Forget-фазу, библиотечную фазу пилота и отдельную матрицу release-входа;
  в B2 дополнительно проверяются подтверждённые постусловия удаления и полный скан страницы.
  Новые счётчики — 892/892 и 329/764; старые 887/887/313/708 относятся к F4.
