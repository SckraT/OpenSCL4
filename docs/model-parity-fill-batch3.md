# Заполнение паритета batch 3: семь моделей трёх семейств

**Фаза:** 0.2 плана дедупликации ([#312](https://github.com/SckraT/OpenSCL4/issues/312), план §2).
**База:** `origin/master` `074510ccdb84b18b5641aca09f234c425eb23830` (после batch 2).
**Ветка:** `codex/parity-fill-batch3`, worktree `D:\OpenSCL4-wt\parity-fill-batch3`,
`CARGO_TARGET_DIR=D:\OpenSCL4-target\parity-fill-batch3`.
**Дата прогона:** 2026-12-12.

Этот документ — третий пример заполнения модели/семейства в
[`model-parity-surfaces.json`](model-parity-surfaces.json) по правилам
[гейта паритета](dedup-parity-gate.md), после [примера A3954](model-parity-fill-a3954.md) и
[примера batch 2](model-parity-fill-batch2.md). Здесь взяты семь моделей трёх семейств:
separate-identity earbuds A3031/A3909/A3926/A3930, dual-state A3944/A3949 и специализированные
Sleep A30 D1301. У каждой 24–35 клеток `unknown`; почти все они подтверждаются существующими
`test:`-доказательствами пилота и CLI, а семейные различия (preset, EQ, кнопки, targeted-отчёты)
определяют, какие клетки остаются `unknown`.

## 1. Задача и границы

Заполнить клетки `desktop-pilot` и `cli` семи моделей, для которых есть (или добавляется
test-only) доказательство доступности возможности. Не трогать `missing`/`exception`, не
добавлять исключений без owner-approved id, не менять правила гейта, продуктовый код и строки
других моделей. `release-desktop` в этой работе не менялся.

| Модель  | Семейство          | Возможностей | Заполнено | Осталось `unknown` | `missing` |
| ------- | ------------------ | -----------: | --------: | -----------------: | --------: |
| `A3031` | `separateIdentity` |           19 |        19 |                  6 |         2 |
| `A3909` | `separateIdentity` |           17 |        16 |                  8 |         0 |
| `A3926` | `separateIdentity` |           22 |        27 |                  7 |         2 |
| `A3930` | `separateIdentity` |           23 |        28 |                  7 |         2 |
| `A3944` | `dualState`        |           19 |        24 |                  4 |         2 |
| `A3949` | `dualState`        |           23 |        29 |                  6 |         0 |
| `D1301` | `specialized`      |           25 |        28 |                  2 |         1 |

Итого **171 клетка** (78 `desktop-pilot` + 93 `cli`) и 49 оставшихся клеток на этих моделях
(40 `unknown` + 9 `missing`). Выше «возможностей» — строки `demoSettings`; «заполнено» может
быть больше, потому что `presetEqualizerProfile` остаётся `missing` и не входит в заполнение, а
`release-desktop` не менялся.

## 2. Методика

1. Список пробелов: `python scripts/model_parity_surfaces.py --report --json`, фильтр по семи
   кодам и статусам `unknown`/`missing`. До работы: 25 `unknown` у A3031, 24 у A3909, 34 у
   A3926, 35 у A3930 и A3949, 28 у A3944, 30 у D1301 (плюс 9 `missing`).
2. **CLI** (`cli/tests/device.rs`, поверхность `openscl4 device`). Добавлены четыре
   test-only characterization-теста, каждый из которых называет модель, её собственный каталог
   и точные подтверждённые значения виртуального responder'а:
    - список каталога и чтение information-строк separate-identity семейства: обе батареи и
      прошивки, `twsStatus`, `hostDevice` у A3031 (у A3909 левая батарея отсутствует в состоянии
      и в каталог не попадает);
    - запись и подтверждение свежим чтением режимов и настроек того же семейства: ambient-режимы
      и sub-mode A3031/A3930, auto power off и touch tone A3031, шесть кнопок и acknowledged reset
      у A3926/A3930, пользовательская кривая и сохранённый профиль `+Parity`; у A3909
      acknowledged-кривая (state не несёт пользовательских gains) и чтение подтверждённого блока
      кнопок;
    - information-строки dual-state семейства (обе батареи, обе прошивки, `twsStatus` и
      `hostDevice` A3949) и запись/подтверждение его управления: gaming mode, touch tone, шесть
      кнопок, acknowledged reset A3949, кривая A3944; у A3949 кривая читается, а пользовательская
      запись отклоняется ядром до кадра;
    - Sleep A30 D1301: information-строки, подтверждённые значения блока кнопок, запись
      listening mode/default listening mode/noise canceling/sleep audio и acknowledged reset.
      `add_demo` получил адреса A3926/A3930/A3944, поэтому тесты открывают собственный виртуальный
      responder модели, а не общий fixture.
3. **`desktop-pilot`** (`desktop/src/pilot/*`). Добавлены четыре test-only теста в модулях
   пилота, повторяющие существующие паттерны `app_wiring`/`app_eq`/`app_settings`/`app_modes`:
    - `app_wiring` — батареи Overview и пара прошивок About каждой из семи моделей: состояния
      берутся из виртуальной сессии, публикуются в headless-окно тем же `publish_for_test`, что и
      в A3954-тестах, и сверяются с точными значениями responder'а; у A3909 отсутствующая левая
      батарея честно показывается прочерком по общему правилу missing-earbud;
    - `app_eq` — подтверждённая кривая и пользовательская правка для A3031/A3926/A3930/A3944
      (`EqState::available`, `read_only`, `custom_equalizer_curve_writable`, совпадение показанных
      band-значений); A3909 отсутствует, потому что его захваченная пара сообщает earbuds как не
      соединённые между собой, и страница применяет правило one-earbud;
    - `app_settings` — те же каталог-в-страницы правила, из которых строятся страницы пилота:
      Controls (кнопки, reset, touch tone, buttonsEnabled), Power (auto power off и prompt-флаги
      D1301), Sleep (listening modes D1301), Sound and effects (gaming mode A3949);
    - `app_modes` — страница ambient-режимов A3031: общий порядок плиток, подтверждённый режим и
      select подтверждённого sub-mode `noiseCancelingMode` (как у legacy ambient family batch 2).
4. Честность: на модульных поверхностях записан только `test:` (существующий или новый
   test-only); `source:` не использовался как замена проверке. Доказательства не переносились
   между моделями: каждый тест называет модель и её собственные значения. Гейт проверяет
   доступность, а не протокол (см. §4 гейта), поэтому там, где виртуальный responder не применяет
   запись (блок кнопок A3909/A3944/D1301, `touchTone` A3944, `lowBatteryPrompt` D1301), CLI-тест
   подтверждает каталог и подтверждённое чтение, а не выдуманный write; корректность записи
   остаётся на `coreCoverage` и сессионных тестах. Продукт не менялся.
5. Записи `missing`/`exception` и 49 клеток без доказательства не менялись: неопределённость по
   правилам гейта остаётся `unknown`, а не превращается в исключение.

## 3. Что заполнено

### 3.1 `cli` (93 клетки)

| Возможности                                                                            | Модели                                   | Доказательство                                                                                                                                                                                                                                                                                 |
| -------------------------------------------------------------------------------------- | ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `batteryLevelLeft`, `batteryLevelRight`, `firmwareVersionLeft`, `firmwareVersionRight` | все семь, кроме `batteryLevelLeft` A3909 | `test:cli/tests/device.rs::the_separate_identity_families_list_and_read_their_confirmed_information` / `…::the_dual_state_families_list_and_read_their_confirmed_information` / `…::the_sleep_earbuds_list_and_read_their_confirmed_information_and_controls` (точные `100 %`/`80 %` и версии) |
| `twsStatus`                                                                            | A3031, A3926, A3930, A3949, D1301        | те же три теста (подтверждённое `Connected`; у A3909 `Disconnected`)                                                                                                                                                                                                                           |
| `hostDevice`                                                                           | A3031, A3949, D1301                      | те же тесты (подтверждённые `Left`/`Right`)                                                                                                                                                                                                                                                    |
| `ambientSoundMode`                                                                     | A3031, A3930                             | `test:cli/tests/device.rs::the_separate_identity_families_keep_their_controls` (`Transparency` подтверждён свежим чтением)                                                                                                                                                                     |
| `noiseCancelingMode`                                                                   | A3031                                    | тот же тест (`Indoor` подтверждён)                                                                                                                                                                                                                                                             |
| `customEqualizerProfile`                                                               | A3031, A3926, A3930                      | тот же тест (сохранённый `Parity` читается по имени)                                                                                                                                                                                                                                           |
| `volumeAdjustments`                                                                    | A3031, A3926, A3930, A3944, A3949        | тот же тест (band-значения записаны и прочитаны обратно; у A3949 кривая read-only и пользовательская запись отклонена ядром)                                                                                                                                                                   |
| `presetEqualizerProfile`                                                               | A3909                                    | `test:cli/tests/device.rs::a3909_acknowledges_the_custom_curve_without_echoing_the_old_bands` (preset `Rock` подтверждён) + список в новом тесте family                                                                                                                                        |
| `leftSinglePress` … `rightLongPress` (шесть кнопок)                                    | A3926, A3930, A3949                      | `test:cli/tests/device.rs::the_separate_identity_families_keep_their_controls` / `…::the_dual_state_families_keep_their_controls` (каждый id записан и подтверждён свежим чтением)                                                                                                             |
| `leftDoublePress`, `leftLongPress`, `rightDoublePress`, `rightLongPress`               | A3909, A3944, D1301                      | те же семейные тесты (каталог и подтверждённое чтение; responder этих моделей не применяет запись блока кнопок)                                                                                                                                                                                |
| `buttonsEnabled`, `leftTriplePress`, `rightTriplePress`                                | D1301                                    | `test:cli/tests/device.rs::the_sleep_earbuds_list_and_read_their_confirmed_information_and_controls` (каталог и подтверждённое чтение)                                                                                                                                                         |
| `touchTone`                                                                            | A3944, A3949                             | `test:cli/tests/device.rs::the_dual_state_families_keep_their_controls` (подтверждённое `true`; у A3949 запись подтверждена)                                                                                                                                                                   |
| `gamingMode`                                                                           | A3949                                    | тот же тест (`true` подтверждён свежим чтением)                                                                                                                                                                                                                                                |
| `autoPowerOff`, `touchTone`                                                            | A3031                                    | `test:cli/tests/device.rs::the_separate_identity_families_keep_their_controls` (`30m`, `false` подтверждены свежим чтением)                                                                                                                                                                    |
| `listeningMode`, `defaultListeningMode`, `noiseCanceling`, `autoSwitchOnceAsleep`      | D1301                                    | `test:cli/tests/device.rs::the_sleep_earbuds_list_and_read_their_confirmed_information_and_controls` (запись подтверждена свежим чтением)                                                                                                                                                      |
| `lowBatteryPrompt`                                                                     | D1301                                    | тот же тест (каталог и подтверждённое `false`; responder не применяет запись)                                                                                                                                                                                                                  |
| `resetButtonsToDefault`                                                                | A3926, A3930, A3949, D1301               | семейные тесты (действие принято как acknowledged)                                                                                                                                                                                                                                             |
| `createAlarm`                                                                          | D1301                                    | `test:cli/tests/device.rs::d1301_alarm_and_timer_commands_are_confirmed` (действие принято как acknowledged)                                                                                                                                                                                   |

### 3.2 `desktop-pilot` (78 клеток)

| Возможности                                                                                         | Модели                                   | Доказательство                                                                                                                                                             |
| --------------------------------------------------------------------------------------------------- | ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `batteryLevelLeft`, `batteryLevelRight`, `firmwareVersionLeft`, `firmwareVersionRight`              | все семь, кроме `batteryLevelLeft` A3909 | `test:desktop/src/pilot/app_wiring.rs::the_remaining_families_publish_their_confirmed_batteries_and_firmware` (плитки Overview с точными значениями и пара прошивок About) |
| `ambientSoundMode`, `noiseCancelingMode`                                                            | A3031                                    | `test:desktop/src/pilot/app_modes.rs::the_vortex_page_offers_its_confirmed_modes_and_sub_mode` (плитки и подтверждённый sub-mode)                                          |
| `customEqualizerProfile`, `volumeAdjustments`                                                       | A3031, A3926, A3930, A3944               | `test:desktop/src/pilot/app_eq.rs::the_remaining_families_show_and_can_edit_their_confirmed_curve` (подтверждённая кривая, пользовательская правка, custom preset)         |
| `leftSinglePress` … `rightLongPress` (шесть кнопок)                                                 | A3926, A3930, A3944, A3949               | `test:desktop/src/pilot/app_settings.rs::the_remaining_families_publish_their_controls_sleep_and_effect_pages` (строки Controls из общего каталога)                        |
| `leftDoublePress`, `leftLongPress`, `rightDoublePress`, `rightLongPress`                            | A3909, D1301                             | тот же тест (строки Controls; у D1301 ещё `buttonsEnabled` и reset)                                                                                                        |
| `touchTone`                                                                                         | A3031, A3944, A3949                      | тот же тест (строка Controls)                                                                                                                                              |
| `autoPowerOff`                                                                                      | A3031                                    | тот же тест (страница Power)                                                                                                                                               |
| `gamingMode`                                                                                        | A3949                                    | тот же тест (страница Sound and effects)                                                                                                                                   |
| `buttonsEnabled`, `leftTriplePress`, `rightTriplePress`                                             | D1301                                    | тот же тест (Controls)                                                                                                                                                     |
| `listeningMode`, `defaultListeningMode`, `autoSwitchOnceAsleep`, `incomingCallsDuringBluetoothMode` | D1301                                    | тот же тест (страница Sleep)                                                                                                                                               |
| `lowBatteryPrompt`, `autoPowerOffPrompt`, `listeningModePrompt`, `noiseCancelingPrompt`             | D1301                                    | тот же тест (страница Power)                                                                                                                                               |
| `resetButtonsToDefault`                                                                             | A3926, A3930, A3949, D1301               | тот же тест (действие на странице Controls)                                                                                                                                |

Новые тесты — только доказательство существующего поведения (characterization): продукт не
менялся, гейт не ослаблялся, все тесты зелёные на текущем коде.

## 4. Что осталось и почему

На семи моделях осталось **49 клеток**: 40 `unknown` и 9 `missing`.

| Строки                              | Поверхности                                                            | Клеток | Причина                                                                                                                                                                                                                                                                             |
| ----------------------------------- | ---------------------------------------------------------------------- | -----: | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `isChargingLeft`, `isChargingRight` | A3031/A3909/A3926/A3930/A3944/A3949, обе модульные поверхности         |     24 | Ни один из шести декодеров не заполняет `battery_charging`: shared-декодер separate-identity ставит `None`, у A3944/A3949 `None` в `decode_state`. Каталог не может показать флаг, которого нет в состоянии. Нужна продуктовая работа (декодировать поле) или исключение владельца. |
| `twsStatus`                         | A3031/A3926/A3930/A3949/D1301 на `desktop-pilot`                       |      5 | Пилот не рисует information-строку TWS: флаг используется только для бейджа «1 earbud» и правила missing-earbud (то же решение, что у A3954 в batch 1). Нужна строка в окне или решение владельца.                                                                                  |
| `hostDevice`                        | A3031/A3926/A3930/A3949/D1301 на `desktop-pilot`; A3926/A3930 на `cli` |      7 | На пилоте нет information-строки host device; shared-декодер A3926/A3930 ставит `host_device: None`, поэтому и CLI-каталог её не показывает (у A3031/A3949/D1301 она подтверждена чтением). Нужна продуктовая работа или решение владельца.                                         |
| `batteryLevelLeft`                  | A3909, обе модульные поверхности                                       |      2 | Захваченное состояние A3909 не содержит левую батарею (`battery.left == None`); каталог честно её не публикует, на пилоте она показана прочерком по правилу missing-earbud. Нужен захват с обеими батареями или решение владельца.                                                  |
| `presetEqualizerProfile`            | A3909 на `desktop-pilot`                                               |      1 | Таблица пресетов A3909 в ядре есть только как id без имён (`lib/src/client/equalizer.rs::factory_presets` возвращает пустой список), поэтому страница Equalizer не рисует chips пресетов; CLI-поверхность пресет подтверждает. Нужны имена пресетов в ядре или решение владельца.   |
| `volumeAdjustments`                 | A3909 на `desktop-pilot`                                               |      1 | Захваченная пара A3909 сообщает earbuds как не соединённые между собой (`twsStatus: Disconnected`), поэтому страница применяет правило one-earbud и не показывает кривую (`EqState::available` ложно). Нужен захват с соединённой парой или решение владельца.                      |
| `presetEqualizerProfile`            | A3031/A3926/A3930/A3944, обе поверхности                               |      8 | Остаётся `missing`: причина уже записана — «No core table exists for `presetEqualizerProfile`». Не менялась.                                                                                                                                                                        |
| `noiseCanceling`                    | D1301 на `desktop-pilot`                                               |      1 | Остаётся `missing`: причина уже записана — модель не подтверждает sound mode, поэтому страница не рисует control («draws no control for it»). Не менялась.                                                                                                                          |

Эти клетки **не** превращены в `exception`: owner-approved id для них нет, а неопределённость по
правилам гейта — `unknown`, не исключение.

## 5. Готовность гейта до и после

| Метрика                             | До (база `074510ccd`) |            После batch 3 |         Δ |
| ----------------------------------- | --------------------: | -----------------------: | --------: |
| `verified`                          |                  1644 |                     1815 |      +171 |
| `exception`                         |                   126 |                      126 |         0 |
| `missing`                           |                   113 |                      113 |         0 |
| `unknown`                           |                  1520 |                     1349 |      −171 |
| Готовность (`verified`+`exception`) |  1770 / 3403 = 52,0 % | 1941 / 3403 = **57,0 %** | +5,0 п.п. |

По поверхностям:

| Поверхность     | До (verified / unknown) | После (verified / unknown) |
| --------------- | ----------------------: | -------------------------: |
| `desktop-pilot` |               259 / 753 |                  337 / 675 |
| `cli`           |               251 / 767 |                  344 / 674 |

`--check` остаётся **красным**: 1462 блокирующих строки вместо 1633. Это ожидаемо — гейт
закрывают parity-работа R1–R8/Ф0 по всем 40 моделям, а не один PR по семи моделям.

## 6. Проверки

```sh
python -m unittest discover -s scripts/tests -v
python scripts/model_parity_surfaces.py --report
python scripts/model_parity_surfaces.py --check   # намеренно красный: 1462 строки
prettier --check docs/*.md
CARGO_TARGET_DIR=... cargo fmt --all --check
CARGO_TARGET_DIR=... cargo test --locked -p openscq30-cli --test device
CARGO_TARGET_DIR=... cargo test --locked -p openscq30-lib -p openscq30-desktop
CARGO_TARGET_DIR=... cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings
CARGO_TARGET_DIR=... cargo build --locked -p openscq30-desktop --bin openscl4
```

Результаты прогона на этой ветке:

| Команда                                                                                                     | Результат                                                                                                                                   |
| ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `python -m unittest discover -s scripts/tests -v`                                                           | OK, 111 тестов                                                                                                                              |
| `python scripts/model_parity_surfaces.py --report`                                                          | 1815 `verified`, 126 `exception`, 113 `missing`, 1349 `unknown`; готовность 57,0 %                                                          |
| `python scripts/model_parity_surfaces.py --check`                                                           | exit 1 — 1462 блокирующих строки, это ожидаемо                                                                                              |
| `prettier --check docs/*.md`                                                                                | новый документ и правки гейта/baseline чисты на LF-копиях; `dedup-parity-gate.md` падает на том же pre-existing JSON-примере, что и на базе |
| `cargo fmt --all --check`                                                                                   | OK                                                                                                                                          |
| `cargo test --locked -p openscq30-cli --test device`                                                        | 44 passed, 0 failed                                                                                                                         |
| `cargo test --locked -p openscq30-lib -p openscq30-desktop`                                                 | 871 passed, 0 failed, 2 ignored                                                                                                             |
| `cargo clippy --locked -p openscq30-lib -p openscq30-desktop -p openscq30-cli --all-targets -- -D warnings` | OK, предупреждений нет                                                                                                                      |
| `cargo build --locked -p openscq30-desktop --bin openscl4`                                                  | OK                                                                                                                                          |

Новые тесты зелёные на текущем коде: это characterization-тесты существующего поведения, продукт
не менялся. По CRLF: рабочее дерево Windows использует `core.autocrlf=true`, поэтому локальный
`prettier --check docs/*.md` ругается на переводы строк; проверка на LF-копиях, как в baseline,
показывает те же четыре pre-existing файла, что и на базе, — этим PR форматирование не ухудшено.

## 7. Что требует продукта или владельца

- `isChargingLeft`/`isChargingRight` — декодировать флаг зарядки у A3031/A3909/A3926/A3930/A3944/
  A3949 и показать его в каталоге/пилоте, либо owner-approved исключение для этих 24 клеток.
- `twsStatus` на `desktop-pilot` — information-строка TWS в окне пилота (сейчас флаг живёт только
  в бейдже «1 earbud») или решение владельца, что бейджа достаточно.
- `hostDevice` — декодировать host device у A3926/A3930 (сейчас `None` в shared-декодере) и
  добавить information-строку в пилот, либо решение владельца.
- `batteryLevelLeft` A3909 — подтверждённая левая батарея в захвате состояния или решение
  владельца, что CLI-поверхности достаточно (на пилоте — прочерк missing-earbud).
- `presetEqualizerProfile` A3909 на пилоте — имена пресетов в ядре (сейчас id без имён) или
  решение владельца.
- `volumeAdjustments` A3909 на пилоте — захват с соединённой парой, чтобы страница Equalizer
  показывала кривую, или решение владельца.
- `presetEqualizerProfile` — core-таблица пресетов (как и было в отчёте гейта).
- `noiseCanceling` D1301 на пилоте — осознанный лимит: модель не подтверждает sound mode;
  нужен control нового вида или решение владельца.

## 8. Ссылки

- [Гейт паритета](dedup-parity-gate.md) · [Матрица `model-parity-surfaces.json`](model-parity-surfaces.json)
- [Исключения](model-parity-exceptions.md) · [Входная матрица](model-parity-1.2.json)
- [Пример заполнения A3954](model-parity-fill-a3954.md)
- [Пример заполнения batch 2](model-parity-fill-batch2.md)
- [Baseline дедупликации](dedup-baseline.md)
